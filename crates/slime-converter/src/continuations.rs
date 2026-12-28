//! Semantic tie-breaking for the bounded continuation list. One vector
//! covers 300 signed, four-bit components, biased by eight.
use std::sync::OnceLock;

type Vector = [u8; 150];

fn vector(word: &str) -> Option<&'static Vector> {
    static INDEX: OnceLock<fst::Map<&'static [u8]>> = OnceLock::new();
    const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/word-vectors.bin"));
    let index = INDEX.get_or_init(|| {
        fst::Map::new(&include_bytes!(concat!(env!("OUT_DIR"), "/word-vectors.fst"))[..])
            .expect("word vector index")
    });
    let start = usize::try_from(index.get(word)?).ok()?;
    DATA.get(start..start + 150)?.try_into().ok()
}

fn similarity(a: &Vector, b: &Vector) -> i32 {
    let mut sum = 0;
    for (&left, &right) in a.iter().zip(b) {
        let (l, r) = (i32::from(left), i32::from(right));
        sum += ((l & 15) - 8) * ((r & 15) - 8) + ((l >> 4) - 8) * ((r >> 4) - 8);
    }
    // Unit vectors scaled by 40. Ignore weak correlations.
    (sum - 160).max(0)
}

fn context_vector(lead: &str) -> Option<&'static Vector> {
    let stem = lead.strip_suffix(|_: char| true).unwrap_or(lead);
    stem.char_indices()
        .rev()
        .skip(1)
        .take(6)
        .map(|(i, _)| &stem[i..])
        .filter_map(vector)
        .last()
}

pub(crate) fn relevance(lead: &str, word: &str) -> Option<i32> {
    Some(similarity(context_vector(lead)?, vector(word)?))
}

pub(crate) fn rank(
    line: &'static str,
    lead: &str,
    automatic: bool,
) -> Vec<(&'static str, &'static str)> {
    if line.is_empty() {
        return Vec::new();
    }
    let context = context_vector(lead);
    let mut fields = line.split('\t');
    let mut results = Vec::new();
    while let (Some(cost), Some(penalty), Some(reading), Some(word)) =
        (fields.next(), fields.next(), fields.next(), fields.next())
    {
        let related = context
            .zip(vector(word))
            .map_or(0, |(a, b)| similarity(a, b));
        let penalty = penalty.parse::<i32>().expect("compiled penalty");
        let score = cost.parse::<i32>().expect("compiled cost")
            + if automatic {
                // A katakana stem carries phonetic evidence even when
                // the contextual word is absent from the vector table.
                let phonetic = if word.chars().all(|c| matches!(c, 'ァ'..='ヺ' | 'ー')) {
                    2400
                } else {
                    0
                };
                penalty - related * 14 - phonetic
            } else {
                -related * 9
            };
        results.push((score, reading, word, related, penalty));
    }
    results.sort_unstable();
    // A crowded prefix without context or a clear winner should not
    // open a menu. Preserve independently sourced suggestions.
    if automatic && results.len() >= 5 {
        let (score, _, _, related, penalty) = results[0];
        let required_gap = if penalty > 0 { 2000 } else { 700 };
        if related < 240 && results[1].0 - score < required_gap {
            return Vec::new();
        }
    }
    results
        .into_iter()
        .take(3)
        .map(|(_, r, w, ..)| (r, w))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_automatic_predictions_require_evidence() {
        let crowded = "5\t0\tかいかん\t会館\t1\t0\tかいかん\t開館\t7\t0\tかいかく\t改革\t3\t0\tかいかい\t開会\t8\t0\tかいかん\t快感";
        assert_eq!(rank(crowded, "", true), [] as [(&str, &str); 0]);
        assert_eq!(rank(crowded, "", false)[0].1, "開館");
        let terms = "1\t3500\tしょうじ\t庄司\t500\t0\tしょうじ\t障子";
        assert_eq!(rank(terms, "", true)[0].1, "障子");
        assert_eq!(rank(terms, "", false)[0].1, "庄司");
    }

    #[test]
    fn bounded_menu_keeps_full_readings_and_uses_cost_without_context() {
        let entries = "5\t0\tかいかん\t会館\t1\t0\tかいかん\t開館\t7\t0\tかいかく\t改革\t3\t0\tかいかい\t開会";
        assert_eq!(
            rank(entries, "", false),
            [
                ("かいかん", "開館"),
                ("かいかい", "開会"),
                ("かいかん", "会館")
            ]
        );
        assert_eq!(rank("", "図書館の", true), [] as [(&str, &str); 0]);
    }

    #[test]
    fn both_components_are_signed_and_unrelated_words_receive_no_bonus() {
        assert_eq!(similarity(&[0x98; 150], &[0x8a; 150]), 0);
        assert_eq!(similarity(&[0x97; 150], &[0x79; 150]), 0);
        assert_eq!(similarity(&[0x97; 150], &[0x97; 150]), 140);
    }
}
