//! Semantic tie-breaking for the bounded continuation list. One vector
//! covers 300 signed, four-bit components, biased by eight.
use std::sync::OnceLock;

type Vector = [u8; 150];

fn index() -> &'static fst::Map<&'static [u8]> {
    static INDEX: OnceLock<fst::Map<&'static [u8]>> = OnceLock::new();
    INDEX.get_or_init(|| {
        fst::Map::new(&include_bytes!(concat!(env!("OUT_DIR"), "/word-vectors.fst"))[..])
            .expect("word vector index")
    })
}

const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/word-vectors.bin"));

fn vector(word: &str) -> Option<&'static Vector> {
    let start = usize::try_from(index().get(word)?).ok()?;
    DATA.get(start..start + 150)?.try_into().ok()
}

fn frequency(word: &str) -> Option<u16> {
    let start = usize::try_from(index().get(word)?).ok()? + 150;
    Some(u16::from_le_bytes(
        DATA.get(start..start + 2)?.try_into().ok()?,
    ))
}

impl super::Dictionary {
    /// Only continue a frequent, already displayed word if one of
    /// its extensions is also common. Leave short fragments alone.
    #[must_use]
    pub fn frequent_complete_word(shown: &str, suggestions: &[String]) -> bool {
        shown.chars().all(|c| matches!(c, '一'..='鿿' | '々'))
            && suggestions.iter().all(|s| {
                s.strip_prefix(shown)
                    .is_some_and(|tail| tail.chars().count() >= 2)
            })
            && frequency(shown).is_some_and(|base| {
                base >= 350
                    && suggestions
                        .iter()
                        .all(|s| frequency(s).is_none_or(|f| f.saturating_add(100) < base))
            })
    }

    /// Reorder an existing menu only. A longer compound should not
    /// jump ahead of its base, even when the tokenizer undercounts it.
    pub fn prefer_frequent_spelling(menu: &mut [String], lead: &str) {
        let Some((first, rest)) = menu.split_first() else {
            return;
        };
        let Some(first) = first.strip_prefix(lead) else {
            return;
        };
        let contextual = !lead.is_empty();
        if contextual && !super::is_full_katakana_surface(first) {
            return;
        }
        // Frequencies are hundredths of a log10 unit. Require at
        // least a fivefold advantage (eightfold after a particle).
        let minimum = frequency(first)
            .unwrap_or_default()
            .saturating_add(if contextual { 90 } else { 70 })
            .max(300);
        if let Some((i, _)) = rest
            .iter()
            .enumerate()
            .filter_map(|(i, w)| Some((i, w.strip_prefix(lead)?)))
            .filter(|(_, w)| {
                !w.starts_with(first)
                    && (!contextual
                        || (w.len() >= first.len() && super::is_full_katakana_surface(w)))
            })
            .filter_map(|(i, w)| Some((i, frequency(w)?)))
            .filter(|(_, f)| *f >= minimum)
            .max_by_key(|(_, f)| *f)
        {
            if contextual
                && let Some(score) = relevance(lead, first)
                && score >= 180
                && !super::Dictionary::supports_extension(lead, &menu[i + 1][lead.len()..], score)
            {
                return;
            }
            menu[..=i + 1].rotate_right(1);
        }
    }
}

fn dot(a: &Vector, b: &Vector) -> i32 {
    let mut sum = 0;
    for (&left, &right) in a.iter().zip(b) {
        let (l, r) = (i32::from(left), i32::from(right));
        sum += ((l & 15) - 8) * ((r & 15) - 8) + ((l >> 4) - 8) * ((r >> 4) - 8);
    }
    sum
}

fn similarity(a: &Vector, b: &Vector) -> i32 {
    let sum = dot(a, b);
    // Unit vectors scaled by 40. Ignore weak correlations.
    (sum - 160).max(0)
}

// Greedy longest content word in a single FST walk. Hiragana function
// words carry little semantic evidence and can hide the next noun.
fn longest_word(text: &str) -> Option<(usize, &'static Vector, u16)> {
    let fst = index().as_fst();
    let mut node = fst.root();
    let mut output = fst::raw::Output::zero();
    let mut best = None;
    for (i, &byte) in text.as_bytes().iter().take(21).enumerate() {
        let Some(t) = node.find_input(byte) else {
            break;
        };
        let edge = node.transition(t);
        output = output.cat(edge.out);
        node = fst.node(edge.addr);
        if node.is_final()
            && text
                .get(..=i)?
                .contains(|c| matches!(c,'一'..='鿿'|'ァ'..='ヺ'))
        {
            best = Some((i + 1, output.cat(node.final_output()).value()));
        }
    }
    let (len, offset) = best?;
    let offset = usize::try_from(offset).ok()?;
    let (v, f) = DATA.get(offset..offset + 152)?.split_at(150);
    Some((
        len,
        v.try_into().ok()?,
        u16::from_le_bytes(f.try_into().ok()?),
    ))
}

/// Coverage, word frequency and semantic coherence for the live
/// sentence ranker. A missing optional vector index disables reranking.
#[must_use]
pub fn sentence_context(mut text: &str) -> Option<[f32; 12]> {
    if DATA.is_empty() {
        return None;
    }
    let mut x = [0_f32; 12];
    let mut history = [None; 12];
    let mut cursor = 0;
    while let Some(first) = text.chars().next() {
        let Some((len, vector, freq)) = longest_word(text) else {
            text = &text[first.len_utf8()..];
            continue;
        };
        x[0] += 1.;
        x[1] += f32::from(u8::try_from(text[..len].chars().count()).ok()?);
        x[2] += f32::from(freq);
        x[if len == first.len_utf8() { 3 } else { 4 }] += 1.;
        let mut peak = 0_f32;
        for &prior in history.iter().flatten() {
            // Each product is at most 64, with 300 components.
            let similarity = f32::from(i16::try_from(dot(vector, prior)).ok()?);
            peak = peak.max(similarity);
            x[5] += similarity;
            for (bin, threshold) in x[6..9].iter_mut().zip([200., 400., 600.]) {
                *bin += (similarity - threshold).max(0.);
            }
        }
        x[9] += peak;
        x[10] = x[10].max(peak);
        x[11] += (peak - 400.).max(0.);
        history[cursor] = Some(vector);
        cursor = (cursor + 1) % history.len();
        text = &text[len..];
    }
    Some(x)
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
        // A productive construction can be more informative than
        // the noun before the particle (地域を中心, 子供を対象).
        let construction = match (lead.chars().next_back(), word) {
            (Some('を'), "中心" | "対象") | (Some('に'), "申し訳") => 4800,
            _ => 0,
        };
        let score = cost.parse::<i32>().expect("compiled cost") - construction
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
