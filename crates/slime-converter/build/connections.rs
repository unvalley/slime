//! Compile Mozc's sparse rows into a constant-time lookup. For each
//! group of 64 left IDs, store one presence mask and an offset into
//! the packed exceptions. The first values are the per-row defaults.
use std::{fs, path::Path};

pub(super) fn write(data: &Path, out: &Path) {
    let source = data.join("mozc-connection.bin");
    println!("cargo::rerun-if-changed={}", source.display());
    let bytes = fs::read(source).expect("connection matrix");
    assert_eq!(&bytes[..4], b"UCN2");
    let size = usize::from(u16::from_le_bytes([bytes[4], bytes[5]]));
    let (offsets, rest) = bytes[8..].split_at(4 * (size + 1));
    let (defaults, entries) = rest.split_at(2 * size);
    let offsets = offsets.as_chunks::<4>().0;
    let mut values = defaults.to_vec();
    let mut blocks = vec![[0_u8; 12]; size.div_ceil(64) * size];
    for (right, pair) in offsets.windows(2).enumerate() {
        let start = u32::from_le_bytes(pair[0]) as usize * 4;
        let end = u32::from_le_bytes(pair[1]) as usize * 4;
        let mut entries = entries[start..end].as_chunks::<4>().0;
        for group in 0..size.div_ceil(64) {
            let base = u32::try_from(values.len() / 2).expect("connection index");
            let mut mask = 0_u64;
            while let Some(&[lo, hi, a, b]) = entries.first() {
                let left = usize::from(u16::from_le_bytes([lo, hi]));
                if left / 64 != group {
                    break;
                }
                let bit = 1_u64 << (left % 64);
                assert!(
                    left < size && bit > mask,
                    "expected sorted unique connection IDs"
                );
                mask |= bit;
                values.extend_from_slice(&[a, b]);
                entries = &entries[1..];
            }
            // Adjacent predecessors usually share the incoming left ID.
            let block = &mut blocks[group * size + right];
            block[..8].copy_from_slice(&mask.to_le_bytes());
            block[8..].copy_from_slice(&base.to_le_bytes());
        }
        assert!(entries.is_empty(), "connection ID outside the matrix");
    }
    fs::write(out.join("connection-blocks.bin"), blocks.as_flattened()).expect("write masks");
    fs::write(out.join("connection-values.bin"), values).expect("write costs");
    println!("cargo::rustc-env=SLIME_CONNECTION_SIZE={size}");
}
