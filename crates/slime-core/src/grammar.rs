//! An auxiliary and its following particles are one display unit.
//! Keep it provisional: further input can still reveal a noun after で.
use super::SlimeEngine;
use slime_converter::EndingStem;

fn polite_ending(reading: &str) -> Option<&str> {
    // Limit the scan on ordinary keystrokes, even in a long composition.
    let start = reading.len().saturating_sub(8 * 'あ'.len_utf8());
    let window = &reading[reading.ceil_char_boundary(start)..];
    let (head, tail) = window.rsplit_once('す')?;
    let stem = head.strip_suffix(['で', 'ま'])?;
    let tail = tail.trim_end_matches(super::is_live_fallback_boundary);
    // Strip final particles from right to left, leaving the optionally
    // incomplete connective or question particle.
    let tail = tail
        .strip_suffix(['え', 'ぇ', 'あ'])
        .filter(|v| v.ends_with(['ね', 'な']))
        .unwrap_or(tail);
    let tail = tail.strip_suffix(['ね', 'な', 'よ']).unwrap_or(tail);
    if !matches!(
        tail,
        "" | "か"
            | "かし"
            | "かしら"
            | "から"
            | "よ"
            | "し"
            | "と"
            | "とも"
            | "の"
            | "のか"
            | "ので"
            | "け"
            | "けど"
            | "が"
    ) {
        return None;
    }
    Some(&window[stem.len()..])
}

// Match a particle chain, including prefixes that can still grow into
// a connective. For example, たい + け can become たい + けど. Never
// carry the protection past the recognized tail into the following word.
fn is_chain(part: &str) -> bool {
    if let Some(tail) = ["なんだ", "んだ", "そうだ", "たい", "ない"]
        .iter()
        .find_map(|stem| part.strip_prefix(stem))
    {
        return matches!(
            tail,
            "け" | "けど" | "けれ" | "けれど" | "し" | "から" | "ので"
        );
    }
    if let Some(tail) = part.strip_prefix("はず") {
        return matches!(tail, "な" | "なの" | "なのに" | "が" | "がな" | "がない");
    }
    if let Some(tail) = part.strip_prefix(['て', 'で'])
        && matches!(tail, "いな" | "いない" | "いか" | "いかな" | "いかない")
    {
        return true;
    }
    if let Some(tail) = ["なんで", "いんで", "で"]
        .iter()
        .find_map(|stem| part.strip_prefix(stem))
    {
        return matches!(tail, "し" | "しょ" | "しょう" | "しょうか")
            || (tail.is_empty() && part != "で")
            || matches!(
                part,
                "ではな" | "ではない" | "ではなく" | "でなかった" | "でなか" | "でなけ"
            );
    }
    if let Some(tail) = part.strip_prefix("から") {
        return matches!(tail, "こ" | "こそ");
    }
    if let Some(tail) = part.strip_prefix("そうも") {
        return matches!(tail, "" | "な" | "ない");
    }
    if part == "っていう" {
        return true;
    }
    if let Some(tail) = ["っていう", "という", "って"]
        .iter()
        .find_map(|stem| part.strip_prefix(stem))
    {
        return matches!(tail, "こ" | "こと");
    }
    matches!(
        part,
        "なんと"
            | "なんとか"
            | "だろうか"
            | "じゃない"
            | "とおも"
            | "とはおも"
            | "かもし"
            | "かしら"
            | "かし"
            | "だし"
            | "だか"
            | "だから"
            | "のよ"
            | "すから"
            | "すからだ"
            | "んでいこう"
            | "なか"
            | "なけ"
    )
}

fn required_stem(head: &str, suffix: &str) -> Option<EndingStem> {
    if suffix.starts_with("だし") {
        Some(EndingStem::Copular)
    } else if suffix.starts_with("たい")
        || suffix.starts_with("そう")
        || (suffix.starts_with("てい") && !head.ends_with('っ'))
        || matches!(suffix, "なか" | "なけ")
    {
        Some(EndingStem::Continuative)
    } else if (suffix.starts_with("かし")
        && !suffix.starts_with("かしら")
        && !head.ends_with("った"))
        || (suffix.starts_with("だか") && !suffix.starts_with("だから"))
    {
        Some(EndingStem::Predicate)
    } else {
        None
    }
}

pub(super) fn ending(reading: &str) -> Option<&str> {
    if let Some(suffix) = polite_ending(reading) {
        return Some(suffix);
    }
    let start = reading.len().saturating_sub(10 * 'あ'.len_utf8());
    let window = &reading[reading.ceil_char_boundary(start)..];
    let unpunctuated = window.trim_end_matches(super::is_live_fallback_boundary);
    let base = unpunctuated
        .strip_suffix("よね")
        .or_else(|| unpunctuated.strip_suffix(['よ', 'ね']))
        .filter(|s| !s.ends_with('の'))
        .unwrap_or(unpunctuated);
    for (offset, _) in base.char_indices() {
        let suffix = &window[offset..];
        let part = &base[offset..];
        let head = reading.len() - suffix.len();
        // A two-kana fragment needs a separate stem of at least two
        // kana. Otherwise even standalone words like 昔 would match.
        if head >= 'あ'.len_utf8()
            && (head >= 2 * 'あ'.len_utf8() || part.len() > 2 * 'あ'.len_utf8())
            && is_chain(part)
        {
            return Some(suffix);
        }
    }
    None
}

pub(super) fn breaks_ending(reading: &str, visible: &str, proposed: &str) -> bool {
    ending(reading).is_some_and(|suffix| {
        !matches!(suffix, "です" | "ます")
            && visible.ends_with(suffix)
            && !proposed.ends_with(suffix)
    })
}

impl SlimeEngine {
    // The n of ね / な / の does not yet establish a new ん.
    pub(super) fn pending_ending_particle(&self) -> bool {
        if self.romaji.pending() != "n" {
            return false;
        }
        // A literal adjectival noun can still take な. Keep the pending
        // consonant visible instead of inventing a new word on this frame.
        if self.live_preview.is_none()
            && self.reading.ends_with('い')
            && self.dictionary.supports_kana_ending(
                &self.reading,
                &self.reading,
                EndingStem::Copular,
            )
        {
            return true;
        }
        ending(&self.reading)
            .or_else(|| self.reading.ends_with("では").then_some("では"))
            .is_some_and(|suffix| {
                self.live_preview
                    .as_ref()
                    .is_none_or(|p| p.reading == self.reading && p.surface.ends_with(suffix))
            })
    }

    // Explicit dictionary and history choices already lead the list.
    pub(super) fn add_grammatical_candidate(
        &self,
        dictionary: &slime_converter::Dictionary,
        reading: &str,
        ranked: &[slime_converter::Candidate],
        candidates: &mut Vec<String>,
    ) -> bool {
        if dictionary.colloquial_phrase(reading) {
            super::push_unique(candidates, reading.to_owned());
            return true;
        }
        if candidates.is_empty()
            && let Some(first) = ranked.first()
            && let Some(surface) = self.converted_ending(reading, &first.surface)
        {
            candidates.push(surface.to_owned());
            return true;
        }
        false
    }

    // Only a complete chain can carry over to Space. Keep alternatives
    // selectable, including a noun that continues an ambiguous prefix.
    fn converted_ending<'a>(&'a self, reading: &str, first: &str) -> Option<&'a str> {
        if !self.preferences.live_conversion || self.reading != reading {
            return None;
        }
        // Space can otherwise re-split an already displayed verb when
        // the question is followed by an independent predicate.
        if let Some((verb, tail)) = reading.rsplit_once("のか")
            && matches!(
                tail,
                "わからない" | "わかる" | "もしれない" | "わかりません"
            )
            && let Some(live) = &self.live_preview
            && live.reading == reading
            && let Some((word, shown_tail)) = live.surface.rsplit_once("のか")
            && shown_tail == tail
            && self.dictionary.ends_completion_verb(verb, word)
            && !self.live_ranking_target_is_personalized(reading)
        {
            return Some(&live.surface);
        }
        let suffix = ending(reading)?;
        let visible = match &self.live_preview {
            Some(p) if p.reading == reading => &p.surface,
            // The compositor stores no preview when the kana are unchanged.
            None if first.starts_with(reading.strip_suffix(suffix)?) => &self.reading,
            _ => return None,
        };
        if !matches!(
            suffix,
            "でしょうか"
                | "はずなのに"
                | "はずがない"
                | "なんだけど"
                | "ってこと"
                | "っていうこと"
                | "ということ"
                | "たいけど"
                | "すから"
                | "すからだ"
                | "んでいこう"
                | "かしら"
        ) || !visible.ends_with(suffix)
            || (first != reading
                && (first.ends_with(suffix) || self.dictionary.has_exact_entry(reading, first)))
            || self.live_ranking_target_is_personalized(reading)
        {
            return None;
        }
        Some(visible)
    }

    // Leave the normal segmentation and all its checkpoints intact when
    // the lattice already agrees with the displayed ending.
    pub(super) fn repair_grammatical_ending(
        &mut self,
        previous: Option<&super::LivePreview>,
        resolved: &str,
    ) -> bool {
        // A phonetic spelling such as トシテ can attach to the preceding
        // loanword. Keep the connector only when its earlier kana were
        // already visible. Do not rewrite lexical kanji such as 意図して.
        let Some(suffix) = ending(resolved).or_else(|| {
            ["として", "について", "にとって", "にたいして", "によって"]
                .into_iter()
                .find(|suffix| {
                    resolved.ends_with(suffix)
                        && self.live_preview.as_ref().is_some_and(|p| {
                            p.surface.ends_with(&super::katakana_candidate(suffix))
                        })
                })
        }) else {
            return false;
        };
        if matches!(suffix, "です" | "ます")
            || self
                .live_preview
                .as_ref()
                .is_none_or(|p| p.surface.ends_with(suffix))
            || self.live_ranking_target_is_personalized(resolved)
        {
            return false;
        }
        // A complete place name (井の頭) outweighs a speculative question.
        if self.live_preview.as_ref().is_some_and(|preview| {
            self.dictionary
                .has_exact_region_surface(resolved, &preview.surface)
        }) {
            return false;
        }
        let Some((index, ch)) = suffix.char_indices().next_back() else {
            return false;
        };
        let surface = match previous {
            Some(previous)
                if previous.surface.ends_with(&suffix[..index])
                    && resolved.strip_suffix(ch) == Some(previous.reading.as_str()) =>
            {
                let mut surface = previous.surface.clone();
                surface.push(ch);
                surface
            }
            None => resolved.to_owned(),
            _ => return false,
        };
        if let Some(head) = resolved.strip_suffix(suffix)
            && let Some(stem) = required_stem(head, suffix)
            && !self.dictionary.supports_kana_ending(
                head,
                &surface[..surface.len() - suffix.len()],
                stem,
            )
        {
            return false;
        }
        // Retain only a prefix that still agrees with both representations.
        // Discarding it would rescore the entire sentence on the next key.
        let stable = previous
            .and_then(|p| p.stable_prefix.as_ref())
            .filter(|prefix| {
                surface.starts_with(&prefix.surface) && resolved.starts_with(&prefix.reading)
            })
            .cloned();
        self.set_live_literal_extension_checkpoint_preview(resolved, surface);
        if let Some(preview) = self.live_preview.as_mut() {
            preview.stable_prefix = stable;
        }
        true
    }
}

// Only seal a connective after seeing the next word. A following を
// can still turn で + すから into a location and a product name.
pub(super) fn advance_connective(previous: &mut super::LivePreview, resolved: &str) {
    if previous.reading.ends_with("ですから")
        && previous.surface.ends_with("ですから")
        && let Some(next) = resolved
            .strip_prefix(&previous.reading)
            .and_then(|s| s.chars().next())
        && !super::is_live_boundary_particle_character(next)
    {
        previous.stable_prefix = Some(super::live_stable_prefix(previous));
    }
}

#[cfg(test)]
mod tests {
    use crate::{EnginePreferences, InputEvent, SlimeAction, SlimeEngine, TECHNOLOGY_DICTIONARY};

    fn compose(keys: &str) -> SlimeEngine {
        let mut engine = SlimeEngine::bundled();
        engine.set_preferences(EnginePreferences {
            live_conversion: true,
            dictionary_packs: TECHNOLOGY_DICTIONARY,
            ..EnginePreferences::default()
        });
        for key in keys.chars() {
            engine.handle(InputEvent::Character(key));
        }
        engine
    }

    #[test]
    fn question_particles_extend_the_visible_copula_key_by_key() {
        for keys in ["iikannjidesu", "iikanjidesu", "いいかんじです"] {
            let mut engine = compose(keys);
            for (c, text) in [('k', "k"), ('a', "か"), ('n', "かn"), ('e', "かね")] {
                engine.handle(InputEvent::Character(c));
                assert_eq!(engine.snapshot().preedit, format!("いい感じです{text}"));
            }
            let (token, _) = engine.prepare_settled_live().unwrap();
            assert_eq!(
                engine.apply_settled_live(token, "いい感じで好かね"),
                Vec::<SlimeAction>::new()
            );
            let mut edit = engine.clone();
            edit.handle(InputEvent::Backspace);
            assert_eq!(edit.snapshot().preedit, "いい感じですか");
            assert!(
                engine
                    .handle(InputEvent::Enter)
                    .contains(&SlimeAction::Commit("いい感じですかね".into()))
            );
        }
    }

    #[test]
    fn particles_do_not_restart_a_word_inside_a_polite_ending() {
        for keys in [
            "いいかんじです",
            "だいじょうぶです",
            "どれです",
            "これです",
            "そうなります",
            "おもいます",
        ] {
            let base = compose(keys);
            let shown = base.snapshot().preedit;
            for suffix in [
                "かね",
                "かねえ",
                "かしら",
                "からね",
                "しね",
                "とも",
                "なあ",
                "のでね",
                "よね",
                "けどね",
                "かね。",
            ] {
                let mut engine = base.clone();
                let mut expected = shown.clone();
                for c in suffix.chars() {
                    engine.handle(InputEvent::Character(c));
                    expected.push(c);
                    assert_eq!(engine.snapshot().preedit, expected, "{keys}{suffix}");
                }
            }
        }
    }

    #[test]
    fn chains_extend_visible_text_across_particles_and_negation() {
        for (keys, expected) in [
            ("iikanjideshouka", "いい感じでしょうか"),
            ("いいかんじかしら", "いい感じかしら"),
            ("いいかんじっていうこ", "いい感じっていうこ"),
            ("いいかんじだとおも", "いい感じだとおも"),
            ("いいかんじではな", "いい感じではな"),
            ("きれいなんだけど", "きれいなんだけど"),
            ("きれいなんでしょうか", "きれいなんでしょうか"),
            ("いいんだけど", "いいんだけど"),
            ("たべるはずなのに", "食べるはずなのに"),
            ("たべるはずがない", "食べるはずがない"),
            ("たべたいけ", "食べたいけ"),
            ("たべなか", "食べなか"),
            ("はじめたいし", "始めたいし"),
            ("げんきだし", "元気だし"),
        ] {
            assert_eq!(compose(keys).snapshot().preedit, expected, "{keys}");
        }
    }

    #[test]
    fn complete_endings_survive_space_and_delayed_ranking() {
        for (keys, expected) in [
            ("あるはずなのに", "あるはずなのに"),
            ("はなすから", "話すから"),
            ("そうかしら", "そうかしら"),
        ] {
            let mut engine = compose(keys);
            assert_eq!(engine.snapshot().preedit, expected);
            engine.handle(InputEvent::Space);
            assert_eq!(engine.snapshot().preedit, expected);
        }
        let mut engine = compose("いいかんじでしょうか");
        let (token, _) = engine.prepare_settled_live().unwrap();
        assert_eq!(
            engine.apply_settled_live(token, "いい感じで消化"),
            Vec::<SlimeAction>::new()
        );
        assert_eq!(engine.snapshot().preedit, "いい感じでしょうか");
    }

    #[test]
    fn following_words_can_disambiguate_the_particle() {
        for (reading, expected) in [
            ("とうきょうではなをかう", "東京で花を買う"),
            ("ここでしょうかいする", "ここで紹介する"),
            ("ここでしょうかする", "ここで消化する"),
            ("げんきだして", "元気出して"),
            ("おもいだし", "思い出し"),
            ("うごきだし", "動き出し"),
            ("きおんのていか", "気温の低下"),
            ("ごいけんにたいし", "ご意見に対し"),
            ("そうかし", "草加市"),
            ("いのかしら", "井の頭"),
            ("みたかし", "三鷹市"),
            ("わたしはむかし", "私は昔"),
            ("がっこうですしをたべる", "学校で寿司を食べる"),
            ("ここですなをあつめる", "ここで砂を集める"),
            ("にほんですきなたべもの", "日本で好きな食べ物"),
            ("ここですからをつかう", "ここでScalaを使う"),
            ("いいかんじですからあした", "いい感じですから明日"),
        ] {
            assert_eq!(compose(reading).snapshot().preedit, expected, "{reading}");
        }
    }
}
