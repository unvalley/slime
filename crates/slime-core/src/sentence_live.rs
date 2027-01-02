//! A local character model ranks whole reading paths independently from
//! the incremental preview. Never use the model's displayed text as input
//! to the next lattice or to completion and history lookups.
use super::{LiveStablePrefix, SlimeEngine, grammar, is_live_converted_character};

mod phrase;
mod ranker;
mod storage;
mod tail;
use storage::Table;
const BUCKETS: usize = 1 << 22;
const WAYS: usize = 8;
const TAG: u32 = 0x00ff_ffff;
// Most alternative paths differ at only one word. Share the hot
// n-grams across them without keeping typed data between keystrokes.
struct Counts {
    frequencies: [(u64, f32); 256],
    transitions: [(u128, [f32; 5], f32); 256],
}

impl Counts {
    fn new() -> Self {
        Self {
            frequencies: [(0, 0.); 256],
            transitions: [(0, [0.; 5], 0.); 256],
        }
    }
}
const MAX_CLAUSE_BYTES: usize = 85 * 'あ'.len_utf8();
const MIN_READING_BYTES: usize = 9 * 'あ'.len_utf8();
const STOP: char = '。';

/// Shared read-only support for the high-accuracy profile.
pub struct SentenceModel {
    table: Table,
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
    pub const RANKED_SIZE: usize = Self::SIZE + ranker::SIZE;

    /// Eight entries per bucket. The high byte encodes the log count,
    /// and the other three bytes verify a match before using the count.
    #[must_use]
    pub fn load(table: Vec<u8>) -> Option<Self> {
        Self::from_table(Table::Owned(table))
    }

    /// Open a snapshot so model replacement cannot change active sessions.
    #[must_use]
    pub fn open(path: &std::path::Path) -> Option<Self> {
        Self::from_table(Table::open(path)?)
    }

    fn from_table(table: Table) -> Option<Self> {
        if !table.valid() {
            return None;
        }
        Some(Self {
            table,
            counts: std::array::from_fn(|i| {
                2f32.powf((f32::from(u8::try_from(i).unwrap_or_default()) - 1.) / 8.)
            }),
        })
    }

    fn count_hash(key: u128) -> u64 {
        let low = u64::try_from(key & u128::from(u64::MAX)).unwrap_or_default();
        let high = u64::try_from(key >> 64).unwrap_or_default();
        let key = low ^ high.wrapping_mul(0xd6e8_feb8_6659_fd93);
        (key ^ (key >> 23)).wrapping_mul(0x9E37_79B1_85EB_CA87)
    }

    fn count(&self, key: u128, cache: &mut Counts) -> f32 {
        let hash = Self::count_hash(key);
        let slot = &mut cache.frequencies[(hash >> 32) as usize % 256];
        if slot.0 != hash {
            *slot = (hash, self.lookup(hash));
        }
        slot.1
    }

    fn lookup(&self, hash: u64) -> f32 {
        let tag = u32::try_from((hash >> 18) & u64::from(TAG)).unwrap_or_default();
        let item = self.table.lookup((hash >> 42) as usize, tag);
        if item == 0 {
            0.
        } else {
            self.counts[(item >> 24) as usize]
        }
    }

    fn likelihood<const BACKWARD: bool>(
        &self,
        chars: impl Iterator<Item = char>,
        cache: &mut Counts,
    ) -> (f32, f32) {
        self.measure::<BACKWARD, false>(chars, cache, &mut [0.; 64])
    }

    // Interpolate each longer context with the shorter one. The mass
    // assigned to backoff falls as the context becomes more frequent.
    fn measure<const BACKWARD: bool, const DETAIL: bool>(
        &self,
        chars: impl Iterator<Item = char>,
        cache: &mut Counts,
        x: &mut [f32; 64],
    ) -> (f32, f32) {
        let mut window = if BACKWARD {
            u128::from(STOP) << 64
        } else {
            u128::from(STOP)
        };
        let mut prev = [self.count(u128::from(STOP), cache), 0., 0., 0., 0.];
        let (mut score, mut last) = (0., 0.);
        let direction = usize::from(BACKWARD);
        for (pos, c) in chars.chain([STOP]).enumerate() {
            let code = u128::from(c);
            window = if BACKWARD {
                window >> 16 | code << 64
            } else {
                window << 16 | code
            };
            // The same five characters have the same conditional
            // probability in a given direction across all competing paths.
            let key = (window & ((1 << 80) - 1)) | (u128::from(BACKWARD) << 80);
            let fold =
                u64::try_from((key ^ (key >> 48)) & u128::from(u64::MAX)).unwrap_or_default();
            let slot = (fold.wrapping_mul(0x9e37_79b1_85eb_ca87) >> 56) as usize;
            if !DETAIL && cache.transitions[slot].0 == key {
                (_, prev, last) = cache.transitions[slot];
                score += last;
                continue;
            }
            let mut freq = [self.count(code, cache), 0., 0., 0., 0.];
            let mut prob = (freq[0] + 0.3) / 3_000_000_000.;
            let mut alt = prob;
            let mut order = 0;
            if DETAIL {
                x[14] += f32::from(freq[0] > 0.);
                x[19] += (freq[0] + 1.).ln();
                x[24] += prob.ln();
            }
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
                    if DETAIL {
                        let mass = 0.03 * n + 5.;
                        alt = (freq[i + 1] + mass * alt) / (n + mass);
                    }
                }
                if DETAIL {
                    if freq[i + 1] > 0. {
                        order = i + 1;
                        x[15 + i] += 1.;
                    }
                    x[20 + i] += (freq[i + 1] + 1.).ln();
                    x[25 + i] += prob.ln();
                }
            }
            prev = freq;
            last = prob.ln();
            if DETAIL {
                x[29 + direction] += last;
                x[31 + direction] += alt.ln();
                x[33] += last.min(-8.) + 8.;
                x[34] += last.min(-12.) + 12.;
                x[35 + direction] = x[35 + direction].min(last);
                x[37 + order] += 1.;
                x[42 + direction] = last;
                if pos == 0 {
                    x[44 + direction] = last;
                }
                if matches!(c, '一'..='鿿') {
                    x[46] += last;
                }
                if matches!(c, 'ァ'..='ヺ') {
                    x[47] += last;
                }
            } else {
                cache.transitions[slot] = (key, prev, last);
            }
            score += last;
        }
        (score, last)
    }
}

#[derive(Clone, Debug)]
pub(super) struct SentencePreview {
    pub(super) visible: LiveStablePrefix,
    proposal: LiveStablePrefix,
    // A local spelling repair is display-only. The sentence ranker's
    // agreement and deferral checks must keep using its own hypotheses.
    repaired: Option<LiveStablePrefix>,
}

fn ends_in_kanji_pair(surface: &str) -> bool {
    let mut chars = surface.chars().rev();
    chars.next().is_some_and(super::is_kanji_character)
        && chars.next().is_some_and(super::is_kanji_character)
}

// Do not introduce a fresh conversion on a weak boundary just because
// both paths guessed the same word. A resolved nasal or a correction
// of an existing compound supplies independent evidence.
fn confirms_compound(
    proposal: &LiveStablePrefix,
    base: &str,
    prior: Option<&SentencePreview>,
) -> bool {
    proposal.surface == base
        && ends_in_kanji_pair(base)
        && (proposal.reading.ends_with('ん')
            || prior.is_some_and(|p| {
                let old = &p.visible.surface;
                ends_in_kanji_pair(old)
                    && super::is_one_kana_extension(&p.visible.reading, &proposal.reading)
                    && old.chars().count() == base.chars().count()
                    && old
                        .chars()
                        .rev()
                        .zip(base.chars().rev())
                        .take(2)
                        .all(|(a, b)| a != b)
            }))
}

impl SentencePreview {
    // Anchor both representations at the same comma. Beyond the bounded
    // lattice, only the active clause needs decoding.
    fn active_clause<'a>(&self, reading: &'a str) -> Option<(String, &'a str)> {
        let (lead, tail) = reading.rsplit_once('、')?;
        if !reading.starts_with(&self.visible.reading) || tail.len() < MIN_READING_BYTES {
            return None;
        }
        let head = if let Some(suffix) = lead.strip_prefix(&self.visible.reading) {
            // The latest comma was typed after the last accepted proposal.
            // Include the still literal text up to that comma.
            super::joined_live_surface(&self.visible.surface, suffix)
        } else {
            let (old_lead, _) = self.visible.reading.rsplit_once('、')?;
            if old_lead != lead {
                return None;
            }
            self.visible.surface.rsplit_once('、')?.0.to_owned()
        };
        Some((head, tail))
    }

    // The incremental decoder can disagree with the sentence model far
    // before a protected ending. Keep the visible clause when only its
    // final kana are at issue (e.g. とおも before と思います).
    fn extend_ending(&self, reading: &str, base: &str) -> Option<String> {
        let previous = &self.visible;
        let added = reading.strip_prefix(&previous.reading)?;
        if added.is_empty() || added.len() > 4 * 'あ'.len_utf8() || !base.ends_with(added) {
            return None;
        }
        let suffix = grammar::ending(reading)?;
        let visible = super::joined_live_surface(&previous.surface, added);
        visible.ends_with(suffix).then_some(visible)
    }

    fn appends_single_kanji(&self, proposal: &LiveStablePrefix) -> bool {
        !self.visible.surface.ends_with(super::is_kanji_character)
            && proposal.reading.len() == self.visible.reading.len() + 'あ'.len_utf8()
            && proposal
                .surface
                .strip_prefix(&self.visible.surface)
                .is_some_and(|s| s.chars().count() == 1 && s.ends_with(super::is_kanji_character))
    }

    // After a predicate and a particle have established a formal noun,
    // later context may improve the rest of the sentence without changing
    // its kana spelling. Never replace a lexical noun or part of a compound.
    fn keep_noun_spelling(&self, next: &mut String) {
        let old = &self.visible.surface;
        let common = old
            .chars()
            .zip(next.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        if !old[..common].ends_with(['る', 'た', 'い', 'う', 'く', 'す', 'む', 'ぶ', 'ぬ'])
        {
            return;
        }
        let mut chars = next[common..].chars();
        let noun = match chars.next() {
            Some('時') => "とき",
            Some('事') => "こと",
            Some('物') => "もの",
            Some('為') => "ため",
            Some('所') => "ところ",
            Some('筈') => "はず",
            Some('訳') => "わけ",
            _ => return,
        };
        if let Some(particle) = chars.next()
            && super::is_likely_particle_character(particle)
            && old[common..]
                .strip_prefix(noun)
                .is_some_and(|tail| tail.starts_with(particle))
        {
            next.replace_range(common..common + '時'.len_utf8(), noun);
        }
    }

    // A weak right edge must not rewrite a distant character on its
    // own. Confirm that change in two successive hypotheses, or wait
    // for a strong sentence boundary. Unconverted kana may always
    // resolve. Allow the active suffix to form a new word, but wait
    // for confirmation when one kana would both rewrite the previous
    // conversion and add a further ideograph (中世 → 中性化).
    fn defer_rewrite(&self, next: &LiveStablePrefix, base: &str, stop: f32) -> bool {
        if stop >= -2.65
            || next.reading.len() - self.visible.reading.len() > 9 * 3
            || next.surface.starts_with(&self.proposal.surface)
        {
            return false;
        }
        let old = &self.visible.surface;
        let expanding = super::is_one_kana_extension(&self.visible.reading, &next.reading)
            && next.surface.chars().count() > old.chars().count()
            // A title supplies evidence for the name immediately before it.
            && !next.surface.ends_with(['氏', '様', '君', '殿'])
            && (ends_in_kanji_pair(&next.surface)
                // A phonetic fallback is not a better spelling when the
                // dictionary still supports the compound (北海 → ホッカイド).
                || (ends_in_kanji_pair(old)
                    && next.surface.ends_with(super::is_katakana_character)
                    && base.starts_with(old)));
        let protected = old
            .char_indices()
            .rev()
            .skip(if expanding { 0 } else { 2 })
            .find(|&(_, c)| is_live_converted_character(c))
            .map_or(0, |(i, c)| i + c.len_utf8());
        !next.surface.starts_with(&old[..protected])
    }
}

impl SlimeEngine {
    pub fn set_sentence_model(&mut self, model: Option<&'static SentenceModel>) {
        self.sentence_model = model;
        if model.is_none() {
            self.sentence_preview = None;
        }
    }

    // The sentence model can give a rare transliteration a high stop
    // probability (かいぜ → カイゼ). Don't seal that spelling while
    // the incremental decoder still has an unfinished dictionary prefix.
    fn speculative_tail<'a>(&self, p: &'a LiveStablePrefix) -> Option<(&'a str, &'a str)> {
        let lead = p.surface.trim_end_matches(super::is_katakana_character);
        let kana = &p.surface[lead.len()..];
        if kana.len() < 2 * 'あ'.len_utf8()
            || !(lead.ends_with(super::is_likely_particle_character) || lead.ends_with('て'))
        {
            return None;
        }
        let split = p.reading.len().checked_sub(kana.len())?;
        let tail = p.reading.get(split..)?;
        (p.reading[..split].ends_with(lead.chars().next_back()?)
            && tail.chars().all(super::is_hiragana)
            && super::katakana_candidate(tail) == kana
            && !self.dictionary.common_noun_tail(tail, kana)
            && (self.dictionary.has_competing_compound(tail)
                || (tail.len() == 2 * 'あ'.len_utf8()
                    && self
                        .dictionary
                        .unambiguous_compound(&format!("{tail}ん"))
                        .is_some())))
        .then_some((lead, tail))
    }

    fn phonetic_repair(
        &self,
        last: &LiveStablePrefix,
        base: &super::LivePreview,
    ) -> Option<String> {
        if !super::is_one_kana_extension(&last.reading, &base.reading) {
            return None;
        }
        if self.resolves_phonetic_tail(last, base) {
            return Some(base.surface.clone());
        }
        // A disagreement earlier in the sentence should not force the
        // prefix to change. Only replace the aligned word after a particle.
        let (lead, tail) = self.speculative_tail(last)?;
        let word = &base.reading[last.reading.len() - tail.len()..];
        if let Some(noun) = self.dictionary.unambiguous_compound(word) {
            return Some(format!("{lead}{noun}"));
        }
        None
    }

    // The sentence preview can lag several keys behind. Only reopen the
    // exact suffix that the incremental decoder has now resolved, keeping
    // the prefix shared by the two paths intact.
    fn resolves_phonetic_tail(
        &self,
        last: &LiveStablePrefix,
        preview: &super::LivePreview,
    ) -> bool {
        let old = last.surface.as_str();
        let Some(new_kana) = preview.reading.chars().next_back() else {
            return false;
        };
        let katakana = old.ends_with(super::is_katakana_character);
        if !katakana && (new_kana != 'ん' || !old.ends_with(super::is_hiragana)) {
            return false;
        }
        let lead = if katakana {
            old.trim_end_matches(super::is_katakana_character)
        } else {
            let stem = old.trim_end_matches(super::is_hiragana);
            let tail = &old[stem.len()..];
            if tail.len() != 2 * 'あ'.len_utf8() || !last.reading.ends_with(tail) {
                return false;
            }
            stem
        };
        let surface = &preview.surface;
        // A compound may include a single preceding ideograph (生 + シャイ)
        // or the model may have consumed the particle (に + むえ → ニムエ).
        let protected = lead.strip_suffix(super::is_kanji_character).unwrap_or(lead);
        if !surface.starts_with(protected) {
            return false;
        }
        if !ends_in_kanji_pair(surface) {
            return false;
        }
        // A partial loanword can also precede a name (エカテリンブルク).
        // Only trust a full compound that shares its left boundary with
        // the provisional text. Do not consume part of the previous word.
        surface.char_indices().rev().skip(1).take(3).any(|(i, _)| {
            let (prefix, word) = surface.split_at(i);
            if i < protected.len()
                || !word.chars().all(super::is_kanji_character)
                || !(old.starts_with(prefix)
                    || (prefix.strip_suffix(super::is_likely_particle_character) == Some(lead)
                        && old.starts_with(&super::katakana_candidate(prefix))))
            {
                return false;
            }
            preview
                .reading
                .char_indices()
                .rev()
                .skip(2)
                .take(6)
                .any(|(start, _)| {
                    let reading = &preview.reading[start..];
                    self.dictionary.common_noun_tail(reading, word)
                        || self.dictionary.is_common_completion_base(reading, word)
                        || (prefix.ends_with(super::is_likely_particle_character)
                            && self.dictionary.has_exact_entry(reading, word)
                            && !self.dictionary.has_surface_continuation(
                                reading,
                                &super::katakana_candidate(reading),
                            ))
                })
        })
    }

    fn sentence_candidate(
        &self,
        model: &SentenceModel,
        reading: &str,
        base: &str,
        initial: bool,
    ) -> Option<(String, f32)> {
        // Preserve the numeric formatter's month and clock spellings as well as
        // explicit terminology supplied by the compound layer.
        if (initial
            && base.ends_with(super::is_kanji_character)
            && self.dictionary.has_sentence_word_tail(reading, base))
            || base.as_bytes().windows(4).any(|w| {
                w[0].is_ascii_digit() && (&w[1..] == "月".as_bytes() || &w[1..] == "時".as_bytes())
            })
        {
            return None;
        }
        let protected = slime_converter::Dictionary::protected_sentence_prefix(reading, base);
        if protected.is_some_and(|(prefix, _)| base.len() - prefix.len() < 3 * 3) {
            return None;
        }
        // A confirmed leading compound fixes both sides of the
        // boundary. Search the suffix without reinterpreting the prefix.
        let (prefix, skip) = protected.unwrap_or_default();
        let tail = &reading[skip..];
        if skip > 0 && tail.len() < MIN_READING_BYTES {
            return None;
        }
        let budget = match tail.len() / 3 {
            0..=15 => 20,
            16..=24 => 48,
            _ => 80,
        };
        let (mut surface, stop) = model.rank(self.dictionary.sentence_paths(tail, budget))?;
        if skip > 0 {
            surface.insert_str(0, prefix);
        }
        if protected.is_some() && (!surface.starts_with(prefix) || stop < -3.0) {
            return None;
        }
        Some((surface, stop))
    }

    fn can_preview_sentence(&self) -> bool {
        self.preferences.live_conversion
            && !self.is_private()
            && !self.live_preview_suppressed
            && self.settled.is_none()
            && self.transformed_surface.is_none()
            && !self
                .live_preview
                .as_ref()
                .is_some_and(|p| p.checkpoint_kind == super::LiveCheckpointKind::Contextual)
            && !self.edit.blocks_ranking()
            && self.reading.len() >= MIN_READING_BYTES
            && (self.reading.len() <= MAX_CLAUSE_BYTES
                || self
                    .reading
                    .rsplit_once('、')
                    .is_some_and(|(_, tail)| tail.len() <= MAX_CLAUSE_BYTES))
    }

    fn can_rank_sentence_reading(&self, reading: &str) -> bool {
        reading
            .chars()
            .all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー' | '、'))
            && !self.live_ranking_target_is_personalized(reading)
            && !self
                .user_data
                .has_personalization_in_reading(reading, false)
    }

    // A complete particle can disambiguate the previous word even
    // though it is unlikely to end a sentence (中性化 + ら → 中世から).
    fn confirms_particle_boundary(
        &self,
        next: &LiveStablePrefix,
        base: &str,
        prior: Option<&SentencePreview>,
    ) -> bool {
        let particle = match next.reading.chars().next_back() {
            Some('ら') => "から",
            Some('で') => "まで",
            Some('り') => "より",
            _ => return false,
        };
        let (Some(reading), Some(surface)) = (
            next.reading.strip_suffix(particle),
            next.surface.strip_suffix(particle),
        ) else {
            return false;
        };
        // The particle establishes a boundary, not a different spelling
        // for a noun already converted at that boundary.
        if base
            .strip_suffix(particle)
            .is_some_and(|s| s.ends_with(is_live_converted_character))
            || prior.is_some_and(|p| {
                p.visible.reading == reading
                    && p.visible.surface.ends_with(is_live_converted_character)
            })
        {
            return false;
        }
        surface.ends_with(is_live_converted_character)
            && self.dictionary.has_sentence_word_tail(reading, surface)
    }

    pub(super) fn refresh_sentence(&mut self) {
        let previous = self
            .sentence_preview
            .as_mut()
            .and_then(|p| p.repaired.take());
        self.rank_sentence();
        let Some(sentence) = &self.sentence_preview else {
            return;
        };
        let visible = &sentence.visible;
        // Keep the completed noun only while the same stale sentence
        // prefix is being extended. A fresh hypothesis supersedes it.
        let repair = previous
            .filter(|fixed| {
                fixed.reading.len() > visible.reading.len()
                    && fixed.reading.starts_with(&visible.reading)
                    && self.reading.starts_with(&fixed.reading)
            })
            .or_else(|| {
                let base = self.live_preview.as_ref()?;
                if self.romaji.pending() != "nn" && self.reading != base.reading {
                    return None;
                }
                self.phonetic_repair(visible, base)
                    .map(|surface| LiveStablePrefix {
                        reading: base.reading.clone(),
                        surface,
                    })
            });
        let repair = repair.or_else(|| self.confirmed_tail(sentence));
        if let Some(sentence) = &mut self.sentence_preview {
            sentence.repaired = repair;
        }
    }

    fn rank_sentence(&mut self) {
        let Some(model) = self.sentence_model else {
            return;
        };
        let old = self.sentence_preview.take();
        if !self.can_preview_sentence() {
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
        if !self.can_rank_sentence_reading(&reading) {
            return;
        }
        let base = self.raw_tail_preedit();
        // The previous sentence preview may end in a provisional fragment.
        // Retaining it would append raw kana to that fragment (件きゅう)
        // even when both the new proposal and the lattice agree on 研究.
        if old.as_ref().is_some_and(|last| {
            super::live_conversion::completes_visible_noun(
                &self.dictionary,
                &reading,
                &base,
                &last.visible.surface,
            )
        }) {
            return;
        }
        let candidate = if reading.len() > MAX_CLAUSE_BYTES {
            let Some((head, tail)) = old.as_ref().and_then(|p| p.active_clause(&reading)) else {
                self.sentence_preview = old;
                return;
            };
            let last = base.rsplit_once('、').map_or(tail, |(_, b)| b);
            let Some((suffix, stop)) = self.sentence_candidate(model, tail, last, false) else {
                self.sentence_preview = old;
                return;
            };
            let mut surface = head;
            surface.push('、');
            surface.push_str(&suffix);
            Some((surface, stop))
        } else {
            self.sentence_candidate(model, &reading, &base, old.is_none())
        };
        let Some((surface, stop)) = candidate else {
            return;
        };
        let prior = old.filter(|p| reading.starts_with(&p.proposal.reading));
        let mut proposal = LiveStablePrefix { reading, surface };
        if let Some(p) = &prior {
            p.keep_noun_spelling(&mut proposal.surface);
        }
        // A single newly entered kana must not introduce a fresh
        // ideograph after a complete word (e.g. ...るひ → ...る日).
        // Keep the previous proposal too, so the next key cannot promote
        // this rejected fragment via the agreement check below.
        if prior
            .as_ref()
            .is_some_and(|p| p.appends_single_kanji(&proposal))
        {
            self.sentence_preview = prior;
            return;
        }
        let visible = self.choose_visible(&proposal, prior, base, stop);
        self.sentence_preview = Some(SentencePreview {
            visible,
            proposal,
            repaired: None,
        });
    }

    fn choose_visible(
        &self,
        proposal: &LiveStablePrefix,
        prior: Option<SentencePreview>,
        base: String,
        stop: f32,
    ) -> LiveStablePrefix {
        // The last forward log probability estimates a sentence break.
        // At weak boundaries wait for agreement on the next kana, unless
        // the dictionary confirms a multi-kana word at the right edge.
        if grammar::breaks_ending(&proposal.reading, &base, &proposal.surface) {
            LiveStablePrefix {
                reading: proposal.reading.clone(),
                surface: prior
                    .as_ref()
                    .and_then(|p| p.extend_ending(&proposal.reading, &base))
                    .unwrap_or(base),
            }
        } else if super::live_conversion::breaks_boundary(
            &self.dictionary,
            &proposal.reading,
            &base,
            &proposal.surface,
        ) {
            LiveStablePrefix {
                reading: proposal.reading.clone(),
                surface: base,
            }
        } else if let Some(p) = &prior
            && p.defer_rewrite(proposal, &base, stop)
        {
            p.visible.clone()
        } else if stop >= -3.9
            || (stop >= -4.1
                && proposal
                    .surface
                    .ends_with(['う', 'る', 'た', 'い', 'す', 'だ']))
            || proposal.surface.ends_with('、')
            || self.confirms_particle_boundary(proposal, &base, prior.as_ref())
            // A word that normally takes a particle can have a low stop
            // probability even when both decoders agree it is complete.
            || ((stop >= -8. || confirms_compound(proposal, &base, prior.as_ref()))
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
            } else if proposal.reading.len() - p.visible.reading.len() <= 10 * 3 {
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
        }
    }

    pub(super) fn sentence_display(&self) -> Option<String> {
        let sentence = self.sentence_preview.as_ref()?;
        let p = sentence.repaired.as_ref().unwrap_or(&sentence.visible);
        if self.romaji.pending() == "n"
            && let Some(base) = self.live_preview.as_ref()
            && let Some(repaired) = self.phonetic_repair(p, base)
        {
            return Some(repaired);
        }
        if let Some((lead, tail)) = self.speculative_tail(p)
            && let Some(suffix) = self.reading.strip_prefix(&p.reading)
        {
            return Some(format!("{lead}{tail}{suffix}{}", self.romaji.preview()));
        }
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
        let mut cache = Counts::new();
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

    #[test]
    fn subsequent_commas_keep_the_already_visible_clause() {
        let mut sentence = preview().sentence_preview.unwrap();
        sentence.visible.reading = "あした、あさ".into();
        sentence.visible.surface = "明日、朝".into();
        let tail = "よていをかくにんする";
        for (lead, expected) in [
            ("あした、あさに", "明日、朝に"),
            ("あした、あさ", "明日、朝"),
        ] {
            let reading = format!("{lead}、{tail}");
            assert_eq!(
                sentence.active_clause(&reading),
                Some((expected.into(), tail))
            );
        }
        assert_eq!(
            sentence.active_clause("あした、あさのよていをかくにんする"),
            Some(("明日".into(), "あさのよていをかくにんする"))
        );
        assert!(
            sentence
                .active_clause("きのう、あさのよていをかくにんする")
                .is_none()
        );
    }

    #[test]
    fn ending_deferral_keeps_the_visible_spelling() {
        let mut sentence = preview().sentence_preview.unwrap();
        sentence.visible.reading.push_str("とお");
        sentence.visible.surface.push_str("とお");
        assert_eq!(
            sentence
                .extend_ending("まんぞくいくしあがりとおも", "満足行く仕上がりとおも")
                .as_deref(),
            Some("満足いく仕上がりとおも")
        );
        assert!(
            sentence
                .extend_ending("しあがりとおも", "仕上がりとおも")
                .is_none()
        );
    }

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
            repaired: None,
            proposal: visible.clone(),
            visible,
        });
        engine
    }

    #[test]
    fn one_kana_must_not_swap_a_converted_word_and_append_an_ideograph() {
        let visible = LiveStablePrefix {
            reading: "やはりちゅうせい".into(),
            surface: "やはり中世".into(),
        };
        let mut p = SentencePreview {
            repaired: None,
            proposal: visible.clone(),
            visible,
        };
        let next = LiveStablePrefix {
            reading: "やはりちゅうせいか".into(),
            surface: "やはり中性化".into(),
        };
        assert!(p.defer_rewrite(&next, "", -4.));
        assert!(!p.defer_rewrite(&next, "", -1.));
        p.proposal = next;
        let confirmed = LiveStablePrefix {
            reading: "やはりちゅうせいかを".into(),
            surface: "やはり中性化を".into(),
        };
        assert!(!p.defer_rewrite(&confirmed, "", -4.));
    }

    #[test]
    fn a_phonetic_fallback_must_not_replace_a_supported_compound() {
        let visible = LiveStablePrefix {
            reading: "ちょさくけんはほっかい".into(),
            surface: "著作権は北海".into(),
        };
        let p = SentencePreview {
            repaired: None,
            proposal: visible.clone(),
            visible,
        };
        let next = LiveStablePrefix {
            reading: "ちょさくけんはほっかいど".into(),
            surface: "著作権はホッカイド".into(),
        };
        assert!(p.defer_rewrite(&next, "著作権は北海ど", -6.));
        assert!(!p.defer_rewrite(&next, "著作権はホッカイド", -6.));
    }

    #[test]
    fn resolving_a_word_with_okurigana_is_not_a_compound_expansion() {
        let visible = LiveStablePrefix {
            reading: "かれのきりふ".into(),
            surface: "彼の切封".into(),
        };
        let p = SentencePreview {
            repaired: None,
            proposal: visible.clone(),
            visible,
        };
        let next = LiveStablePrefix {
            reading: "かれのきりふだ".into(),
            surface: "彼の切り札".into(),
        };
        assert!(!p.defer_rewrite(&next, "", -4.));
    }

    #[test]
    fn weak_suffix_must_confirm_a_distant_rewrite() {
        let mut p = SentencePreview {
            repaired: None,
            visible: LiveStablePrefix {
                reading: "めにゅーはかいせんづくし".into(),
                surface: "メニューは海鮮づくし".into(),
            },
            proposal: LiveStablePrefix {
                reading: "めにゅーはかいせんづくしで".into(),
                surface: "メニューは海鮮づくしで".into(),
            },
        };
        let next = LiveStablePrefix {
            reading: "めにゅーはかいせんづくしでど".into(),
            surface: "メニューは回線づくしでど".into(),
        };
        assert!(p.defer_rewrite(&next, "", -5.));
        assert!(!p.defer_rewrite(&next, "", -1.));
        p.proposal.surface = "メニューは回線づくしで".into();
        assert!(!p.defer_rewrite(&next, "", -5.));
    }

    #[test]
    fn resolving_unconverted_kana_does_not_need_a_second_vote() {
        let visible = LiveStablePrefix {
            reading: "にほんごのにゅうりょく".into(),
            surface: "日本語のにゅうりょく".into(),
        };
        let p = SentencePreview {
            repaired: None,
            proposal: visible.clone(),
            visible,
        };
        let next = LiveStablePrefix {
            reading: "にほんごのにゅうりょくほうほう".into(),
            surface: "日本語の入力方法".into(),
        };
        assert!(!p.defer_rewrite(&next, "", -5.));
    }

    #[test]
    fn late_homophones_do_not_restyle_a_closed_formal_noun() {
        let visible = LiveStablePrefix {
            reading: "かえったときに".into(),
            surface: "帰ったときに".into(),
        };
        let p = SentencePreview {
            repaired: None,
            proposal: visible.clone(),
            visible,
        };
        let mut next = String::from("帰った時に渡す");
        p.keep_noun_spelling(&mut next);
        assert_eq!(next, "帰ったときに渡す");
        let mut time = String::from("帰った時刻");
        p.keep_noun_spelling(&mut time);
        assert_eq!(time, "帰った時刻");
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
