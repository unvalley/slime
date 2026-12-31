//! Reconcile a stale sentence prefix with the active end of the reading.
//! Corrections affect display only, never subsequent candidate ranking.
use super::{LiveStablePrefix, SentencePreview, SlimeEngine, ends_in_kanji_pair};

impl SlimeEngine {
    // When a boundary is held for several keys, two decoders can
    // already agree on a lexicalized compound while the display is
    // still appending raw kana. Replace only that literal run.
    pub(super) fn confirmed_tail(&self, sentence: &SentencePreview) -> Option<LiveStablePrefix> {
        let old = &sentence.visible;
        let next = &sentence.proposal;
        let suffix = next.reading.strip_prefix(&old.reading)?;
        if suffix.is_empty() || suffix.len() > 6 * 'あ'.len_utf8() {
            return None;
        }
        if old.surface.ends_with(crate::is_katakana_character) {
            return self.completed_transliteration(sentence);
        }
        let repeated = next.surface.ends_with('々');
        if !repeated
            && !self
                .live_preview
                .as_ref()
                .is_some_and(|base| base.surface == next.surface && base.reading == next.reading)
        {
            return None;
        }
        let anchor = old.surface.trim_end_matches(crate::is_hiragana);
        let literal = &old.surface[anchor.len()..];
        let proposed = next.surface.strip_prefix(anchor)?;
        let start = old.reading.strip_suffix(literal)?.len();
        let shared = literal
            .chars()
            .chain(suffix.chars())
            .zip(proposed.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let word = &proposed[shared..];
        if !word.starts_with(crate::is_kanji_character) {
            return None;
        }
        let kana = &next.reading[start + shared..];
        let lead = &next.surface[..anchor.len() + shared];
        let confirmed = if repeated
            || (lead.ends_with("より") && matches!(word, "上" | "下" | "前" | "後" | "先" | "奥"))
        {
            self.dictionary.has_exact_entry(kana, word)
        } else if let Some(stem) = word.strip_suffix('方')
            && let Some(verb) = kana.strip_suffix("かた")
        {
            stem.ends_with(crate::is_hiragana) && self.dictionary.has_exact_entry(verb, stem)
        } else {
            word.contains(crate::is_hiragana)
                && word
                    .chars()
                    .filter(|&c| crate::is_kanji_character(c))
                    .nth(1)
                    .is_some()
                && self.dictionary.common_noun_tail(kana, word)
        };
        confirmed.then(|| next.clone())
    }

    // Align the model's completed word with the frozen loanword prefix.
    // A real noun may also begin a longer reading (テント + う). Never
    // reinterpret an actual particle or an unrelated earlier segment.
    fn completed_transliteration(&self, sentence: &SentencePreview) -> Option<LiveStablePrefix> {
        let old = &sentence.visible;
        let next = &sentence.proposal;
        let lead = old.surface.trim_end_matches(crate::is_katakana_character);
        let kana = &old.surface[lead.len()..];
        if kana.len() < 3 * 'あ'.len_utf8()
            || !crate::is_one_kana_extension(&old.reading, &next.reading)
        {
            return None;
        }
        let start = old.reading.len().checked_sub(kana.len())?;
        let word = next.reading.get(start..)?;
        let noun = next.surface.strip_prefix(lead)?;
        // Finish a single loanword rather than appending a hiragana
        // character. Leave complete base words alone.
        if noun.starts_with(kana)
            && noun.ends_with(crate::is_katakana_character)
            && (!self.dictionary.has_exact_entry(&old.reading[start..], kana)
                || self
                    .dictionary
                    .has_surface_continuation(&old.reading[start..], noun))
            && crate::katakana_candidate(word) == noun
        {
            return Some(next.clone());
        }
        // The first kana may be a particle accidentally swallowed
        // by the old transliteration (角煮とみかん).
        if let Some(link) = word
            .chars()
            .next()
            .filter(|&c| crate::is_likely_particle_character(c))
            && noun == word
            && word.ends_with('ん')
            && self
                .dictionary
                .has_exact_entry(&word[link.len_utf8()..], &word[link.len_utf8()..])
        {
            return Some(next.clone());
        }
        if !(lead.ends_with(crate::is_likely_particle_character) || lead.ends_with('て'))
            || !next.reading.ends_with(['う', 'い', 'ん'])
            || !ends_in_kanji_pair(noun)
            || !noun.chars().all(crate::is_kanji_character)
            || crate::katakana_candidate(&old.reading[start..]) != kana
            || !self.dictionary.has_exact_entry(word, noun)
            || (self
                .dictionary
                .common_noun_tail(&old.reading[start..], kana)
                && !self.dictionary.common_noun_tail(word, noun)
                && !self.dictionary.is_common_completion_base(word, noun))
        {
            return None;
        }
        Some(next.clone())
    }

    // A short speculative loanword can swallow the preceding particle
    // (会議のあ → 会議ノア). Never change a standalone name or a strong
    // loanword. Keep any keys beyond the provisional spelling untouched.
    fn hold_partial_katakana(&self, text: &mut String, reading: &str, surface: &str) {
        let lead = surface.trim_end_matches(crate::is_katakana_character);
        let kana = &surface[lead.len()..];
        if lead.is_empty() || !(2..=4).contains(&(kana.len() / 'あ'.len_utf8())) {
            return;
        }
        let Some(tail) = reading.get(reading.len().saturating_sub(kana.len())..) else {
            return;
        };
        let crossed = lead.ends_with(crate::is_kanji_character)
            && tail.len() == 2 * 'あ'.len_utf8()
            && tail.starts_with(['の', 'に'])
            && !self.dictionary.common_noun_tail(tail, kana);
        if (crossed || crate::homophones::pending_homophone(lead, tail))
            && crate::katakana_candidate(tail) == kana
            && !self.live_ranking_target_is_personalized(reading)
            && !self
                .user_data
                .has_personalization_in_reading(reading, false)
        {
            text.replace_range(lead.len()..surface.len(), tail);
        }
    }

    // One kana after a particle is weak evidence for a standalone kanji.
    // Keep it phonetic even when the ranker holds that hypothesis across
    // more keys. Applying this only at the first key resurrects 子 as 子き.
    pub(crate) fn refine_live_tail(&self, text: &mut String) {
        let (reading, surface) = if let Some(sentence) = &self.sentence_preview {
            if sentence.repaired.is_some() {
                return;
            }
            (&sentence.visible.reading, &sentence.visible.surface)
        } else if let Some(base) = &self.live_preview {
            if base.checkpoint_kind == crate::LiveCheckpointKind::Contextual {
                return;
            }
            (&base.reading, &base.surface)
        } else {
            return;
        };
        if !text.starts_with(surface.as_str()) {
            return;
        }
        if surface.ends_with(crate::is_katakana_character) {
            self.hold_partial_katakana(text, reading, surface);
            return;
        }
        if surface.ends_with(crate::is_hiragana) {
            self.complete_literal_noun(text);
            return;
        }
        if let Some(lead) = surface.strip_suffix(crate::is_kanji_character)
            && let Some(link) = lead
                .chars()
                .next_back()
                .filter(|&c| crate::is_likely_particle_character(c))
            && let Some((start, _)) = reading.char_indices().next_back()
            && reading[..start].ends_with(link)
            && self.reading.starts_with(reading)
            && self
                .dictionary
                .has_exact_entry(&reading[start..], &surface[lead.len()..])
            && (link != 'の'
                || self.sentence_preview.is_some()
                    && self
                        .dictionary
                        .weak_single_kanji(&reading[start..], &surface[lead.len()..]))
            && !self.dictionary.has_sentence_word_tail(reading, surface)
            && !self.live_ranking_target_is_personalized(reading)
            && !self
                .user_data
                .has_personalization_in_reading(reading, false)
        {
            text.replace_range(lead.len()..surface.len(), &reading[start..]);
        }
    }

    // A literal noun can survive in the unconverted tail, including
    // when the next particle has already been entered. Match both the
    // kana and a left boundary, and leave homophones to the ranker.
    fn complete_literal_noun(&self, text: &mut String) {
        let shown = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let Some((end, _)) = shown.char_indices().rev().take(6).find(|&(_, c)| c == 'ん') else {
            return;
        };
        let end = end + 'ん'.len_utf8();
        let rest = &shown[end..];
        if !rest.is_empty()
            && !rest.starts_with(crate::is_likely_particle_character)
            && !rest.starts_with(['さ', 'し', 'す', 'せ'])
        {
            return;
        }
        let resolved;
        let reading = if self.romaji.pending() == "nn" {
            resolved = self.resolved_reading();
            &resolved
        } else {
            &self.reading
        };
        for (start, _) in shown[..end].char_indices().rev().skip(2).take(4) {
            let lead = &shown[..start];
            let word = &shown[start..end];
            if !word.chars().all(crate::is_hiragana) || !reading.ends_with(&shown[start..]) {
                break;
            }
            if (lead.ends_with(crate::is_likely_particle_character) || lead.ends_with("しい"))
                && lead.contains(crate::is_kanji_character)
                && let Some(noun) = self.dictionary.unambiguous_compound(word)
                && !self.live_ranking_target_is_personalized(reading)
                && !self
                    .user_data
                    .has_personalization_in_reading(reading, false)
            {
                text.replace_range(start..end, noun);
                break;
            }
        }
    }
}
