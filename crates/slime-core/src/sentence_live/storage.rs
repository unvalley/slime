//! Storage is selected once when loading the shared sentence model.
use super::SentenceModel;
use std::fs::File;
use std::io::Read;
use std::path::Path;

pub(super) enum Table {
    Owned(Vec<u8>),
    #[cfg(target_os = "macos")]
    Mapped(macos::Mapping),
}

impl std::ops::Deref for Table {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Owned(bytes) => bytes,
            #[cfg(target_os = "macos")]
            Self::Mapped(map) => map,
        }
    }
}

impl Table {
    pub(super) fn open(path: &Path) -> Option<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NONBLOCK);
        }
        let file = options.open(path).ok()?;
        let meta = file.metadata().ok()?;
        let size = usize::try_from(meta.len()).ok()?;
        if !meta.is_file() || !matches!(size, SentenceModel::SIZE | SentenceModel::RANKED_SIZE) {
            return None;
        }
        #[cfg(target_os = "macos")]
        if let Some(map) = macos::Mapping::snapshot(&file, size) {
            return Some(Self::Mapped(map));
        }
        // Preserve high-accuracy scoring on filesystems without cloning.
        let mut bytes = Vec::with_capacity(size);
        file.take(meta.len()).read_to_end(&mut bytes).ok()?;
        (bytes.len() == size).then_some(Self::Owned(bytes))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::File;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::DirBuilderExt;
    use std::path::PathBuf;
    use std::ptr::NonNull;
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

    pub(in super::super) struct Mapping {
        start: NonNull<u8>,
        len: usize,
    }

    // SAFETY: The mapping owns an unlinked, immutable snapshot. Only
    // shared slices are exposed, and the last owner releases the mapping.
    unsafe impl Send for Mapping {}
    unsafe impl Sync for Mapping {}

    impl Mapping {
        pub(super) fn snapshot(source: &File, len: usize) -> Option<Self> {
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
            // SAFETY: The private clone has no writers and the length was
            // rechecked after unlinking. mmap retains the file until munmap.
            let ptr = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    len,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            if ptr == libc::MAP_FAILED {
                return None;
            }
            let Some(start) = NonNull::new(ptr.cast()) else {
                // SAFETY: A successful null mapping cannot form a Rust slice.
                unsafe { libc::munmap(ptr, len) };
                return None;
            };
            let map = Self { start, len };
            // First use probes scattered buckets. Prefault on the background
            // loader without pinning pages or creating dirty copies.
            // Coalesce disk reads before touching the pages. If the hint is
            // unavailable the same loop still warms the mapping.
            let read_ahead = libc::radvisory {
                ra_offset: 0,
                ra_count: i32::try_from(len).ok()?,
            };
            // SAFETY: F_RDADVISE reads a radvisory from this live pointer.
            unsafe {
                libc::fcntl(file.as_raw_fd(), libc::F_RDADVISE, &raw const read_ahead);
            }
            for page in map.chunks(4096) {
                std::hint::black_box(page[0]);
            }
            Some(map)
        }
    }

    impl std::ops::Deref for Mapping {
        type Target = [u8];

        fn deref(&self) -> &[u8] {
            // SAFETY: The validated range remains readable until drop.
            unsafe { std::slice::from_raw_parts(self.start.as_ptr(), self.len) }
        }
    }

    impl Drop for Mapping {
        fn drop(&mut self) {
            // SAFETY: This is the unique owner of the original mmap range.
            unsafe { libc::munmap(self.start.as_ptr().cast(), self.len) };
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom, Write};

    #[test]
    fn mapped_snapshot_survives_truncation_and_preserves_ranker_validation() {
        let dir = macos::PrivateDir::new().unwrap();
        let path = dir.0.join("model");
        let mut source = File::create_new(&path).unwrap();
        source.write_all(b"SLIMEL02").unwrap();
        source.set_len(SentenceModel::RANKED_SIZE as u64).unwrap();
        let model = SentenceModel::open(&path).unwrap();
        assert!(matches!(model.table, Table::Mapped(_)));
        source
            .seek(SeekFrom::Start(SentenceModel::SIZE as u64))
            .unwrap();
        source.write_all(&[64]).unwrap();
        assert!(SentenceModel::open(&path).is_none());
        source.set_len(0).unwrap();
        assert!(SentenceModel::open(&path).is_none());
        assert_eq!(&model.table[..8], b"SLIMEL02");
        assert_eq!(model.table[SentenceModel::SIZE], 0);
        assert_eq!(model.lookup(0).to_bits(), 0.0_f32.to_bits());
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
