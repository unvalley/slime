//! A local character model ranks whole reading paths independently from
//! the incremental preview. Never use the model's displayed text as input
//! to the next lattice or to completion and history lookups.
use super::{LiveStablePrefix, SlimeEngine, grammar, is_live_converted_character};

const BUCKETS: usize = 1 << 22;
const WAYS: usize = 8;
const TAG: u32 = 0x00ff_ffff;
// Most alternative paths differ at only one word. Share the hot
// n-grams across them without keeping typed data between keystrokes.
type Counts = [(u64, f32); 256];
const MIN_READING_BYTES: usize = 9 * 'あ'.len_utf8();
const STOP: char = '。';

/// Shared read-only support for the high-accuracy profile.
pub struct SentenceModel {
    table: Vec<u8>,
    counts: [f32; 256],
}

impl std::fmt::Debug for SentenceModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SentenceModel").finish_non_exhaustive()
    }
}

impl SentenceModel {
    const MAGIC: &[u8; 8] = b"SLIMEL01";
    pub const SIZE: usize = Self::MAGIC.len() + BUCKETS * WAYS * 4;
    /// Eight entries per bucket. The high byte encodes the log count,
    /// and the other three bytes verify a match before using the count.
    #[must_use]
    pub fn load(table: Vec<u8>) -> Option<Self> {
        if table.len() != Self::SIZE || !table.starts_with(Self::MAGIC) {
            return None;
        }
        Some(Self {
            table,
            counts: std::array::from_fn(|i| {
                2f32.powf((f32::from(u8::try_from(i).unwrap_or_default()) - 1.) / 8.)
            }),
        })
    }

    fn count(&self, key: u128, cache: &mut Counts) -> f32 {
        let low = u64::try_from(key & u128::from(u64::MAX)).unwrap_or_default();
        let high = u64::try_from(key >> 64).unwrap_or_default();
        let key = low ^ high.wrapping_mul(0xd6e8_feb8_6659_fd93);
        let hash = (key ^ (key >> 23)).wrapping_mul(0x9E37_79B1_85EB_CA87);
        let slot = &mut cache[(hash >> 32) as usize % 256];
        if slot.0 != hash {
            *slot = (hash, self.lookup(hash));
        }
        slot.1
    }

    fn lookup(&self, hash: u64) -> f32 {
        let start = (hash >> 42) as usize * WAYS;
        let tag = u32::try_from((hash >> 18) & u64::from(TAG)).unwrap_or_default();
        let offset = Self::MAGIC.len() + start * 4;
        let bucket = &self.table[offset..offset + 4 * WAYS];
        for &entry in bucket.as_chunks::<4>().0 {
            let item = u32::from_le_bytes(entry);
            if item == 0 {
                break;
            }
            if item & TAG == tag {
                return self.counts[(item >> 24) as usize];
            }
        }
        0.
    }

    // Interpolate each longer context with the shorter one. The mass
    // assigned to backoff falls as the context becomes more frequent.
    fn likelihood<const BACKWARD: bool>(
        &self,
        chars: impl Iterator<Item = char>,
        cache: &mut Counts,
    ) -> (f32, f32) {
        let mut window = if BACKWARD {
            u128::from(STOP) << 64
        } else {
            u128::from(STOP)
        };
        let mut prev = [self.count(u128::from(STOP), cache), 0., 0., 0., 0.];
        let (mut score, mut last) = (0., 0.);
        for c in chars.chain([STOP]) {
            let code = u128::from(c);
            window = if BACKWARD {
                window >> 16 | code << 64
            } else {
                window << 16 | code
            };
            let mut freq = [self.count(code, cache), 0., 0., 0., 0.];
            let mut prob = (freq[0] + 0.3) / 3_000_000_000.;
            for (i, shift) in [48, 32, 16, 0].into_iter().enumerate() {
                let k = if BACKWARD {
                    window >> shift
                } else {
                    window & (u128::MAX >> (48 + shift))
                };
                let n = prev[i];
                if n > 0. {
                    freq[i + 1] = self.count(k, cache);
                    let backoff = 10. * n.sqrt() + 2.;
                    prob = (freq[i + 1] + backoff * prob) / (n + backoff);
                }
            }
            prev = freq;
            last = prob.ln();
            score += last;
        }
        (score, last)
    }

    fn rank(&self, paths: Vec<(i32, String)>) -> Option<(String, f32)> {
        let mut cache = [(0, 0.); 256];
        paths
            .into_iter()
            .map(|(cost, surface)| {
                let (left, stop) = self.likelihood::<false>(surface.chars(), &mut cache);
                let (right, _) = self.likelihood::<true>(surface.chars().rev(), &mut cache);
                // A log probability is a sum of negative terms. Compensate
                // for its bias toward compressed kanji spellings, especially
                // for longer transliterations.
                let length = u16::try_from(surface.chars().count()).unwrap_or_default();
                let kana =
                    u16::try_from(surface.chars().filter(|c| matches!(c, 'ァ'..='ヺ')).count())
                        .unwrap_or_default();
                let score = f64::from(cost)
                    - 250. * f64::from(left + right)
                    - 150. * f64::from(length)
                    - 200. * f64::from(kana);
                (score, surface, stop)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, s, p)| (s, p))
    }
}

#[derive(Clone, Debug)]
pub(super) struct SentencePreview {
    pub(super) visible: LiveStablePrefix,
    proposal: LiveStablePrefix,
}

impl SlimeEngine {
    pub fn set_sentence_model(&mut self, model: Option<&'static SentenceModel>) {
        self.sentence_model = model;
        if model.is_none() {
            self.sentence_preview = None;
        }
    }

    pub(super) fn refresh_sentence(&mut self) {
        let Some(model) = self.sentence_model else {
            return;
        };
        let old = self.sentence_preview.take();
        if !self.preferences.live_conversion
            || self.preferences.private_mode
            || self.live_preview_suppressed
            || self.settled.is_some()
            || self.transformed_surface.is_some()
            || self.edit.blocks_ranking()
            || !(MIN_READING_BYTES..=85 * 3).contains(&self.reading.len())
        {
            return;
        }
        // Pending consonants and terminal punctuation do not supply
        // enough evidence to discard a previously displayed sentence.
        if !matches!(self.romaji.pending(), "" | "nn")
            || self.reading.ends_with(['っ', '。', '！', '？'])
        {
            self.sentence_preview = old;
            return;
        }
        let reading = self.resolved_reading();
        if !reading
            .chars()
            .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー' | '、'))
            || self.live_ranking_target_is_personalized(&reading)
            || self
                .user_data
                .has_personalization_in_reading(&reading, false)
        {
            return;
        }
        let base = self.tail_preedit();
        // Preserve the numeric formatter's month spelling as well as
        // explicit terminology supplied by the compound layer.
        if (old.is_none()
            && base.ends_with(super::is_kanji_character)
            && self.dictionary.has_sentence_word_tail(&reading, &base))
            || base
                .as_bytes()
                .windows(4)
                .any(|w| w[0].is_ascii_digit() && &w[1..] == "月".as_bytes())
            || slime_converter::Dictionary::uses_bundled_compound(&reading, &base)
        {
            return;
        }
        let Some((surface, stop)) = model.rank(self.dictionary.sentence_paths(&reading, 80)) else {
            return;
        };
        let proposal = LiveStablePrefix { reading, surface };
        let prior = old.filter(|p| proposal.reading.starts_with(&p.proposal.reading));
        // A single newly entered kana must not introduce a fresh
        // ideograph after a complete word (e.g. ...るひ → ...る日).
        // Keep the previous proposal too, so the next key cannot promote
        // this rejected fragment via the agreement check below.
        if let Some(p) = prior.as_ref()
            && !p.visible.surface.ends_with(super::is_kanji_character)
            && proposal.reading.len() == p.visible.reading.len() + 'あ'.len_utf8()
            && proposal
                .surface
                .strip_prefix(&p.visible.surface)
                .is_some_and(|s| s.chars().count() == 1 && s.ends_with(super::is_kanji_character))
        {
            self.sentence_preview = prior;
            return;
        }
        // The last forward log probability estimates a sentence break.
        // At weak boundaries wait for agreement on the next kana, unless
        // the dictionary confirms a multi-kana word at the right edge.
        let visible = if grammar::breaks_ending(&proposal.reading, &base, &proposal.surface) {
            LiveStablePrefix {
                reading: proposal.reading.clone(),
                surface: base,
            }
        } else if stop >= -4.1
            || proposal.surface.ends_with('、')
            || (stop >= -8.
                && proposal.surface.ends_with(is_live_converted_character)
                && self
                    .dictionary
                    .has_sentence_word_tail(&proposal.reading, &proposal.surface))
        {
            proposal.clone()
        } else if let Some(p) = prior {
            if proposal.surface.starts_with(&p.proposal.surface)
                && proposal.reading.len() - p.visible.reading.len() >= 5 * 3
            {
                p.proposal
            } else if proposal.reading.len() - p.visible.reading.len() <= 8 * 3 {
                p.visible
            } else {
                LiveStablePrefix {
                    reading: proposal.reading.clone(),
                    surface: base,
                }
            }
        } else {
            LiveStablePrefix {
                reading: proposal.reading.clone(),
                surface: base,
            }
        };
        self.sentence_preview = Some(SentencePreview { visible, proposal });
    }

    pub(super) fn sentence_display(&self) -> Option<String> {
        let p = &self.sentence_preview.as_ref()?.visible;
        if self.romaji.pending() == "nn" && p.reading == self.resolved_reading() {
            return Some(p.surface.clone());
        }
        let suffix = self.reading.strip_prefix(&p.reading)?;
        let mut text = super::joined_live_surface(&p.surface, suffix);
        text.push_str(self.romaji.preview());
        Some(text)
    }

    // An idle correction with much weaker local context is more likely to
    // replace a correct reading. Refuse it only when the sentence path was active.
    pub(super) fn prefer_visible_sentence(&self, shown: &str, proposed: &str) -> bool {
        let Some(model) = self.sentence_model else {
            return false;
        };
        if shown == proposed {
            return false;
        }
        if self.sentence_preview.is_none() {
            // Keep the same boundary decision during the first idle pass.
            // Swapping a complete short compound for a homophone (向上
            // to 工場) is disruptive even when no key has been pressed.
            return self.settled.is_none()
                && self.reading.len() == MIN_READING_BYTES
                && shown.len() == proposed.len()
                && shown.ends_with(super::is_kanji_character)
                && proposed.ends_with(super::is_kanji_character)
                && self.dictionary.has_sentence_word_tail(&self.reading, shown);
        }
        let mut cache = [(0, 0.); 256];
        let mut support = |text: &str| {
            model.likelihood::<false>(text.chars(), &mut cache).0
                + model.likelihood::<true>(text.chars().rev(), &mut cache).0
        };
        support(shown) - support(proposed) > 9.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EnginePreferences, InputEvent, SlimeAction};

    fn preview() -> SlimeEngine {
        let mut engine = SlimeEngine::bundled();
        engine.set_preferences(EnginePreferences {
            live_conversion: true,
            ..EnginePreferences::default()
        });
        for c in "まんぞくいくしあがり".chars() {
            engine.handle(InputEvent::Character(c));
        }
        let visible = LiveStablePrefix {
            reading: engine.reading.clone(),
            surface: "満足いく仕上がり".to_owned(),
        };
        engine.sentence_preview = Some(SentencePreview {
            proposal: visible.clone(),
            visible,
        });
        engine
    }

    #[test]
    fn truncated_table_is_never_used() {
        assert!(SentenceModel::load(b"SLIMEL01".to_vec()).is_none());
    }

    #[test]
    fn enter_and_delete_operate_on_the_visible_sentence() {
        let mut engine = preview();
        assert_eq!(engine.preedit(), "満足いく仕上がり");
        let actions = engine.handle(InputEvent::Enter);
        assert!(actions.contains(&SlimeAction::Commit("満足いく仕上がり".into())));
        assert!(engine.sentence_preview.is_none());
        let mut engine = preview();
        engine.handle(InputEvent::Backspace);
        assert_eq!(engine.preedit(), "満足いく仕上が");
        assert!(engine.sentence_preview.is_none());
    }

    #[test]
    fn preview_never_carries_across_an_unrelated_reading_or_context() {
        let mut engine = preview();
        engine.reading.push('だ');
        assert_eq!(
            engine.sentence_display().as_deref(),
            Some("満足いく仕上がりだ")
        );
        engine.reading.clear();
        assert!(engine.sentence_display().is_none());
        engine.reset_context();
        assert!(engine.sentence_preview.is_none());
    }
}
