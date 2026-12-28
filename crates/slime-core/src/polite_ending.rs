//! A polite auxiliary and its following particles are one display unit.
//! Keep it provisional: further input can still reveal a noun after で.
use super::SlimeEngine;

fn ending(reading: &str) -> Option<&str> {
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

pub(super) fn breaks_ending(reading: &str, visible: &str, proposed: &str) -> bool {
    ending(reading).is_some_and(|suffix| {
        suffix.len() > "です".len() && visible.ends_with(suffix) && !proposed.ends_with(suffix)
    })
}

impl SlimeEngine {
    // The n of ね / な / の does not yet establish a new ん.
    pub(super) fn pending_polite_particle(&self) -> bool {
        self.romaji.pending() == "n"
            && ending(&self.reading).is_some_and(|suffix| {
                self.live_preview
                    .as_ref()
                    .is_none_or(|p| p.reading == self.reading && p.surface.ends_with(suffix))
            })
    }

    // Leave the normal segmentation and all its checkpoints intact when
    // the lattice already agrees with the displayed ending.
    pub(super) fn repair_polite_ending(
        &mut self,
        previous: Option<&super::LivePreview>,
        resolved: &str,
    ) -> bool {
        let Some(suffix) = ending(resolved) else {
            return false;
        };
        if suffix.len() <= "です".len()
            || self
                .live_preview
                .as_ref()
                .is_none_or(|p| p.surface.ends_with(suffix))
            || self.live_ranking_target_is_personalized(resolved)
        {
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
        self.set_live_literal_extension_checkpoint_preview(resolved, surface);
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
    fn following_words_can_disambiguate_the_particle() {
        for (reading, expected) in [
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
