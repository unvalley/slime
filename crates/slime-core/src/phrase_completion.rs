//! Recover a compound across an unmarked boundary. Keep the visible
//! lead intact. Only a well-attested join can open a new menu.
use super::{SlimeEngine, is_likely_particle_character, is_live_converted_character};

fn phonetic_split<'a>(text: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
    let (lead, tail) = text.split_at_checked(text.len().checked_sub(suffix.len())?)?;
    suffix
        .chars()
        .all(|c| super::is_hiragana(c) || c == 'ー')
        .then_some(())?;
    suffix
        .chars()
        .zip(tail.chars())
        .all(|(a, b)| a == b || (super::is_hiragana(a) && u32::from(a) + 96 == u32::from(b)))
        .then_some((lead, tail))
}

// A checkpoint captured before sentence conversion can turn a whole
// earlier clause back into kana. Ignore the active end of the word and
// require both a loss of kanji and a substantial expansion in kana.
fn reverts_clause(text: &str, item: &str) -> bool {
    if text.len() < 8 * 'あ'.len_utf8() || item.len() < 6 * 'あ'.len_utf8() {
        return false;
    }
    let common = text
        .chars()
        .zip(item.chars())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len_utf8())
        .sum::<usize>();
    let (before, after) = (&text[common..], &item[common..]);
    if before.len() < 6 * 'あ'.len_utf8()
        || after.len() < 5 * 'あ'.len_utf8()
        || before
            .chars()
            .rev()
            .skip(3)
            .filter(|&c| super::is_kanji_character(c))
            .nth(1)
            .is_none()
    {
        return false;
    }
    let kana = |s: &str| {
        s.chars()
            .rev()
            .skip(2)
            .filter(|&c| super::is_hiragana(c))
            .count()
    };
    kana(after) >= kana(before) + 3
}

impl SlimeEngine {
    pub(super) fn filter_phrase_menu(&self, text: &str, items: &mut Vec<String>) {
        if items.is_empty()
            || self.sentence_model.is_none()
            || !self.edit.prefix.is_empty()
            || self.is_private()
            || self.live_preview_suppressed
            || !self.preferences.live_conversion
        {
            return;
        }
        let settled = self.romaji.pending().is_empty();
        if settled {
            self.preserve_visible_lead(text, items);
        }
        if (settled && self.breaks_inflection(text, &items[0])) || reverts_clause(text, &items[0]) {
            items.clear();
        }
    }

    // A menu may have been built from a checkpoint captured before
    // sentence scoring. Reuse the displayed prefix only if both versions
    // split at the same particle and the suffix accounts for all kana.
    fn preserve_visible_lead(&self, text: &str, items: &mut [String]) {
        if self.reading.len() < 10 * 'あ'.len_utf8() {
            return;
        }
        let Some((lead, offset)) = self.noun_boundary(&self.reading) else {
            return;
        };
        let Some(particle) = lead.chars().next_back() else {
            return;
        };
        if offset < 7 * 'あ'.len_utf8()
            || text.starts_with(&lead)
            || !(is_likely_particle_character(particle) || matches!(particle, '、' | 'や'))
            || !items.iter().all(|item| item.starts_with(&lead))
        {
            return;
        }
        let Some((shown, _)) = self.compound_split(text, &self.reading[offset..]) else {
            return;
        };
        // A change between two fully converted homophones is not
        // evidence of a stale checkpoint. Only restore converted text.
        let kana = |s: &str| s.chars().filter(|&c| super::is_hiragana(c)).count();
        if shown.ends_with(particle)
            && kana(shown) < kana(&lead)
            && shown.contains(is_live_converted_character)
            && !self
                .user_data
                .has_personalization_in_reading(&self.reading[..offset], false)
        {
            for item in items {
                item.replace_range(..lead.len(), shown);
            }
        }
    }

    // Keep common inflections intact when the alternative would cut
    // across them, e.g. 大きい → 大木岩松. Compare the same left context.
    fn breaks_inflection(&self, text: &str, item: &str) -> bool {
        let Some(model) = self.sentence_model else {
            return false;
        };
        if text.len() < 4 * 'あ'.len_utf8()
            || text.ends_with(is_likely_particle_character)
            || !text.chars().rev().take(2).all(super::is_hiragana)
            || item.starts_with(text)
        {
            return false;
        }
        let common = text
            .chars()
            .zip(item.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum::<usize>();
        let (left, right) = text.split_at(common);
        if left.chars().nth(1).is_none()
            || !(2..=4).contains(&right.chars().count())
            || item[common..].chars().nth(1).is_none()
        {
            return false;
        }
        let a = model.join_count(left, right);
        a >= 100.
            && a > 16. * model.join_count(left, &item[common..])
            && (right.chars().count() == 2 || model.confirms_noun(left, right))
    }

    fn compound_split<'a>(&self, text: &'a str, suffix: &str) -> Option<(&'a str, &'a str)> {
        phonetic_split(text, suffix)
            .or_else(|| self.dictionary.written_suffix(suffix, text))
            .or_else(|| {
                // The last kana may still be raw, e.g. 主っ in しゅっ.
                let last = suffix.chars().next_back()?;
                let head = text.strip_suffix(last)?;
                let (lead, _) = self
                    .dictionary
                    .written_suffix(suffix.strip_suffix(last)?, head)?;
                Some(text.split_at(lead.len()))
            })
    }

    pub(super) fn phrase_continuations(&self, text: &str, items: &mut Vec<String>) {
        let Some(model) = self.sentence_model else {
            return;
        };
        let reading = &self.reading;
        if self.live_preview_suppressed
            || self.is_private()
            || !self.preferences.live_conversion
            || !self.edit.prefix.is_empty()
            || !self.romaji.pending().is_empty()
            || !(15..=96).contains(&reading.len())
            || !text.contains(is_live_converted_character)
        {
            return;
        }
        for bytes in (3..=10).rev().map(|n| n * 'あ'.len_utf8()) {
            let Some(start) = reading
                .len()
                .checked_sub(bytes)
                .filter(|&i| reading.is_char_boundary(i))
            else {
                continue;
            };
            let suffix = &reading[start..];
            if start == 0 || !self.dictionary.has_noun_continuations(suffix) {
                continue;
            }
            let Some((lead, tail)) = self.compound_split(text, suffix) else {
                continue;
            };
            if lead.is_empty() || self.user_data.has_personalization_in_reading(suffix, false) {
                return;
            }
            let compound = lead.ends_with(is_live_converted_character);
            // A relative clause can also modify the noun directly
            // (静止している + 状態). Require the longer history below.
            if !compound
                && !lead.ends_with(|c| {
                    is_likely_particle_character(c)
                        || matches!(c, '、' | 'る' | 'た' | 'い' | 'な' | 'や')
                })
            {
                return;
            }
            let prior = model.join_count(lead, tail);
            let mut best = None;
            let mut threshold = (prior * 4.).max(if compound {
                32.
            } else if lead.ends_with(is_likely_particle_character) {
                256.
            } else {
                128.
            });
            self.dictionary.visit_compound_nouns(suffix, |full, word| {
                if word.starts_with(tail)
                    || (!compound
                        && lead.ends_with(super::is_hiragana)
                        && !lead.ends_with(is_likely_particle_character)
                        && tail.chars().any(super::is_kanji_character))
                {
                    return;
                }
                let hits = model.compound_count(lead, word);
                if hits >= threshold && (compound || model.confirms_noun(lead, word)) {
                    threshold = hits + 1.;
                    best = Some((full, word));
                }
            });
            if let Some((full, word)) = best
                && !self.user_data.has_personal_spelling(full)
                // An exact larger word takes precedence over a split
                // inside it. A shorter homophone of the suffix does not.
                && !reading[..start].char_indices().rev().take(6).any(|(i,_)| {
                    self.dictionary.written_suffix(&reading[i..],text)
                        .is_some_and(|(head,_)|head.len()<lead.len())
                })
            {
                items.push(super::joined_live_surface(lead, word));
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_long_converted_clauses_even_during_pending_input() {
        assert!(reverts_clause(
            "来週の会議で資料を配布す",
            "らいしゅうのかいぎでしりょうを配布する"
        ));
        assert!(!reverts_clause(
            "来週の会議で資料を配布す",
            "来週の会議で資料を配布する"
        ));
        assert!(!reverts_clause(
            "チャンポンではなく、注かりょう",
            "ちゃんぽんではなく、中華料理"
        ));
    }

    #[test]
    fn split_does_not_cut_an_existing_kanji_or_unrelated_kana() {
        assert_eq!(
            phonetic_split("千葉県シュッ", "しゅっ"),
            Some(("千葉県", "シュッ"))
        );
        assert_eq!(
            phonetic_split("千葉県しゅっ", "しゅっ"),
            Some(("千葉県", "しゅっ"))
        );
        assert_eq!(phonetic_split("千葉県出身", "しゅっ"), None);
        assert_eq!(phonetic_split("千葉県しゅう", "しゅっ"), None);
        assert_eq!(phonetic_split("千葉県しゅっ", "abcしゅっ"), None);
    }
}
