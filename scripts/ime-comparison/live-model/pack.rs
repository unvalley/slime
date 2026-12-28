use std::io::BufRead;
use std::{
    collections::HashMap,
    fs::File,
    io::{BufReader, BufWriter, Read, Write},
};
fn next(reader: &mut BufReader<File>) -> Option<(u128, u32)> {
    let mut buf = [0; 20];
    if reader.fill_buf().unwrap().is_empty() {
        return None;
    }
    reader.read_exact(&mut buf).expect("truncated count");
    Some((
        u128::from_le_bytes(buf[..16].try_into().unwrap()),
        u32::from_le_bytes(buf[16..].try_into().unwrap()),
    ))
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let mut data = vec![0u32; 1 << 25];
    let mut readers: Vec<_> = args[2..]
        .iter()
        .map(|f| BufReader::new(File::open(f).unwrap()))
        .map(|mut r| {
            let k = next(&mut r);
            (r, k)
        })
        .collect();
    let (mut n, mut missed) = (0, 0);
    // Each shard is partitioned by the low byte of the last character.
    // Merge one partition at a time to bound resident memory.
    for b in 0..256 {
        let mut bucket = HashMap::<u128, u32>::new();
        for (r, it) in &mut readers {
            while let Some((key, count)) = *it {
                let index = 7 - key.leading_zeros() / 16;
                if (key >> (index * 16)) & 255 != b {
                    break;
                }
                *bucket.entry(key).or_default() += count;
                *it = next(r);
            }
        }
        for (x, count) in bucket {
            let mut f = 0u128;
            let mut v = x;
            while v > 0 {
                f = f << 16 | v & 65535;
                v >>= 16;
            }
            if count < [1, 3, 5, 6, 8][7 - (x.leading_zeros() / 16) as usize] {
                continue;
            }
            // Keep the eight largest quantized counts per bucket.
            let f = f as u64 ^ ((f >> 64) as u64).wrapping_mul(0xD6E8FEB86659FD93);
            let hash = (f ^ (f >> 23)).wrapping_mul(0x9E3779B185EBCA87);
            let at = (hash >> 42) as usize * 8;
            let g = &mut data[at..at + 8];
            let val = (((count as f32).log2() * 8.).round() as u32 + 1) << 24
                | ((hash >> 18) as u32 & 0xffffff);
            let pos = g
                .iter()
                .position(|x| *x == 0)
                .unwrap_or_else(|| (0..8).min_by_key(|&j| g[j]).unwrap());
            if g[pos] < val {
                g[pos] = val;
            } else {
                missed += 1;
            }
            n += 1;
        }
    }
    for (_, v) in readers {
        assert!(v.is_none());
    }
    eprintln!("processed {n}, skipped {missed}");
    let mut f = BufWriter::new(File::create(&args[1]).unwrap());
    f.write_all(b"SLIMEL01").unwrap();
    for s in data.chunks_exact_mut(8) {
        s.sort_unstable_by(|a, b| b.cmp(a));
        for v in s {
            f.write_all(&v.to_le_bytes()).unwrap();
        }
    }
    f.flush().unwrap();
}
