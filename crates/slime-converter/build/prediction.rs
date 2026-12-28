//! Derive a compact fallback for context-bound three-kana prefixes. The
//! evidence comes exclusively from the bundled lexicon, never test sentences.
use super::{BTreeMap, Entry, HashMap, Path, fs};

pub(super) fn write(words: &BTreeMap<String, Vec<Entry>>, output: &Path) {
    // Count the compounds a surface participates in. Repeated POS analyses
    // for the same spelling should not act like independent observations.
    let mut support: HashMap<&str, u32> = HashMap::new();
    for entries in words.values() {
        for (index, entry) in entries.iter().enumerate() {
            let word = entry.surface.as_str();
            if !word.is_ascii()
                && word.len() >= 9
                && !entries[..index].iter().any(|e| e.surface == word)
            {
                for n in 2..=4 {
                    let bytes = n * 'あ'.len_utf8();
                    if word.len() <= bytes {
                        break;
                    }
                    if let Some(start) = word.get(..bytes) {
                        *support.entry(start).or_default() += 1;
                    }
                    if let Some(end) = word.get(word.len() - bytes..) {
                        *support.entry(end).or_default() += 1;
                    }
                }
            }
        }
    }

    let mut groups = BTreeMap::<&str, Vec<(i32, &str, &str)>>::new();
    for (reading, entries) in words {
        if !(4..=6).contains(&reading.chars().count())
            || !reading.chars().all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'))
        {
            continue;
        }
        for entry in entries {
            let surface = entry.surface.as_str();
            let cost = i32::from(entry.word_cost);
            if !super::completion::extra(
                entry.left_id,
                surface,
                cost,
                3,
                reading.chars().count() - 3,
            ) {
                continue;
            }
            let count = support.get(surface).copied().unwrap_or_default();
            let bonus = (count + 1).ilog2().min(8).cast_signed() * 300;
            let score = cost - bonus + if entry.left_id == 1920 { 1200 } else { 0 };
            groups
                .entry(&reading[..3 * 'あ'.len_utf8()])
                .or_default()
                .push((score, reading, surface));
        }
    }
    let mut index = fst::MapBuilder::memory();
    let mut data = String::new();
    for (prefix, mut candidates) in groups {
        // In a dense neighborhood (e.g. ちゅう), even a frequent word
        // like 中国 is a poor guess. Wait for the next kana instead.
        if candidates.len() > 32 {
            continue;
        }
        candidates.sort_unstable();
        let (best, reading, surface) = candidates[0];
        // Multiple spellings of the same stem provide little ambiguity.
        if best > 4700
            || candidates
                .iter()
                .skip(1)
                .take_while(|c| c.0 < best + 650)
                .any(|&(_, _, s)| !s.starts_with(surface) && !surface.starts_with(s))
        {
            continue;
        }
        index
            .insert(prefix, data.len() as u64)
            .expect("sorted predictor keys");
        data.push_str(reading);
        data.push('\t');
        data.push_str(surface);
        data.push('\n');
    }
    fs::write(
        output.join("short-predictions.fst"),
        index.into_inner().expect("prediction FST"),
    )
    .expect("write prediction keys");
    fs::write(output.join("short-predictions.tsv"), data).expect("write predictions");
}
