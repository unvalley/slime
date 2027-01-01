//! Keep automatic suggestions quiet at a word boundary. Use the same
//! lexical cost scale for the word and its extensions. Supplemental
//! dictionaries have custom priorities, not comparable frequencies.
use super::{
    Dictionary, DictionaryEntry, compact::CompactEntry, is_full_katakana_surface,
    is_hiragana_character, is_ideographic_character,
};

struct Base {
    word: &'static str,
    cost: i32,
    loan: bool,
    name: bool,
}

impl Base {
    fn accepts(e: CompactEntry, reading: &str, shown: &str, menu: &[String]) -> bool {
        if e.word_cost > 6500 || (e.surface.chars().nth(1).is_none() && e.word_cost > 4800) {
            return false;
        }
        // In kana preedit there is no chosen spelling. A homophone or
        // a place name is insufficient evidence for closing the menu.
        if e.surface != shown {
            if shown != reading || matches!(e.left_id, 1920..=1929) {
                return false;
            }
            if !(menu.iter().all(|s| s.starts_with(e.surface))
                || (e.word_cost <= 5200 && menu.first().is_some_and(|s| s.starts_with(e.surface))))
            {
                return false;
            }
        }
        let noun = matches!(
            e.left_id,
            1841 | 1851 | 1909 | 1920 | 1924..=1929 | 1931 | 2040
        );
        // A cheap conjugation fragment such as めっせ must not block
        // メッセージ. Require an established kana word or visible okurigana.
        noun || (e.surface == shown
            && e.left_id < 2500
            && ((e.word_cost <= 3500 && !(577..=856).contains(&e.left_id))
                || (e.surface != reading
                    && e.surface.ends_with(is_hiragana_character)
                    && e.word_cost <= 6000)))
    }

    fn favors_extension(
        &self,
        dictionary: &Dictionary,
        e: &DictionaryEntry,
        rest: &str,
        single: bool,
    ) -> bool {
        // A small kana changes the preceding mora (き → きょ).
        if rest.starts_with(['ゃ', 'ゅ', 'ょ', 'ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ']) {
            return true;
        }
        let gap = e.word_cost - self.cost;
        let tail = e.surface.strip_prefix(self.word);
        if !self.loan {
            // Keep a single lexical suffix (e.g. 会議室), close competitors
            // and ambiguous readings. Avoid attaching a weak second noun.
            if tail.is_some() && gap > 0 && (self.name || matches!(e.left_id, 1924..=1928)) {
                return false;
            }
            return (self.cost > 3500
                && ((e.right_id == 1949 && single)
                    || gap <= 0
                    || (gap < 1000 && tail.is_some_and(|s| s.chars().count() == 1))))
                || (self.cost > 4500 && tail.is_none() && gap < 2000);
        }
        if let Some(tail) = tail {
            if tail.contains(is_ideographic_character)
                || (tail.chars().nth(2).is_some() && dictionary.has_exact_entry(rest, tail))
            {
                return false;
            }
            // Small vowels often sit inside a longer transliteration
            // (メロディアス). A final ン may still be part of a stem.
            if !self.word.ends_with(['ィ', 'ェ', 'ァ', 'ォ', 'ゥ']) {
                if tail.chars().nth(1).is_none()
                    && (gap >= 0
                        || single
                        || (matches!(tail, "ー" | "ズ" | "ス")
                            && self.word.chars().nth(4).is_some()))
                {
                    return false;
                }
                if gap >= 0 && self.cost <= 5000 && !self.word.ends_with('ン') && !self.name {
                    return false;
                }
            }
        }
        self.name || gap < 1000 || matches!(e.right_id, 1921..=1928)
    }
}

impl Dictionary {
    /// The caller has aligned one kana to one kanji after a particle.
    /// Keep low-cost independent readings such as 子 and 手.
    #[must_use]
    pub fn weak_single_kanji(&self, reading: &str, surface: &str) -> bool {
        let mut cost = None;
        self.for_each_exact(reading, |entry| {
            // Inflection and suffix costs do not measure independent nouns.
            if entry.surface == surface && matches!(entry.left_id, 1841..=1931) {
                cost = Some(cost.map_or(entry.word_cost, |c: i32| c.min(entry.word_cost)));
            }
        });
        cost.is_some_and(|c| c > 1000)
    }

    /// Resolve an isolated kana tail only when there is one clear spelling.
    /// Names and other close contenders prevent an automatic choice.
    #[must_use]
    pub fn unambiguous_compound(&self, reading: &str) -> Option<&'static str> {
        let mut candidate = None;
        let mut ambiguous = false;
        self.bundled?.for_each_exact(reading, |e| {
            if e.word_cost > 5000 || e.surface == reading {
                return;
            }
            if e.word_cost <= 4000
                && matches!(e.left_id, 1841 | 1851 | 1931)
                && e.surface.chars().nth(1).is_some()
                && e.surface.chars().all(is_ideographic_character)
                && candidate.is_none_or(|word| word == e.surface)
            {
                candidate = Some(e.surface);
            } else {
                ambiguous = true;
            }
        });
        candidate.filter(|_| !ambiguous)
    }

    /// A common kanji compound can displace a speculative transliteration
    /// on the next kana. Limit the search to that single step.
    #[must_use]
    pub fn has_competing_compound(&self, prefix: &str) -> bool {
        let mut found = false;
        if let Some(dict) = self.bundled {
            dict.visit_completions(prefix, 1, |_, e| {
                found |= matches!(e.left_id, 1841 | 1851 | 1931)
                    && e.word_cost <= 5800
                    && e.surface.chars().nth(1).is_some()
                    && e.surface.chars().all(is_ideographic_character);
            });
        }
        found
    }

    /// A whole phrase may start with an inflected verb or contain a
    /// particle. Its final POS decides whether the predicate is complete,
    /// even when the suggestion came from a shorter suffix lookup.
    #[must_use]
    pub fn closes_predicate(&self, reading: &str, shown: &str, menu: &[String]) -> bool {
        let Some(dict) = self.bundled else {
            return false;
        };
        if !reading.ends_with(['い', 'た', 'す', 'ん', 'な']) {
            return false;
        }
        let mut closed = false;
        if reading.ends_with('な') {
            // Before the last い, do not spell a familiar negative as
            // an unrelated transliteration. A further kana reopens it.
            if menu.iter().all(|s| is_full_katakana_surface(s)) {
                dict.visit_completions(reading, 1, |word, e| {
                    closed |= word.ends_with("ない")
                        && e.right_id == super::MOZC_NEGATIVE_AUXILIARY_POS_ID
                        && e.word_cost <= 4000;
                });
            }
            return closed;
        }
        dict.for_each_exact(reading, |e| {
            if e.word_cost > 6500 || !e.surface.ends_with(is_hiragana_character) {
                return;
            }
            let predicate = match e.right_id {
                super::MOZC_NEGATIVE_AUXILIARY_POS_ID => reading.ends_with("ない"),
                super::MOZC_DESIDERATIVE_AUXILIARY_POS_ID => reading.ends_with("たい"),
                super::MOZC_POLITE_AUXILIARY_POS_ID => {
                    reading.ends_with("です") || reading.ends_with("ます")
                }
                super::MOZC_PAST_AUXILIARY_POS_ID => reading.ends_with("た"),
                super::MOZC_I_ADJECTIVE_ATTRIBUTIVE_POS_ID | 2467 => reading.ends_with('い'),
                37 => reading.ends_with("じゃん"),
                _ => false,
            };
            // Short kana-only homophones (さくらい → 桜井駅) need
            // stronger evidence than a multiword predicate.
            closed |= predicate
                && (e.word_cost <= 3500
                    || (e.surface == shown && shown != reading)
                    || (reading.len() >= 5 * 'あ'.len_utf8()
                        && (shown == reading
                            || e.surface
                                .chars()
                                .zip(shown.chars())
                                .take_while(|(a, b)| a == b)
                                .nth(1)
                                .is_some()
                            || e.surface == reading)));
        });
        closed
    }

    /// Compare the displayed word with candidates that actually reached
    /// the menu. An exact entry for an unshown homophone is not enough.
    #[must_use]
    pub fn standalone_word_preferred(
        &self,
        reading: &str,
        shown: &str,
        entries: &[DictionaryEntry],
        menu: &[String],
    ) -> bool {
        let Some(dict) = self.bundled else {
            return false;
        };
        if reading.ends_with('っ') || menu.is_empty() {
            return false;
        }
        // A literal compound can already have a complete first word
        // even when the current preedit has not settled on that spelling.
        let compound = menu[0]
            .split_at_checked(reading.len())
            .filter(|(head, tail)| is_full_katakana_surface(head) && tail.chars().nth(2).is_some());
        let mut suffix = None;
        let mut best = None;
        let mut name_cost = i32::MAX;
        dict.for_each_exact(reading, |e| {
            if let Some((head, tail)) = compound
                && e.surface == head
                && e.word_cost <= 6800
                && matches!(e.left_id, 1841 | 1851 | 1920 | 1924..=1929 | 1931)
            {
                suffix = Some(tail);
            }
            if e.surface == shown && matches!(e.left_id, 1921..=1928) {
                name_cost = name_cost.min(e.word_cost);
            }
            if best.is_none_or(|old: CompactEntry| old.word_cost > e.word_cost)
                && Base::accepts(e, reading, shown, menu)
            {
                best = Some(e);
            }
        });
        if let Some(tail) = suffix
            && entries.iter().any(|e| {
                e.surface == menu[0]
                    && e.reading
                        .strip_prefix(reading)
                        .is_some_and(|r| self.has_exact_entry(r, tail))
            })
        {
            return true;
        }
        let Some(e) = best else { return false };
        let base = Base {
            word: e.surface,
            cost: e.word_cost,
            loan: is_full_katakana_surface(e.surface),
            name: name_cost <= e.word_cost,
        };
        let mut found = false;
        for e in entries {
            let Some(rest) = e.reading.strip_prefix(reading) else {
                continue;
            };
            if !menu.iter().any(|s| e.surface == s) {
                continue;
            }
            found = true;
            if !rest.is_empty() && base.favors_extension(self, e, rest, menu.len() == 1) {
                return false;
            }
        }
        found
    }

    /// A single n after a short noun can start a particle (かき + の).
    /// Require two different single-kanji nouns, ignoring inflected fragments,
    /// proper names and duplicate entries for the same spelling.
    #[must_use]
    pub fn ambiguous_short_noun(&self, reading: &str) -> bool {
        let mut first = None;
        let mut ambiguous = false;
        if let Some(dict) = self.bundled {
            dict.for_each_exact(reading, |entry| {
                if matches!(entry.left_id, 1841 | 1851)
                    && entry.word_cost <= 6500
                    && entry.surface.len() == '字'.len_utf8()
                    && entry.surface.chars().all(is_ideographic_character)
                {
                    ambiguous |= *first.get_or_insert(entry.surface) != entry.surface;
                }
            });
        }
        ambiguous
    }

    /// Require a common, independent noun for an already-converted phrase tail.
    #[must_use]
    pub fn common_noun_tail(&self, reading: &str, shown: &str) -> bool {
        let mut found = false;
        if let Some(dict) = self.bundled {
            dict.for_each_exact(reading, |e| {
                found |=
                    e.surface == shown && matches!(e.left_id, 1841 | 1851) && e.word_cost <= 5000;
            });
        }
        found
    }
}
