use std::{
    collections::HashSet,
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
};
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let exclusions = std::fs::read_to_string(&args[1]).unwrap();
    let block: HashSet<_> = exclusions.lines().collect();
    // Exclude exact matches and shared stretches of 12 Japanese characters.
    // The bit filter avoids a full hash set lookup on every byte.
    let mut windows = HashSet::new();
    let mut bits = vec![false; 1 << 22];
    let ix = |x: &[u8]| {
        (u64::from_le_bytes(x[..8].try_into().unwrap()).wrapping_mul(0x9E3779B185EBCA87) >> 42)
            as usize
    };
    for w in &block {
        for s in w.as_bytes().windows(36) {
            windows.insert(s);
            bits[ix(s)] = true;
        }
    }
    let mut out = BufWriter::new(File::create(&args[2]).unwrap());
    let mut shards: Vec<Vec<u128>> = (0..256).map(|_| Vec::new()).collect();
    for arg in &args[4..] {
        let (cap, file) = arg.split_once(':').unwrap();
        let limit = cap.parse::<usize>().unwrap();
        let mut n = 0;
        let mut skipped = 0;
        let skip = args[3].parse::<usize>().unwrap();
        for line in BufReader::new(File::open(file).unwrap()).lines() {
            let line = line.expect("read corpus");
            if n >= limit {
                break;
            }
            let active = n >= skip;
            for s in line.split(['。', '！', '？', '!', '?']) {
                let s = s.trim();
                if s.is_empty()
                    || block.contains(s)
                    || s.as_bytes()
                        .windows(36)
                        .any(|a| bits[ix(a)] && windows.contains(a))
                {
                    skipped += 1;
                    continue;
                }
                // Reserve zero for padding and reset on out-of-alphabet symbols.
                let mut key = ('。' as u128) << 64;
                for c in s.chars().chain(['。']) {
                    if !matches!(c,'ぁ'..='ヿ'|'一'..='鿿'|'々'|'、'|'。') {
                        key = 0;
                        continue;
                    }
                    let ch = c as u128;
                    key = key >> 16 | ch << 64;
                    if active {
                        shards[(ch & 255) as usize].push(key);
                    }
                    n += 1;
                }
            }
        }
        eprintln!("{file} {n} {skipped}");
    }
    // Reversed UTF-16 windows sharing a suffix sort adjacent. Count all
    // five orders in one pass, discarding rare longer sequences.
    for mut keys in shards {
        keys.sort_unstable();
        let mut prev = [0u128; 5];
        let mut counts = [0u32; 5];
        for key in keys.into_iter().chain([0]) {
            let mut v = key;
            for i in (0..5).rev() {
                if v == prev[i] {
                    for a in &mut counts[..=i] {
                        *a += 1;
                    }
                    break;
                }
                if counts[i] >= [1, 1, 2, 2, 3][i] && prev[i] & 65535 != 0 {
                    out.write_all(&prev[i].to_le_bytes()).unwrap();
                    out.write_all(&counts[i].to_le_bytes()).unwrap();
                }
                prev[i] = v;
                counts[i] = 1;
                v >>= 16;
            }
        }
    }
    out.flush().unwrap();
}
