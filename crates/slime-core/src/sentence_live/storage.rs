//! Storage is selected once when loading the shared sentence model.
use super::SentenceModel;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) enum Table {
    Owned(Vec<u8>),
    #[cfg(target_os = "macos")]
    Snapshot(macos::Snapshot),
}

fn bucket_value(bucket: &[u8], tag: u32) -> u32 {
    for &entry in bucket.as_chunks::<4>().0 {
        let item = u32::from_le_bytes(entry);
        if item == 0 || item & super::TAG == tag {
            return item;
        }
    }
    0
}

const STRIDE: usize = super::WAYS * 4;

impl Table {
    pub(super) fn lookup(&self, index: usize, tag: u32) -> u32 {
        let offset = SentenceModel::MAGIC.len() + index * STRIDE;
        match self {
            Self::Owned(bytes) => bucket_value(&bytes[offset..offset + STRIDE], tag),
            #[cfg(target_os = "macos")]
            Self::Snapshot(snapshot) => snapshot.lookup(index, offset, tag),
        }
    }

    pub(super) fn ranker(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => &bytes[SentenceModel::SIZE..],
            #[cfg(target_os = "macos")]
            Self::Snapshot(snapshot) => &snapshot.ranker,
        }
    }

    pub(super) fn valid(&self) -> bool {
        let header = match self {
            Self::Owned(bytes) => {
                if !matches!(
                    bytes.len(),
                    SentenceModel::SIZE | SentenceModel::RANKED_SIZE
                ) {
                    return false;
                }
                &bytes[..8]
            }
            #[cfg(target_os = "macos")]
            Self::Snapshot(snapshot) => &snapshot.header[..],
        };
        match self.ranker() {
            [] => header == SentenceModel::MAGIC,
            ranker => header == b"SLIMEL02" && super::ranker::valid(ranker),
        }
    }

    pub(super) fn open(path: &Path) -> Option<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
        }
        let file = options.open(path).ok()?;
        let meta = file.metadata().ok()?;
        let size = usize::try_from(meta.len()).ok()?;
        if !meta.is_file() || !matches!(size, SentenceModel::SIZE | SentenceModel::RANKED_SIZE) {
            return None;
        }
        #[cfg(target_os = "macos")]
        if let Some(snapshot) = macos::Snapshot::new(&file, size) {
            return Some(Self::Snapshot(snapshot));
        }
        // Preserve high-accuracy scoring on filesystems without cloning.
        let mut bytes = Vec::with_capacity(size);
        file.take(meta.len()).read_to_end(&mut bytes).ok()?;
        (bytes.len() == size).then_some(Self::Owned(bytes))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::super::{TAG, WAYS};
    use super::File;
    use super::{STRIDE, SentenceModel};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::DirBuilderExt;
    use std::os::unix::fs::FileExt;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicU64;
    use std::sync::atomic::{AtomicUsize, Ordering};

    pub(super) struct PrivateDir(pub(super) PathBuf);

    impl PrivateDir {
        pub(super) fn new() -> std::io::Result<Self> {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!("slime-live-{}-{id}", std::process::id()));
            // Never reuse a pre-existing directory, including a symlink.
            std::fs::DirBuilder::new().mode(0o700).create(&path)?;
            Ok(Self(path))
        }
    }

    impl Drop for PrivateDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("model"));
            let _ = std::fs::remove_dir(&self.0);
        }
    }

    // One cache line per bucket. Every way carries the original bucket
    // number alongside its value. A concurrent replacement can only cause
    // a miss, never a hit on another bucket or a torn count. No user input
    // or query tags are stored, only records copied from the immutable file.
    pub(super) const SLOTS: usize = 1 << 15;
    pub(in super::super) struct Snapshot {
        file: File,
        pub(super) header: [u8; 8],
        pub(super) ranker: Vec<u8>,
        cache: Box<[[AtomicU64; WAYS]]>,
    }

    impl Snapshot {
        pub(super) fn new(source: &File, len: usize) -> Option<Self> {
            let dir = PrivateDir::new().ok()?;
            let parent = File::open(&dir.0).ok()?;
            // SAFETY: Both descriptors and the C string outlive this call.
            // A clone shares disk blocks but survives truncation of the source.
            if unsafe {
                libc::fclonefileat(source.as_raw_fd(), parent.as_raw_fd(), c"model".as_ptr(), 0)
            } != 0
            {
                return None;
            }
            let path = dir.0.join("model");
            let file = File::open(&path).ok()?;
            std::fs::remove_file(path).ok()?;
            if file.metadata().ok()?.len() != len as u64 {
                return None;
            }
            let mut header = [0; 8];
            file.read_exact_at(&mut header, 0).ok()?;
            let mut ranker = vec![0; len - SentenceModel::SIZE];
            file.read_exact_at(&mut ranker, SentenceModel::SIZE as u64)
                .ok()?;
            // Let the filesystem coalesce reads without faulting the entire
            // table into this process. The hint is optional.
            let read_ahead = libc::radvisory {
                ra_offset: 0,
                ra_count: i32::try_from(len).ok()?,
            };
            // SAFETY: F_RDADVISE reads a radvisory from this live pointer.
            unsafe { libc::fcntl(file.as_raw_fd(), libc::F_RDADVISE, &raw const read_ahead) };
            let cache = (0..SLOTS)
                .map(|_| std::array::from_fn(|_| AtomicU64::new(0)))
                .collect();
            Some(Self {
                file,
                header,
                ranker,
                cache,
            })
        }

        pub(super) fn lookup(&self, index: usize, offset: usize, tag: u32) -> u32 {
            let line = &self.cache[index % SLOTS];
            let key = index as u64 + 1;
            for way in line {
                let bits = way.load(Ordering::Relaxed);
                if bits >> 32 != key {
                    return self.refill(line, key, offset, tag);
                }
                #[allow(clippy::cast_possible_truncation)]
                let item = bits as u32;
                if item == 0 || item & TAG == tag {
                    return item;
                }
            }
            0
        }

        fn refill(&self, line: &[AtomicU64; WAYS], key: u64, offset: usize, tag: u32) -> u32 {
            let mut bytes = [0; STRIDE];
            if self.file.read_exact_at(&mut bytes, offset as u64).is_err() {
                // Retry on the next lookup. Never turn an I/O error into a cached miss.
                return 0;
            }
            for (slot, &entry) in line.iter().zip(bytes.as_chunks::<4>().0) {
                let item = u32::from_le_bytes(entry);
                slot.store((key << 32) | u64::from(item), Ordering::Relaxed);
                if item == 0 {
                    break;
                }
            }
            super::bucket_value(&bytes, tag)
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn snapshot_refuses_a_link_even_to_a_valid_table() {
        let dir = macos::PrivateDir::new().unwrap();
        let path = dir.0.join("model");
        let mut file = File::create(&path).unwrap();
        file.write_all(SentenceModel::MAGIC).unwrap();
        file.set_len(SentenceModel::SIZE as u64).unwrap();
        let link = dir.0.join("alias");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(SentenceModel::open(&link).is_none());
        std::fs::remove_file(link).unwrap();
    }

    #[test]
    fn cached_snapshot_survives_truncation_and_preserves_ranker_validation() {
        let dir = macos::PrivateDir::new().unwrap();
        let path = dir.0.join("model");
        let mut source = File::create_new(&path).unwrap();
        source.write_all(b"SLIMEL02").unwrap();
        source.set_len(SentenceModel::RANKED_SIZE as u64).unwrap();
        let model = SentenceModel::open(&path).unwrap();
        assert!(matches!(model.table, Table::Snapshot(_)));
        source
            .seek(SeekFrom::Start(SentenceModel::SIZE as u64))
            .unwrap();
        source.write_all(&[64]).unwrap();
        assert!(SentenceModel::open(&path).is_none());
        source.set_len(0).unwrap();
        assert!(SentenceModel::open(&path).is_none());
        assert!(model.table.valid());
        assert_eq!(model.table.ranker()[0], 0);
        assert_eq!(model.lookup(0).to_bits(), 0.0_f32.to_bits());
    }

    #[test]
    fn concurrent_cache_collisions_cannot_mix_buckets() {
        let dir = macos::PrivateDir::new().unwrap();
        let path = dir.0.join("model");
        let mut file = File::create_new(&path).unwrap();
        file.write_all(b"SLIMEL01").unwrap();
        file.set_len(SentenceModel::SIZE as u64).unwrap();
        let index = macos::SLOTS;
        for (bucket, count) in [(0, 1_u32), (index, 9_u32)] {
            file.seek(SeekFrom::Start(8 + (STRIDE * bucket) as u64))
                .unwrap();
            for tag in 1..=8 {
                file.write_all(&((count << 24) | tag).to_le_bytes())
                    .unwrap();
            }
        }
        let table = Table::open(&path).unwrap();
        std::thread::scope(|scope| {
            for (bucket, count) in [(0, 1_u32), (index, 9_u32)] {
                let table = &table;
                scope.spawn(move || {
                    for i in 0..4096 {
                        let tag = i % 8 + 1;
                        assert_eq!(table.lookup(bucket, tag), (count << 24) | tag);
                        assert_eq!(table.lookup(bucket, 9), 0);
                    }
                });
            }
        });
    }

    #[test]
    fn legacy_snapshot_preserves_first_and_last_bucket() {
        let dir = macos::PrivateDir::new().unwrap();
        let path = dir.0.join("model");
        let mut source = File::create_new(&path).unwrap();
        source.write_all(b"SLIMEL01").unwrap();
        source.set_len(SentenceModel::SIZE as u64).unwrap();
        let first = 1u32 << 24;
        let last = (9u32 << 24) | super::super::TAG;
        source.write_all(&first.to_le_bytes()).unwrap();
        source.seek(SeekFrom::End(-32)).unwrap();
        source.write_all(&last.to_le_bytes()).unwrap();
        let model = SentenceModel::open(&path).unwrap();
        assert_eq!(model.lookup(0).to_bits(), 1.0_f32.to_bits());
        assert_eq!(model.lookup(u64::MAX).to_bits(), 2.0_f32.to_bits());
    }
}
