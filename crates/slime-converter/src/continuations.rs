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

pub(crate) fn rank(line: &'static str, lead: &str) -> Vec<(&'static str, &'static str)> {
    if line.is_empty() {
        return Vec::new();
    }
    let context = context_vector(lead);
    let mut fields = line.split('\t');
    let mut results = Vec::new();
    while let (Some(cost), Some(reading), Some(word)) =
        (fields.next(), fields.next(), fields.next())
    {
        let bonus = context
            .zip(vector(word))
            .map_or(0, |(left, right)| similarity(left, right) * 9);
        let score = cost.parse::<i32>().expect("compiled cost") - bonus;
        results.push((score, reading, word));
    }
    results.sort_unstable();
    results
        .into_iter()
        .take(3)
        .map(|(_, r, w)| (r, w))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_menu_keeps_full_readings_and_uses_cost_without_context() {
        let entries = "5\tかいかん\t会館\t1\tかいかん\t開館\t7\tかいかく\t改革\t3\tかいかい\t開会";
        assert_eq!(
            rank(entries, ""),
            [
                ("かいかん", "開館"),
                ("かいかい", "開会"),
                ("かいかん", "会館")
            ]
        );
        assert_eq!(rank("", "図書館の"), [] as [(&str, &str); 0]);
    }

    #[test]
    fn both_components_are_signed_and_unrelated_words_receive_no_bonus() {
        assert_eq!(similarity(&[0x98; 150], &[0x8a; 150]), 0);
        assert_eq!(similarity(&[0x97; 150], &[0x79; 150]), 0);
        assert_eq!(similarity(&[0x97; 150], &[0x97; 150]), 140);
    }
}
