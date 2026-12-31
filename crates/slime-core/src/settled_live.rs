//! A pause may yield one complete sentence hypothesis. Keep that surface
//! frozen when typing resumes, without committing it or losing the reading.
use super::{LiveStablePrefix, Phase, SlimeAction, SlimeEngine, next_live_generation};

// Literal kana at the end can still grow into another word. Preserve
// the converted part when a later pause resolves that continuation.
fn fixed_part(prefix: &LiveStablePrefix) -> &str {
    let mut end = prefix.surface.len();
    for (s, r) in prefix
        .surface
        .chars()
        .rev()
        .zip(prefix.reading.chars().rev())
    {
        if s != r || !matches!(s, 'ぁ'..='ゖ' | 'ー') {
            break;
        }
        end -= s.len_utf8();
    }
    &prefix.surface[..end]
}

impl SlimeEngine {
    pub(super) fn repeats_held_word(&self, held: &LiveStablePrefix, shown: &str) -> bool {
        let Some(tail) = self.reading.strip_prefix(&held.reading) else {
            return false;
        };
        let prefix = held.surface.trim_end_matches(super::is_kanji_character);
        !tail.is_empty()
            && prefix.len() < held.surface.len()
            && shown
                .strip_prefix(prefix)
                .is_some_and(|word| word.starts_with(tail))
    }

    // A literal hold defers a weak fragment without feeding kana back
    // to the ranker. Release it on the next independent word or when
    // the reading leaves the expression table.
    pub(super) fn defer_expression_fragment(
        &mut self,
        held: Option<&LiveStablePrefix>,
        previous: Option<&super::LivePreview>,
    ) {
        let Some(now) = self.live_preview.as_ref() else {
            return;
        };
        if let Some(literal) = held.filter(|h| h.reading == h.surface) {
            if let Some(tail) = now.reading.strip_prefix(&literal.reading)
                && now.surface.ends_with(tail)
                && super::expressions::unresolved(&now.reading)
                && (tail.is_empty() || !self.dictionary.has_exact_entry(&now.reading, &now.surface))
            {
                self.held_preview = Some(literal.clone());
            }
            return;
        }
        if now.reading != now.surface
            && now.reading == self.reading
            && super::expressions::fragment(&self.reading)
            && !previous.is_some_and(|p| p.surface.contains(super::is_live_converted_character))
            && self.dictionary.weak_fragment(&now.reading, &now.surface)
            && !self.user_data.has_personal_spelling(&self.reading)
        {
            self.held_preview = Some(LiveStablePrefix {
                reading: self.reading.clone(),
                surface: self.reading.clone(),
            });
        }
    }

    // Display-only continuity. A temporary loss of lattice coverage must
    // not erase several converted characters, then paint them back on
    // the next key. Never feed the retained surface back into ranking.
    pub(super) fn guard_live_rollback(
        &mut self,
        held: Option<&LiveStablePrefix>,
        previous: Option<&super::LivePreview>,
    ) {
        let (reading, surface) = if let Some(old) = held {
            (&old.reading, &old.surface)
        } else if let Some(old) = previous {
            (&old.reading, &old.surface)
        } else {
            return;
        };
        let Some(tail) = self.reading.strip_prefix(reading) else {
            return;
        };
        if tail.chars().nth(6).is_some() || !surface.contains(super::is_live_converted_character) {
            return;
        }
        let new = self
            .live_preview
            .as_ref()
            .map_or(self.reading.as_str(), |v| v.surface.as_str());
        if let Some(suffix) = new.strip_prefix(surface) {
            // A bare で after an adverb can still start です or できる.
            if let Some(prior) = held
                && let Some(adverb) = tail.strip_suffix('で')
                && !adverb.is_empty()
                && suffix.strip_suffix('出') == Some(adverb)
                && self.dictionary.is_common_completion_base(adverb, adverb)
                && !self
                    .user_data
                    .has_personalization_in_reading(&self.reading, false)
            {
                self.held_preview = Some(prior.clone());
            }
            return;
        }
        let offset = surface
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        let changed = &surface[offset..];
        let pending_n = self.romaji.pending() == "n" && tail.is_empty();
        // A single n may start に or の. A low-frequency alternative
        // alone is not enough to displace an established noun.
        let weak_noun_swap = pending_n
            && offset == 0
            && surface.ends_with(super::is_kanji_character)
            && self.dictionary.is_common_completion_base(reading, surface)
            && self.live_preview.as_ref().is_some_and(|p| {
                p.reading.ends_with('ん')
                    && !self.dictionary.is_common_completion_base(&p.reading, new)
            });
        let speculative = pending_n
            // Completing a compound (変化 → 変換) is evidence.
            // Swapping the first character after a particle isn't.
            && (new.ends_with('ン') && changed.contains(super::is_kanji_character)
                || surface[..offset].ends_with(super::is_live_boundary_particle_character)
                   && new[offset..].chars().count() == 1)
            && changed.contains(super::is_live_converted_character);
        let rollback = changed.chars().nth(4).is_some()
            && changed.contains(super::is_live_converted_character)
            && !new[offset..].contains(super::is_live_converted_character);
        // If one new kana temporarily leaves the lattice without any
        // conversion, keep a complete dictionary word for that single
        // step. A competing conversion or the next kana releases it.
        let short_gap = new == self.reading
            && super::is_one_kana_extension(reading, &self.reading)
            && surface.chars().nth(1).is_some()
            && surface.ends_with(super::is_live_converted_character)
            && self.dictionary.has_exact_entry(reading, surface)
            && self.dictionary.has_surface_continuation(new, surface);
        // A repeated noun can disappear between its two occurrences
        // (一歩 → いっぽい → 一歩一歩). Only hold while the entire
        // exposed kana suffix is a partial repetition of the same word.
        let repeating = !tail.is_empty()
            && changed.ends_with(super::is_kanji_character)
            && changed.chars().nth(1).is_some()
            && new[offset..].strip_suffix(tail).is_some_and(|word| {
                word.starts_with(tail)
                    && word != tail
                    && reading.ends_with(word)
                    && self.dictionary.has_exact_entry(word, changed)
                    // 一派 + い must remain eligible for いっぱい.
                    && self.dictionary.has_exact_reading(&word.repeat(2))
            });
        let expression_gap = new == self.reading
            && surface.chars().nth(1).is_some()
            && surface.contains(super::is_kanji_character)
            && super::expressions::unresolved(new);
        if surface.ends_with(super::is_katakana_character)
            && (super::is_one_kana_extension(reading, &self.reading)
                || super::live_conversion::single_mora(tail))
            && !self
                .user_data
                .has_personalization_in_reading(&self.reading, false)
            && let Some(extended) = self.continued_loanword(surface, new, tail)
        {
            self.held_preview = Some(LiveStablePrefix {
                reading: self.reading.clone(),
                surface: extended,
            });
            return;
        }
        let particle_gap = self.crosses_particle(reading, surface, new, held.is_some());
        let unstable = speculative || weak_noun_swap || rollback;
        let gap = short_gap || repeating || expression_gap || particle_gap;
        if unstable || gap {
            self.held_preview = Some(LiveStablePrefix {
                reading: reading.clone(),
                surface: surface.clone(),
            });
        }
    }

    // A two-kana homophone is weak evidence to erase a visible
    // particle. Allow complete compounds and productive noun suffixes.
    fn crosses_particle(&self, reading: &str, surface: &str, new: &str, was_held: bool) -> bool {
        let Some(head) = surface.strip_suffix(super::is_likely_particle_character) else {
            return false;
        };
        let particle = &surface[head.len()..];
        if !head.ends_with(|c| super::is_kanji_character(c) || super::is_katakana_character(c))
            || !reading.ends_with(particle)
            || self
                .user_data
                .has_personalization_in_reading(&self.reading, false)
        {
            return false;
        }
        if new == self.reading {
            // A one-mora noun can be the start of an ordinary word.
            // An exact reading such as ひととき also outranks 人と + き.
            return reading.chars().nth(2).is_some()
                && !self.dictionary.has_exact_reading(&self.reading)
                && (was_held || super::is_one_kana_extension(reading, &self.reading));
        }
        let Some(replacement) = new.strip_prefix(head) else {
            return false;
        };
        if !super::is_one_kana_extension(reading, &self.reading)
            || replacement.is_empty()
            || replacement.chars().nth(2).is_some()
            || !replacement.chars().all(super::is_live_converted_character)
            || (head.ends_with(super::is_katakana_character)
                && replacement.starts_with(super::is_katakana_character))
        {
            return false;
        }
        let suffix = &self.reading[reading.len() - particle.len()..];
        if self.dictionary.has_lexical_suffix(suffix, replacement)
            || (replacement.chars().all(super::is_kanji_character)
                && self
                    .dictionary
                    .is_common_completion_base(suffix, replacement))
        {
            return false;
        }
        !self.dictionary.has_sentence_word_tail(&self.reading, new)
            || (particle == "は"
                && self.dictionary.has_exact_region_surface(&self.reading, new)
                && !self.dictionary.common_written_tail(&self.reading, new))
    }

    // Keep the longest still viable loanword, including the last word
    // of a compound such as テストライブラリ. Never complete untyped kana.
    fn continued_loanword(&self, surface: &str, new: &str, tail: &str) -> Option<String> {
        let stem = surface.trim_end_matches(super::is_katakana_character);
        let kana = &surface[stem.len()..];
        let width = 'ア'.len_utf8();
        if kana.len() < 3 * width
            || !new.starts_with(stem)
            || (new.ends_with(super::is_katakana_character) && !new.ends_with('ー'))
            || (!new.ends_with('ー') && self.dictionary.common_written_tail(&self.reading, new))
        {
            return None;
        }
        for len in (3..=10.min(kana.len() / width)).rev() {
            let start = kana.len() - len * width;
            let part = &kana[start..];
            let Some(at) = self.reading.len().checked_sub(part.len() + tail.len()) else {
                continue;
            };
            let Some(word) = self.reading.get(at..) else {
                continue;
            };
            let proposed = super::katakana_candidate(word);
            if proposed.starts_with(part) && self.dictionary.continues_loanword(word, &proposed) {
                return Some(super::joined_live_surface(
                    &surface[..stem.len() + start],
                    &proposed,
                ));
            }
        }
        None
    }

    // When a long literal tail reaches a sentence ending, try the
    // complete lattice once. Only fill in kana, never replace an
    // already converted prefix with another spelling.
    pub(super) fn resolve_literal_ending(&mut self) {
        if !self.preferences.live_conversion
            || self.live_preview_suppressed
            || self.held_preview.is_some()
            || self.settled.is_some()
            || !self.romaji.pending().is_empty()
            || !(10 * 3..=64 * 3).contains(&self.reading.len())
        {
            return;
        }
        let Some(ending) = [
            "ます",
            "です",
            "した",
            "ない",
            "ません",
            "だった",
            "いる",
            "ある",
            "する",
        ]
        .into_iter()
        .find(|suffix| self.reading.ends_with(suffix)) else {
            return;
        };
        let shown = self
            .live_preview
            .as_ref()
            .map_or(self.reading.as_str(), |p| p.surface.as_str());
        let stem = shown.trim_end_matches(super::is_hiragana_or_mark);
        let tail = &shown[stem.len()..];
        if tail.len() < 8 * 3 || !self.reading.ends_with(tail) {
            return;
        }
        if let Some(best) = self.dictionary.convert_best(&self.reading)
            && let Some(extension) = best.surface.strip_prefix(stem)
            && extension
                .chars()
                .filter(|&c| super::is_live_converted_character(c))
                .nth(1)
                .is_some()
            && best.surface.ends_with(ending)
        {
            self.held_preview = Some(LiveStablePrefix {
                reading: self.reading.clone(),
                surface: best.surface,
            });
        }
    }

    fn can_settle(&self) -> bool {
        self.preferences.live_conversion
            && !self.preferences.private_mode
            && self.phase() == Phase::Composing
            && !self.completion_selected
            && !self.live_preview_suppressed
            && !self.edit.blocks_ranking()
            && self.transformed_surface.is_none()
            && matches!(self.romaji.pending(), "" | "nn")
            && (9..=85).contains(&self.reading.chars().count())
            && !self.reading.contains(|c: char| c.is_ascii_alphabetic())
            && self.settled.as_ref().is_none_or(|prefix| {
                self.reading
                    .strip_prefix(&prefix.reading)
                    .is_some_and(|suffix| suffix.chars().nth(2).is_some())
            })
    }

    /// Called only after the idle timer fires. The worker must never
    /// operate on the active engine, even for a read-only lookup.
    #[must_use]
    pub fn prepare_settled_live(&self) -> Option<(u64, Self)> {
        if !self.can_settle() {
            return None;
        }
        let mut worker = self.clone();
        worker.set_typo_correction_enabled(false);
        Some((self.live_generation, worker))
    }

    /// A stale job cannot change the new composition, even when its text
    /// and reading happen to be identical to an earlier one.
    pub fn apply_settled_live(&mut self, generation: u64, surface: &str) -> Vec<SlimeAction> {
        if generation != self.live_generation
            || !self.can_settle()
            || surface.is_empty()
            || self
                .settled
                .as_ref()
                .is_some_and(|p| !surface.starts_with(fixed_part(p)))
        {
            return Vec::new();
        }
        let reading = self.resolved_reading();
        let before = self.tail_preedit();
        if surface == reading
            || super::grammar::breaks_ending(&reading, &before, surface)
            || super::live_conversion::breaks_boundary(&self.dictionary, &reading, &before, surface)
            || self.prefer_visible_sentence(&before, surface)
        {
            return Vec::new();
        }
        self.live_generation = next_live_generation();
        self.settled = Some(LiveStablePrefix {
            reading,
            surface: surface.to_owned(),
        });
        if before == surface {
            return Vec::new();
        }
        vec![SlimeAction::UpdatePreedit(surface.to_owned())]
    }

    pub(super) fn preserve_settled_prefix(
        &self,
        prefix: &LiveStablePrefix,
        current: String,
    ) -> String {
        if self.reading == prefix.reading {
            return super::joined_live_surface(&prefix.surface, self.romaji.preview());
        }
        let mut literal = self.reading.clone();
        literal.push_str(self.romaji.preview());
        let Some(tail) = literal.strip_prefix(&prefix.reading) else {
            return current;
        };
        if tail.is_empty() {
            return prefix.surface.clone();
        }
        if current.starts_with(fixed_part(prefix)) {
            return current;
        }
        super::joined_live_surface(&prefix.surface, tail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EnginePreferences, InputEvent};

    const KEYS: &str = "kyouhaiitennkidesu";
    const SURFACE: &str = "今日はいい天気です";

    fn compose(keys: &str) -> SlimeEngine {
        let mut engine = SlimeEngine::bundled();
        engine.set_preferences(EnginePreferences {
            live_conversion: true,
            ..EnginePreferences::default()
        });
        for c in keys.chars() {
            engine.handle(InputEvent::Character(c));
        }
        engine
    }

    #[test]
    fn topic_and_loanword_boundaries_survive_each_keystroke() {
        for (reading, expected) in [
            (
                "いまはまだで",
                &["今は", "今はま", "今はまだ", "今はまだで"][..],
            ),
            (
                "じつけーすとして",
                &["実ケース", "実ケースと", "実ケースとし", "実ケースとして"],
            ),
            ("ふぉーまっと", &["フォーマ", "フォーマッ", "フォーマット"]),
            ("らいぶらり", &["ライブ", "ライブラ", "ライブラリ"]),
            (
                "こんとりびゅーた",
                &["コントリビュ", "コントリビュー", "コントリビュータ"],
            ),
            ("はっぴょうはここ", &["発表は", "発表はこ", "発表はここ"]),
        ] {
            let mut engine = compose("");
            let skip = reading.chars().count() - expected.len();
            for (index, c) in reading.chars().enumerate() {
                engine.handle(InputEvent::Character(c));
                if index >= skip {
                    assert_eq!(
                        engine.snapshot().preedit,
                        expected[index - skip],
                        "{reading}"
                    );
                }
            }
        }
    }

    #[test]
    fn pending_romaji_preserves_the_visible_loanword() {
        let mut engine = compose("こんとり");
        for (key, expected) in [
            ('b', "コントリb"),
            ('y', "コントリby"),
            ('u', "コントリビュ"),
        ] {
            engine.handle(InputEvent::Character(key));
            assert_eq!(engine.snapshot().preedit, expected);
        }
    }

    #[test]
    fn complete_words_outrank_speculative_particle_boundaries() {
        for (reading, expected) in [
            ("よこはま", "横浜"),
            ("しはらい", "しはらい"),
            ("ばっとう", "抜刀"),
            ("ひととき", "ひととき"),
            ("きがる", "気軽"),
            ("じぶん", "自分"),
            ("あぷりがわ", "アプリ側"),
            ("ばーみんがむ", "バーミンガム"),
        ] {
            assert_eq!(compose(reading).snapshot().preedit, expected, "{reading}");
        }
    }

    #[test]
    fn provisional_n_does_not_turn_a_native_stem_into_a_loanword() {
        let mut engine = compose("suki");
        assert_eq!(engine.snapshot().preedit, "好き");
        engine.handle(InputEvent::Character('n'));
        assert_eq!(engine.snapshot().preedit, "好きn");
        engine.handle(InputEvent::Character('a'));
        assert_eq!(engine.snapshot().preedit, "好きな");
        assert_eq!(compose("henkan").snapshot().preedit, "変換");
    }

    #[test]
    fn a_pending_n_needs_evidence_to_replace_an_entire_noun() {
        let mut engine = compose("ryouri");
        engine.handle(InputEvent::Character('n'));
        assert_eq!(engine.snapshot().preedit, "料理n");
        engine.handle(InputEvent::Character('n'));
        assert_eq!(engine.snapshot().preedit, "両輪");
        assert_eq!(compose("ryourini").snapshot().preedit, "料理に");
        assert_eq!(compose("ryourino").snapshot().preedit, "料理の");
        assert_eq!(compose("koushin").snapshot().preedit, "更新");
    }

    #[test]
    fn a_short_gap_keeps_only_a_prefix_supported_by_the_new_reading() {
        for (keys, partial, completed) in [
            ("kagawake", "香川け", "香川県"),
            ("kousate", "交差て", "交差点"),
        ] {
            let mut engine = compose(keys);
            assert_eq!(engine.snapshot().preedit, partial);
            engine.handle(InputEvent::Character('n'));
            assert_eq!(engine.snapshot().preedit, completed);
        }
        // 雪路 is a word, but not a prefix of 雪印.
        assert_ne!(compose("yukijiru").snapshot().preedit, "雪路る");
        assert_eq!(compose("yukijirusi").snapshot().preedit, "雪印");
    }

    #[test]
    fn literal_tail_can_still_grow_into_a_word() {
        let mut engine = compose("tashikameruhitsuyo");
        // The eight-kana stem is too short to trigger inference. Inject
        // a matching prefix to exercise the display rule independently.
        assert!(engine.prepare_settled_live().is_none());
        engine.settled = Some(LiveStablePrefix {
            reading: engine.resolved_reading(),
            surface: "確かめるひつよ".to_owned(),
        });
        engine.handle(InputEvent::Character('u'));
        assert_eq!(engine.snapshot().preedit, "確かめる必要");
    }

    #[test]
    fn detached_conversion_cannot_change_the_session_or_deliver_twice() {
        let mut engine = compose(KEYS);
        let before = engine.snapshot();
        let (token, mut worker) = engine.prepare_settled_live().unwrap();
        worker.handle(InputEvent::Space);
        assert_eq!(engine.snapshot(), before);
        engine.apply_settled_live(token, SURFACE);
        assert_eq!(
            engine.apply_settled_live(token, "別の表示"),
            Vec::<SlimeAction>::new()
        );
        assert!(engine.prepare_settled_live().is_none());
        assert_eq!(engine.snapshot().preedit, SURFACE);
        let mut edit = engine.clone();
        edit.handle(InputEvent::Backspace);
        assert_eq!(edit.snapshot().preedit, "今日はいい天気で");
        assert!(
            engine
                .handle(InputEvent::Enter)
                .contains(&SlimeAction::Commit(SURFACE.to_owned()))
        );
    }

    #[test]
    fn resuming_input_preserves_the_converted_prefix() {
        let mut engine = compose(KEYS);
        let (first, _) = engine.prepare_settled_live().unwrap();
        engine.apply_settled_live(first, SURFACE);
        for c in "karane".chars() {
            engine.handle(InputEvent::Character(c));
            assert!(engine.snapshot().preedit.starts_with(SURFACE));
        }
        let (second, _) = engine.prepare_settled_live().unwrap();
        assert_eq!(
            engine.apply_settled_live(second, "京は良い天気ですからね"),
            Vec::<SlimeAction>::new()
        );
        assert_eq!(engine.snapshot().preedit, "今日はいい天気ですからね");
    }

    #[test]
    fn stale_jobs_cannot_cross_edits_contexts_or_equivalent_readings() {
        for event in [
            InputEvent::Character('s'),
            InputEvent::Escape,
            InputEvent::Space,
            InputEvent::Backspace,
            InputEvent::TransformHiragana,
        ] {
            let mut engine = compose(KEYS);
            let (token, _) = engine.prepare_settled_live().unwrap();
            engine.handle(event);
            assert_eq!(
                engine.apply_settled_live(token, "誤り"),
                Vec::<SlimeAction>::new()
            );
        }
        let mut engine = compose(KEYS);
        let (token, _) = engine.prepare_settled_live().unwrap();
        engine.reset_context();
        assert_eq!(
            engine.apply_settled_live(token, "誤り"),
            Vec::<SlimeAction>::new()
        );
        assert_eq!(
            compose(KEYS).apply_settled_live(token, "誤り"),
            Vec::<SlimeAction>::new()
        );
        let (token, _) = engine.prepare_settled_live().unwrap();
        engine.set_preferences(EnginePreferences {
            private_mode: true,
            ..engine.preferences
        });
        assert_eq!(
            engine.apply_settled_live(token, "誤り"),
            Vec::<SlimeAction>::new()
        );
        assert!(engine.prepare_settled_live().is_none());
        for keys in ["kan", "monnga", "taike", "kyouhaiitennkidesuk"] {
            assert!(compose(keys).prepare_settled_live().is_none());
        }
    }
}
