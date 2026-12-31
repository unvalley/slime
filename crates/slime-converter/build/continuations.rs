//! Offline noun continuations. Keep lookup independent of the size of
//! the vocabulary, especially for dense prefixes such as しょう.
use super::{BTreeMap, Entry, HashMap, Path, env, fs};

// Frequencies of suffixes, time expressions and names
// also include their uses inside other words. Discount
// that evidence when proposing a new independent noun.
fn independent_noun_penalty(left_id: u16) -> i32 {
    match left_id {
        1841 | 1850 | 1851 | 1927 => 0,
        1931 => 6000,
        _ => 3500,
    }
}

// Lexicalized nouns such as 機械 and 状況 have their own POS and
// sometimes a zero cost. Require a longer stem and contextual evidence
// before preferring them to ordinary nouns with comparable frequency.
fn noun_cost(entry: &Entry, frequency: u16) -> (i32, usize) {
    let cost = i32::from(entry.word_cost);
    let bonus = i32::from(frequency) * 15;
    if matches!(entry.left_id, 1853..=1898) {
        (cost.max(6_500) - bonus, 4)
    } else {
        (cost - bonus, 3)
    }
}

fn ordinary_noun(pos: u16) -> bool {
    matches!(pos,1841|1850|1851|1853..=1898|1902|1909|1913|1920|1924..=1929|1931|2040)
}

// The negative penalty tags entries which require evidence from the
// neighboring word. Never overwrite a regular noun with the same spelling.
fn continuation(
    entry: &Entry,
    peers: &[Entry],
    frequency: Option<u16>,
) -> Option<(i32, usize, i32)> {
    let surface = &entry.surface;
    if surface.chars().nth(1).is_none()
        || !surface.chars().any(|c| matches!(c,'ァ'..='ヺ'|'一'..='鿿'))
    {
        return None;
    }
    let (freq, penalty) = if ordinary_noun(entry.left_id) {
        (frequency?, independent_noun_penalty(entry.left_id))
    } else {
        let name = matches!(entry.left_id, 1921..=1923)
            && frequency.is_some_and(|f| f >= 300)
            && surface.chars().all(|c| matches!(c, 'ァ'..='ヺ' | 'ー'));
        // A compound verb stem can be a noun (読み聞かせ). Tokenizers
        // often count its components separately, so allow missing counts.
        let nominal = matches!(entry.left_id, 701 | 836)
            && entry.word_cost <= 5500
            && surface
                .chars()
                .filter(|c| matches!(c, '一'..='鿿'))
                .nth(1)
                .is_some();
        if !(name || nominal)
            || peers
                .iter()
                .any(|e| e.surface == entry.surface && ordinary_noun(e.left_id))
        {
            return None;
        }
        (frequency.unwrap_or(250), -1)
    };
    let (cost, minimum) = noun_cost(entry, freq);
    (cost <= 3500).then_some((cost, minimum, penalty))
}

pub(super) fn write(words: &BTreeMap<String, Vec<Entry>>, output: &Path) {
    println!("cargo::rerun-if-env-changed=SLIME_COMPLETION_FREQUENCIES");

    let mut index = fst::MapBuilder::memory();
    let mut data = String::new();
    if let Some(path) = env::var_os("SLIME_COMPLETION_FREQUENCIES") {
        let path = Path::new(&path);
        println!("cargo::rerun-if-changed={}", path.display());
        let source = fs::read_to_string(path).expect("read optional word frequencies");
        let frequencies: HashMap<_, _> = source
            .lines()
            .map(|line| {
                let (word, value) = line.split_once('\t').expect("word and frequency");
                (
                    word,
                    value
                        .parse::<u16>()
                        .expect("frequency in hundredths of log10 per billion"),
                )
            })
            .collect();
        write_vectors(output, &frequencies);
        let mut groups = BTreeMap::<&str, Vec<(i32, &str, &str, i32)>>::new();
        for (reading, entries) in words {
            let length = reading.chars().count();
            if !(4..=17).contains(&length)
                || !reading.chars().all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'))
            {
                continue;
            }
            for entry in entries {
                let surface = entry.surface.as_str();
                let Some((cost, minimum, penalty)) =
                    continuation(entry, entries, frequencies.get(surface).copied())
                else {
                    continue;
                };
                for n in 1..=5.min(length - minimum) {
                    let prefix = &reading[..(length - n) * 'あ'.len_utf8()];
                    // A single extra kana saves little typing. Longer
                    // predictions need stronger lexical evidence.
                    let distance = [0, 1600, 0, 1600, 3500, 4800][n];
                    groups.entry(prefix).or_default().push((
                        cost + distance,
                        reading,
                        surface,
                        penalty,
                    ));
                }
            }
        }
        for (prefix, mut entries) in groups {
            entries.sort_unstable_by_key(|&(s, r, w, p)| (p < 0, s, r, w, p));
            let mut emitted = Vec::with_capacity(20);
            for (score, reading, surface, penalty) in entries {
                if score > 3500 {
                    continue;
                }
                if emitted.len() >= 20 {
                    break;
                }
                if emitted.contains(&surface) {
                    continue;
                }
                if emitted.is_empty() {
                    index
                        .insert(prefix, data.len() as u64)
                        .expect("sorted continuations");
                } else {
                    data.push('\t');
                }
                emitted.push(surface);
                data.push_str(&score.to_string());
                data.push('\t');
                data.push_str(&penalty.to_string());
                data.push('\t');
                data.push_str(reading);
                data.push('\t');
                data.push_str(surface);
            }
            if !emitted.is_empty() {
                data.push('\n');
            }
        }
    } else {
        write_vectors(output, &HashMap::new());
    }
    fs::write(
        output.join("continuations.fst"),
        index.into_inner().expect("completion FST"),
    )
    .expect("write FST");
    fs::write(output.join("continuations.tsv"), data).expect("write continuations");
}

// Word vectors are normalized and quantized offline. The FST contains
// offsets only, so startup never reads the whole table into the heap.
fn write_vectors(output: &Path, frequencies: &HashMap<&str, u16>) {
    // Token frequencies can be present even for loanwords without a
    // vector. Keep these independent of the LIVE vector vocabulary.
    let mut kana = fst::MapBuilder::memory();
    let mut entries: Vec<_> = frequencies
        .iter()
        .filter(|(w, f)| **f >= 150 && w.chars().all(|c| matches!(c, 'ァ'..='ヺ' | 'ー')))
        .collect();
    entries.sort_unstable();
    for (word, freq) in entries {
        kana.insert(word, u64::from(*freq))
            .expect("sorted katakana keys");
    }
    fs::write(
        output.join("katakana.fst"),
        kana.into_inner().expect("katakana frequencies"),
    )
    .expect("write katakana frequencies");
    println!("cargo::rerun-if-env-changed=SLIME_COMPLETION_VECTORS");
    let mut index = fst::MapBuilder::memory();
    let mut data = Vec::new();
    if let Some(path) = env::var_os("SLIME_COMPLETION_VECTORS") {
        let path = Path::new(&path);
        println!("cargo::rerun-if-changed={}", path.display());
        let bytes = fs::read(path).expect("read completion vectors");
        let mut rows = bytes.as_slice();
        while !rows.is_empty() {
            let len = usize::from(rows[0]);
            let (word, tail) = rows[1..].split_at(len);
            let (vector, rest) = tail.split_at(150);
            index
                .insert(word, data.len() as u64)
                .expect("sorted vector keys");
            data.extend_from_slice(vector);
            let key = std::str::from_utf8(word).expect("UTF-8 vector key");
            let frequency = frequencies.get(key).copied().unwrap_or_default();
            data.extend_from_slice(&frequency.to_le_bytes());
            rows = rest;
        }
    }
    fs::write(
        output.join("word-vectors.fst"),
        index.into_inner().expect("vector FST"),
    )
    .expect("write vector keys");
    fs::write(output.join("word-vectors.bin"), data).expect("write vectors");
}
