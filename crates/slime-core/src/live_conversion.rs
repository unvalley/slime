mod demonstrative;
pub(crate) use demonstrative::{
    complete as complete_demonstrative, completes_visible_noun, may_take_particle,
};
use slime_converter::{Conversion, Dictionary};

use crate::UserData;

/// Live conversion leaves readings shorter than this untouched.
pub(crate) const MINIMUM_READING_CHARACTERS: usize = 2;

/// The best lattice path must clearly beat the runner-up before live
/// conversion changes the text under the user's cursor. Dictionary costs are
/// approximately negative log probabilities scaled by 500, so this requires
/// roughly a 2.7:1 advantage. Explicit Space conversion remains unrestricted.
const MINIMUM_COST_MARGIN: i32 = 500;
const MAXIMUM_PREDICATE_READING_CHARACTERS: usize = 8;

/// Incomplete short paths are especially volatile while the next kana is
/// still arriving. Require a wider gap only for structurally suspicious
/// paths, rather than delaying every ordinary LIVE conversion.
const MINIMUM_INCOMPLETE_PATH_COST_MARGIN: i32 = 1_000;
const MINIMUM_PENDING_PREFIX_REWRITE_COST_MARGIN: i32 = 1_100;
const MINIMUM_RARE_KATAKANA_PATH_COST_MARGIN: i32 = 3_000;
const MINIMUM_SINGLE_IDEOGRAPH_COST_MARGIN: i32 = 2_000;
const MINIMUM_AMBIGUOUS_NUMERIC_UNIT_COST_MARGIN: i32 = 2_000;
const MAXIMUM_INCOMPLETE_KATAKANA_READING_CHARACTERS: usize = 4;
const MINIMUM_RARE_KATAKANA_ENTRY_COST: i32 = 5_000;
const MINIMUM_PREFIX_FRAGILE_KANJI_ENTRY_COST: i32 = 5_000;
const MAXIMUM_FRAGMENTED_READING_CHARACTERS: usize = 5;
const MAXIMUM_INCOMPLETE_PATH_READING_CHARACTERS: usize = 10;
const MINIMUM_UNMARKED_LONG_READING_CHARACTERS: usize = 24;
const MAXIMUM_TRAILING_FRAGMENT_READING_CHARACTERS: usize = 4;
const MAXIMUM_LOCAL_NUMERIC_READING_CHARACTERS: usize = 8;
const MINIMUM_PREVIOUS_PATH_CONTINUITY_CHARACTERS: usize = 8;
const MINIMUM_PREVIOUS_PATH_CONTINUITY_ADVANTAGE: usize = 4;
const MINIMUM_LITERAL_EXTENSION_CONTINUITY_ADVANTAGE: usize = 2;
const MAXIMUM_PREVIOUS_PATH_REWRITE_CHARACTERS: usize = 4;
const MINIMUM_CONTINUITY_LOCAL_COST_MARGIN: i32 = 1_000;

/// A close homophone before a plain topic `は` remains rankable until more
/// right-hand context arrives. Display confidence and stable-prefix confidence
/// are intentionally distinct: freezing the earlier phrase is harder to undo
/// than showing the current dictionary winner in marked text.
const MINIMUM_STABLE_TOPIC_COST_MARGIN: i32 = 1_000;
const MAXIMUM_UNSTABLE_TOPIC_READING_CHARACTERS: usize = 32;
const MAXIMUM_WORKER_TOPIC_REOPEN_CHARACTERS: usize = 64;
const WORKER_TOPIC_REOPEN_PATH_LIMIT: usize = 4;
const WORKER_STABLE_REPAIR_PATH_LIMIT: usize = 15;
const MAXIMUM_WORKER_STABLE_REPAIR_CHARACTERS: usize = 2;
const MAXIMUM_WORKER_STABLE_REPAIR_COST_GAP: i32 = 2_000;

/// Repeated explicit correction can personalize a sufficiently specific full
/// phrase, but only while the selected surface remains a near neighbor of the
/// dictionary best path. This keeps history from inventing a live candidate or
/// reviving a context-specific short-word selection globally.
pub(crate) const MINIMUM_PERSONALIZED_READING_CHARACTERS: usize = 5;
const PERSONALIZED_PATH_LIMIT: usize = 10;
const MAXIMUM_PERSONALIZED_COST_GAP: i32 = 2_500;
const LATTICE_FALLBACK_PATH_LIMIT: usize = 15;
const IMPLICIT_NUMERIC_CHALLENGER_PATH_LIMIT: usize = 10;

/// Live confidence compares visible surfaces, not internal lattice paths.
/// The common path starts with two, then expands when that sample is not
/// sufficient to establish a stable visible runner-up.
const INITIAL_PATH_LIMIT: usize = 2;
const EXPANDED_PATH_LIMIT: usize = 4;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Decision {
    Confident(Surface),
    StableExtension(Surface),
    LatticeFallback(Surface),
    ProtectedLiteral(String),
    Continuity(String),
    /// The dictionary winner is a complete but prefix-fragile short word.
    /// Keep it literal until delayed ranking runs, and remember that the next
    /// synchronous extension must not be treated as a stable boundary.
    DeferredFragile(String),
    Ambiguous(String, Option<AlignedPrefix>),
    Literal,
}

/// Byte boundaries of complete winning segments already visible in
/// the previous preview. Carry the offsets instead of rerunning Viterbi.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct AlignedPrefix {
    pub(crate) reading_end: usize,
    pub(crate) surface_end: usize,
    pub(crate) starts_with_month: bool,
}

fn ambiguous(best: &Conversion, previous: Option<&str>) -> Decision {
    let aligned = previous.and_then(|previous| {
        let mut reading_end = 0;
        let mut surface_end = 0;
        for segment in &best.segments {
            if !previous[surface_end..].starts_with(&segment.surface) {
                break;
            }
            reading_end += segment.reading.len();
            surface_end += segment.surface.len();
        }
        (surface_end > 0).then_some(AlignedPrefix {
            reading_end,
            surface_end,
            starts_with_month: best
                .segments
                .first()
                .is_some_and(|s| is_calendar_month(&s.reading, &s.surface)),
        })
    });
    Decision::Ambiguous(best.surface.clone(), aligned)
}

#[derive(Clone, Copy)]
pub(crate) struct PreferredSurfaces<'a> {
    pub(crate) recent: Option<&'a str>,
    pub(crate) contextual: Option<&'a str>,
    pub(crate) neural: Option<&'a str>,
}

impl<'a> PreferredSurfaces<'a> {
    fn resolve(self, user_data: &'a UserData, reading: &str, use_history: bool) -> Option<&'a str> {
        let learned =
            if use_history && reading.chars().count() >= MINIMUM_PERSONALIZED_READING_CHARACTERS {
                self.recent
                    .or_else(|| user_data.repeated_live_phrase_surface(reading))
            } else {
                None
            };
        learned.or(self.contextual).or(self.neural)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct DisplaySurfaces<'a> {
    pub(crate) previous: Option<&'a str>,
    pub(crate) previous_is_continuity_checkpoint: bool,
    pub(crate) stable: Option<&'a str>,
    pub(crate) marked_prefix: Option<&'a str>,
    pub(crate) protected_pending_prefix: Option<&'a str>,
}

impl DisplaySurfaces<'_> {
    fn has_no_prefix(self) -> bool {
        self.stable.is_none()
            && self.marked_prefix.is_none()
            && self.protected_pending_prefix.is_none()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Surface {
    pub(crate) text: String,
    pub(crate) ends_bunsetsu: bool,
    pub(crate) prefix_fragile: bool,
}

impl Surface {
    fn from_conversion(conversion: &Conversion) -> Self {
        Self {
            text: conversion.surface.clone(),
            ends_bunsetsu: conversion_ends_bunsetsu(conversion),
            prefix_fragile: conversion_is_prefix_fragile_exact_word(conversion),
        }
    }

    fn from_dictionary_winner(
        conversion: &Conversion,
        runner_up: Option<&Conversion>,
        marked_prefix_surface: Option<&str>,
    ) -> Self {
        let close_runner_changes_topic = conversion
            .segments
            .iter()
            .map(|segment| segment.reading.chars().count())
            .sum::<usize>()
            <= MAXIMUM_UNSTABLE_TOPIC_READING_CHARACTERS
            && runner_up.is_some_and(|runner_up| {
                let Some((reading_end, winner_prefix)) =
                    plain_topic_prefix(conversion, marked_prefix_surface)
                else {
                    return false;
                };
                surface_prefix_at_reading_end(runner_up, reading_end)
                    .is_none_or(|runner_prefix| runner_prefix != winner_prefix)
            });
        let required_margin = if close_runner_changes_topic {
            MINIMUM_STABLE_TOPIC_COST_MARGIN
        } else {
            MINIMUM_COST_MARGIN
        };
        let has_stable_margin = runner_up.is_none_or(|runner_up| {
            runner_up.cost.saturating_sub(conversion.cost) >= required_margin
        });
        Self {
            text: conversion.surface.clone(),
            ends_bunsetsu: conversion_ends_bunsetsu(conversion) && has_stable_margin,
            prefix_fragile: conversion_is_prefix_fragile_exact_word(conversion),
        }
    }
}

fn conversion_is_prefix_fragile_exact_word(conversion: &Conversion) -> bool {
    let [segment] = conversion.segments.as_slice() else {
        return false;
    };
    segment.reading != segment.surface
        && segment.surface.chars().all(is_kanji)
        && ((segment.surface.chars().count() == 1 && segment.reading.chars().count() <= 2)
            || segment.cost >= MINIMUM_PREFIX_FRAGILE_KANJI_ENTRY_COST)
}

fn plain_topic_prefix(
    conversion: &Conversion,
    marked_prefix_surface: Option<&str>,
) -> Option<(usize, String)> {
    let mut reading_end = 0;
    let mut surface = String::new();
    for (index, segment) in conversion.segments.iter().enumerate() {
        reading_end += segment.reading.len();
        surface.push_str(&segment.surface);
        if segment.reading != "は" || segment.surface != "は" {
            continue;
        }
        let follows_compound_ni = if index == 0 {
            marked_prefix_surface.is_some_and(|prefix| prefix.ends_with('に'))
        } else {
            conversion.segments[index - 1].reading == "に"
        };
        if !follows_compound_ni {
            return Some((reading_end, surface));
        }
    }
    None
}

fn surface_prefix_at_reading_end(conversion: &Conversion, expected_end: usize) -> Option<String> {
    let mut reading_end = 0;
    let mut surface = String::new();
    for segment in &conversion.segments {
        reading_end += segment.reading.len();
        surface.push_str(&segment.surface);
        if reading_end == expected_end {
            return Some(surface);
        }
        if reading_end > expected_end {
            return None;
        }
    }
    None
}

/// Recovers the surface that an exact full-reading path assigns to a reading
/// boundary. LIVE punctuation checkpoints use this to follow a confident
/// correction without forgetting where the completed clause ends.
pub(crate) fn surface_prefix_at_reading_boundary(
    dictionary: &Dictionary,
    reading: &str,
    surface: &str,
    boundary_reading: &str,
) -> Option<String> {
    if !reading.starts_with(boundary_reading) {
        return None;
    }
    // The surface under test is nearly always the best path, which the key
    // has usually searched already. Otherwise ask the lattice for that exact
    // surface instead of hoping a wide search over a long reading lists it.
    dictionary
        .convert_n_best(reading, INITIAL_PATH_LIMIT)
        .into_iter()
        .find(|conversion| conversion.surface == surface)
        .or_else(|| exact_surface_path(dictionary, reading, surface))
        .and_then(|conversion| surface_prefix_at_reading_end(&conversion, boundary_reading.len()))
}

/// Cheapest lattice path that spells exactly `surface`.
fn exact_surface_path(dictionary: &Dictionary, reading: &str, surface: &str) -> Option<Conversion> {
    dictionary
        .convert_n_best_with_surface_prefix(reading, surface, 1)
        .into_iter()
        .find(|conversion| conversion.surface == surface)
}

/// Finds `surface` among the wide fallback paths, no further than the
/// personalized cost gap from `best_cost`.
///
/// The wide search dominates the key path on a long reading and usually
/// finds nothing. The cheapest path that spells the surface is far cheaper
/// to get, and when it is missing or already too costly the wide search
/// cannot hold an acceptable one. The rank bound of the wide search stays:
/// a literal tail far down the ranking is not worth displaying.
fn lattice_fallback_path(
    dictionary: &Dictionary,
    reading: &str,
    surface: &str,
    best_cost: i32,
) -> Option<Conversion> {
    let within_gap = |conversion: &Conversion| {
        conversion.cost.saturating_sub(best_cost) <= MAXIMUM_PERSONALIZED_COST_GAP
    };
    exact_surface_path(dictionary, reading, surface).filter(within_gap)?;
    dictionary
        .convert_n_best(reading, LATTICE_FALLBACK_PATH_LIMIT)
        .into_iter()
        .find(|conversion| conversion.surface == surface && within_gap(conversion))
}

/// Reports whether a displayed stable prefix still has a close dictionary
/// alternative at a plain topic boundary. This wider check is reserved for
/// the delayed worker; per-key LIVE confidence keeps its smaller path bound.
pub(crate) fn stable_prefix_has_close_topic_challenger(
    dictionary: &Dictionary,
    reading: &str,
    displayed_surface: &str,
) -> bool {
    if reading.chars().count() > MAXIMUM_WORKER_TOPIC_REOPEN_CHARACTERS {
        return false;
    }
    let conversions = dictionary.convert_n_best(reading, WORKER_TOPIC_REOPEN_PATH_LIMIT);
    let Some(winner) = conversions
        .iter()
        .find(|conversion| conversion.surface == displayed_surface)
    else {
        return false;
    };
    let Some((reading_end, winner_prefix)) = plain_topic_prefix(winner, None) else {
        return false;
    };
    conversions.iter().any(|candidate| {
        candidate.surface != winner.surface
            && candidate.cost.saturating_sub(winner.cost) < MINIMUM_STABLE_TOPIC_COST_MARGIN
            && surface_prefix_at_reading_end(candidate, reading_end)
                .is_none_or(|candidate_prefix| candidate_prefix != winner_prefix)
    })
}

/// Reports whether a full-reading lattice path can make a small correction
/// inside the stable prefix while preserving the current right-hand target
/// byte-for-byte. Unlike broad full-sentence reopening, this cannot trade a
/// stable-prefix repair for a new suffix rewrite.
pub(crate) fn stable_prefix_has_bounded_surface_challenger(
    dictionary: &Dictionary,
    reading: &str,
    displayed_surface: &str,
    stable_surface: &str,
    target_reading: &str,
    target_surface: &str,
    target_left_context: &str,
) -> bool {
    if reading.chars().count() > MAXIMUM_WORKER_TOPIC_REOPEN_CHARACTERS
        || contains_decimal_digit(target_surface)
    {
        return false;
    }
    let conversion_paths = dictionary.convert_n_best(reading, WORKER_STABLE_REPAIR_PATH_LIMIT);
    let Some(best_cost) = conversion_paths.first().map(|candidate| candidate.cost) else {
        return false;
    };
    let converted_literal_targets: Vec<_> = if target_surface == target_reading {
        let candidates = if target_left_context.is_empty() {
            dictionary.candidates_with_limit(target_reading, WORKER_STABLE_REPAIR_PATH_LIMIT)
        } else {
            dictionary.candidates_with_context_limit(
                target_reading,
                target_left_context,
                WORKER_STABLE_REPAIR_PATH_LIMIT,
            )
        };
        candidates
            .into_iter()
            .filter(|candidate| candidate.surface != target_surface)
            .map(|candidate| candidate.surface)
            .collect()
    } else {
        Vec::new()
    };
    let shifted_boundary_targets = shifted_boundary_target_surfaces(
        dictionary,
        reading,
        stable_surface,
        target_reading,
        target_left_context,
    );
    conversion_paths.iter().any(|candidate| {
        candidate.surface != displayed_surface
            && candidate.cost.saturating_sub(best_cost) < MAXIMUM_WORKER_STABLE_REPAIR_COST_GAP
            && (candidate
                .surface
                .strip_suffix(target_surface)
                .is_some_and(|candidate_prefix| {
                    bounded_surface_difference(stable_surface, candidate_prefix)
                        || single_segment_kanji_surface_difference(
                            &conversion_paths,
                            displayed_surface,
                            &candidate.surface,
                        )
                })
                || converted_literal_targets.iter().any(|converted_target| {
                    candidate
                        .surface
                        .strip_suffix(converted_target)
                        .is_some_and(|candidate_prefix| {
                            bounded_surface_difference(stable_surface, candidate_prefix)
                        })
                })
                || shifted_boundary_targets.as_ref().is_some_and(
                    |(shortened_stable_surface, targets)| {
                        candidate
                            .surface
                            .strip_prefix(shortened_stable_surface)
                            .is_some_and(|candidate_target| {
                                targets.iter().any(|target| target == candidate_target)
                            })
                    },
                ))
    })
}

fn shifted_boundary_target_surfaces(
    dictionary: &Dictionary,
    reading: &str,
    stable_surface: &str,
    target_reading: &str,
    target_left_context: &str,
) -> Option<(String, Vec<String>)> {
    let stable_reading = reading.strip_suffix(target_reading)?;
    let (_, shifted_reading) = stable_reading.char_indices().next_back()?;
    let (surface_boundary, shifted_surface) = stable_surface.char_indices().next_back()?;
    // Only `に` is opened by this additional worker scope. Other particles may
    // still be repaired after an independently justified full-reading reopen,
    // but using them to create that scope destabilizes unrelated coordination
    // and connective boundaries.
    if shifted_reading != shifted_surface || shifted_reading != 'に' {
        return None;
    }
    let shortened_stable_surface = stable_surface[..surface_boundary].to_owned();
    let external_left_context = target_left_context.strip_suffix(stable_surface)?;
    let mut widened_left_context = external_left_context.to_owned();
    widened_left_context.push_str(&shortened_stable_surface);
    let mut widened_reading = String::with_capacity(
        shifted_reading
            .len_utf8()
            .saturating_add(target_reading.len()),
    );
    widened_reading.push(shifted_reading);
    widened_reading.push_str(target_reading);
    let candidates = if widened_left_context.is_empty() {
        dictionary.candidates_with_limit(&widened_reading, WORKER_STABLE_REPAIR_PATH_LIMIT)
    } else {
        dictionary.candidates_with_context_limit(
            &widened_reading,
            &widened_left_context,
            WORKER_STABLE_REPAIR_PATH_LIMIT,
        )
    };
    let targets = candidates
        .into_iter()
        .filter(|candidate| {
            !candidate.surface.starts_with(shifted_surface)
                && starts_with_nominal_compound(candidate.surface.as_str())
        })
        .map(|candidate| candidate.surface)
        .collect();
    Some((shortened_stable_surface, targets))
}

fn starts_with_nominal_compound(surface: &str) -> bool {
    let mut characters = surface.chars();
    if !characters.next().is_some_and(is_kanji) || !characters.next().is_some_and(is_kanji) {
        return false;
    }
    characters
        .find(|character| !is_kanji(*character))
        .is_none_or(|character| {
            matches!(
                character,
                'は' | 'が' | 'や' | 'を' | 'に' | 'へ' | 'と' | 'で' | 'も' | 'の' | '、' | '。'
            )
        })
}

pub(crate) fn bounded_surface_difference(current: &str, candidate: &str) -> bool {
    let mut current = current.chars();
    let mut candidate = candidate.chars();
    let mut differences = 0;
    loop {
        match (current.next(), candidate.next()) {
            (Some(left), Some(right)) => {
                if left != right && !(is_kanji(left) && is_kanji(right)) {
                    return false;
                }
                differences += usize::from(left != right);
                if differences > MAXIMUM_WORKER_STABLE_REPAIR_CHARACTERS {
                    return false;
                }
            }
            (None, None) => return differences > 0,
            _ => return false,
        }
    }
}

pub(crate) fn bounded_kanji_run_length_difference(current: &str, candidate: &str) -> bool {
    let current: Vec<_> = current.chars().collect();
    let candidate: Vec<_> = candidate.chars().collect();
    let common_prefix = current
        .iter()
        .zip(&candidate)
        .take_while(|(left, right)| left == right)
        .count();
    let maximum_suffix = current
        .len()
        .saturating_sub(common_prefix)
        .min(candidate.len().saturating_sub(common_prefix));
    let common_suffix = current
        .iter()
        .rev()
        .zip(candidate.iter().rev())
        .take(maximum_suffix)
        .take_while(|(left, right)| left == right)
        .count();
    let current_difference = &current[common_prefix..current.len().saturating_sub(common_suffix)];
    let candidate_difference =
        &candidate[common_prefix..candidate.len().saturating_sub(common_suffix)];
    !current_difference.is_empty()
        && !candidate_difference.is_empty()
        && current_difference.len() <= MAXIMUM_WORKER_STABLE_REPAIR_CHARACTERS
        && candidate_difference.len() <= MAXIMUM_WORKER_STABLE_REPAIR_CHARACTERS
        && current_difference.iter().copied().all(is_kanji)
        && candidate_difference.iter().copied().all(is_kanji)
}

pub(crate) fn single_segment_kanji_surface_difference(
    conversions: &[Conversion],
    current_surface: &str,
    candidate_surface: &str,
) -> bool {
    single_segment_surface_difference(conversions, current_surface, candidate_surface, |a, b| {
        a.chars().all(is_kanji) && b.chars().all(is_kanji)
    })
}

pub(crate) fn bounded_inflected_surface_difference(current: &str, candidate: &str) -> bool {
    let mut current = current.chars();
    let mut candidate = candidate.chars();
    let mut differences = 0;
    let mut converts_kana = false;
    loop {
        match (current.next(), candidate.next()) {
            (Some(left), Some(right)) if left != right => {
                if !is_kanji(right) || !(is_kanji(left) || matches!(left, 'ぁ'..='ゖ')) {
                    return false;
                }
                differences += 1;
                converts_kana |= matches!(left, 'ぁ'..='ゖ');
                if differences > MAXIMUM_WORKER_STABLE_REPAIR_CHARACTERS {
                    return false;
                }
            }
            (Some(_), Some(_)) => {}
            (None, None) => return converts_kana,
            _ => return false,
        }
    }
}

pub(crate) fn single_segment_inflected_surface_difference(
    conversions: &[Conversion],
    current_surface: &str,
    candidate_surface: &str,
) -> bool {
    single_segment_surface_difference(conversions, current_surface, candidate_surface, |a, b| {
        let mut characters = a.chars();
        characters.next().is_some_and(is_kanji)
            && characters.next().is_some_and(|c| matches!(c, 'ぁ'..='ゖ'))
            && characters.next().is_none()
            && b.chars().count() == 2
            && b.chars().all(is_kanji)
    })
}

// A larger stable-prefix correction must still preserve every kana and be
// limited to two independently aligned dictionary words.
pub(crate) fn bounded_two_word_kanji_difference(current: &str, candidate: &str) -> bool {
    let mut current = current.chars();
    let mut candidate = candidate.chars();
    let mut differences = 0;
    loop {
        match (current.next(), candidate.next()) {
            (Some(a), Some(b)) if a != b => {
                if !is_kanji(a) || !is_kanji(b) {
                    return false;
                }
                differences += 1;
                if differences > 4 {
                    return false;
                }
            }
            (Some(_), Some(_)) => {}
            (None, None) => return differences >= 3,
            _ => return false,
        }
    }
}

pub(crate) fn two_word_kanji_surface_difference(
    conversions: &[Conversion],
    current_surface: &str,
    candidate_surface: &str,
) -> bool {
    let Some(current) = conversions.iter().find(|c| c.surface == current_surface) else {
        return false;
    };
    let Some(candidate) = conversions.iter().find(|c| c.surface == candidate_surface) else {
        return false;
    };
    if current.segments.len() != candidate.segments.len() {
        return false;
    }
    let mut differences = 0;
    for (a, b) in current.segments.iter().zip(&candidate.segments) {
        if a.reading != b.reading {
            return false;
        }
        if a.surface == b.surface {
            continue;
        }
        if !a.surface.chars().all(is_kanji)
            || !b.surface.chars().all(is_kanji)
            || !bounded_surface_difference(&a.surface, &b.surface)
        {
            return false;
        }
        differences += 1;
        if differences > 2 {
            return false;
        }
    }
    differences == 2
}

fn single_segment_surface_difference(
    conversions: &[Conversion],
    current_surface: &str,
    candidate_surface: &str,
    accepts_difference: impl Fn(&str, &str) -> bool,
) -> bool {
    let Some(current) = conversions
        .iter()
        .find(|conversion| conversion.surface == current_surface)
    else {
        return false;
    };
    let Some(candidate) = conversions
        .iter()
        .find(|conversion| conversion.surface == candidate_surface)
    else {
        return false;
    };
    if current.segments.len() != candidate.segments.len() {
        return false;
    }
    let mut differences = 0;
    for (current, candidate) in current.segments.iter().zip(&candidate.segments) {
        if current.reading != candidate.reading {
            return false;
        }
        if current.surface == candidate.surface {
            continue;
        }
        if !accepts_difference(&current.surface, &candidate.surface) {
            return false;
        }
        differences += 1;
        if differences > 1 {
            return false;
        }
    }
    differences == 1
}

// The snapshot bounds character changes first. This check additionally requires
// one changed dictionary word on each side of the existing scope boundary.
pub(crate) fn two_scope_kanji_surface_difference(
    conversions: &[Conversion],
    current_surface: &str,
    candidate_surface: &str,
    prefix_reading: &str,
    prefix_surface: &str,
) -> bool {
    let Some(current) = conversions.iter().find(|c| c.surface == current_surface) else {
        return false;
    };
    let Some(candidate) = conversions.iter().find(|c| c.surface == candidate_surface) else {
        return false;
    };
    if current.segments.len() != candidate.segments.len() {
        return false;
    }
    let mut reading_bytes = 0;
    let mut surface_bytes = 0;
    let mut crossed_boundary = false;
    let mut differences = [0_u8; 2];
    for (current, candidate) in current.segments.iter().zip(&candidate.segments) {
        if current.reading != candidate.reading {
            return false;
        }
        reading_bytes += current.reading.len();
        surface_bytes += current.surface.len();
        if !crossed_boundary && reading_bytes > prefix_reading.len() {
            return false;
        }
        if current.surface != candidate.surface {
            if !current.surface.chars().all(is_kanji) || !candidate.surface.chars().all(is_kanji) {
                return false;
            }
            let scope = usize::from(crossed_boundary);
            differences[scope] += 1;
            if differences[scope] > 1 {
                return false;
            }
        }
        if reading_bytes == prefix_reading.len() {
            if surface_bytes != prefix_surface.len() {
                return false;
            }
            crossed_boundary = true;
        }
    }
    crossed_boundary && differences == [1, 1]
}

fn is_kanji(character: char) -> bool {
    matches!(character, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}')
}

/// Restore the case particle's connection cost for a short predicate
/// after a sealed bunsetsu. Exclude unfinished stems (e.g. 書い in
/// をかいせつ) and require both paths to respect the display boundary.
fn case_particle_predicate(
    dictionary: &Dictionary,
    reading: &str,
    marked_prefix: &str,
) -> Option<Decision> {
    let particle = marked_prefix.chars().next_back()?;
    if !matches!(particle, 'を' | 'に' | 'へ')
        || reading.chars().count() > MAXIMUM_PREDICATE_READING_CHARACTERS
        || !(reading.ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
            || reading.starts_with("つとめ")
            || reading.ends_with("たい")
            || reading.ends_with("ました"))
    {
        return None;
    }
    let joined = format!("{particle}{reading}");
    let edge = &joined[..particle.len_utf8()];
    let paths = dictionary.convert_n_best_with_surface_prefix(&joined, edge, INITIAL_PATH_LIMIT);
    let [best, other] = paths.as_slice() else {
        return None;
    };
    if !paths.iter().all(|path| {
        path.segments
            .first()
            .is_some_and(|segment| segment.reading == edge && segment.surface == edge)
    }) {
        return None;
    }
    let target = best.surface.strip_prefix(edge)?;
    if !target.starts_with(is_kanji)
        || !target.ends_with(crate::is_hiragana_or_mark)
        || contains_decimal_digit(target)
        || other.cost.saturating_sub(best.cost) < MINIMUM_COST_MARGIN
    {
        return None;
    }
    Some(Decision::Confident(Surface {
        text: target.to_owned(),
        ends_bunsetsu: false,
        prefix_fragile: false,
    }))
}

fn dictionary_override(reading: &str, surface: &str, stable: Option<&str>) -> Decision {
    if surface == reading {
        return Decision::Literal;
    }
    let candidate = Surface {
        text: surface.to_owned(),
        ends_bunsetsu: false,
        prefix_fragile: false,
    };
    if stable == Some(surface) {
        Decision::StableExtension(candidate)
    } else {
        Decision::Confident(candidate)
    }
}

/// A kana-only dictionary phrase can outrank the already displayed
/// spelling on its final key (よろしくお願いします). Require a close,
/// exact runner-up before retaining the converted version.
fn literal_winner(
    reading: &str,
    stable: Option<&str>,
    best: &Conversion,
    runner_up: Option<&Conversion>,
) -> Decision {
    if let Some(path) = runner_up
        && stable == Some(path.surface.as_str())
        && path.surface != reading
        && reading.chars().count() >= MINIMUM_PERSONALIZED_READING_CHARACTERS
        && !contains_decimal_digit(&path.surface)
        && path.cost.saturating_sub(best.cost) <= MAXIMUM_PERSONALIZED_COST_GAP
    {
        return Decision::StableExtension(Surface::from_conversion(path));
    }
    Decision::Literal
}

/// One mora followed by ん is often the start of a longer word.
/// Count contracted sounds (しゅ, きょ, etc.) as one unit.
pub(crate) fn short_nasal(reading: &str) -> bool {
    reading.strip_suffix('ん').is_some_and(single_mora)
}

pub(super) fn joins_previous_kana(c: char) -> bool {
    matches!(
        c,
        'ゃ' | 'ゅ' | 'ょ' | 'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'ゎ'
    )
}

pub(crate) fn single_mora(reading: &str) -> bool {
    let mut chars = reading.chars();
    chars
        .next()
        .is_some_and(|c| crate::is_hiragana(c) && c != 'ん')
        && chars.next().is_none_or(joins_previous_kana)
        && chars.next().is_none()
}

/// A standalone kanji after a particle is just as provisional in the
/// middle of a sentence. Keep the converted prefix, including punctuation.
pub(crate) fn nasal_tail<'a>(reading: &'a str, surface: &'a str) -> Option<(&'a str, &'a str)> {
    let mut chars = reading.strip_suffix('ん')?.char_indices().rev();
    let (mut index, last) = chars.next()?;
    if joins_previous_kana(last) {
        index = chars.next()?.0;
    }
    let (before, tail) = reading.split_at(index);
    let prefix = surface.strip_suffix(is_kanji)?;
    let boundary = before.chars().next_back()?;
    (short_nasal(tail)
        && (crate::is_live_boundary_particle_character(boundary)
            || matches!(boundary, '、' | '。' | '！' | '？'))
        && prefix.ends_with(boundary))
    .then_some((prefix, tail))
}

// The sentence model and delayed ranking must respect the same
// provisional boundaries as the immediate dictionary pass.
pub(crate) fn breaks_boundary(
    dictionary: &Dictionary,
    reading: &str,
    shown: &str,
    proposed: &str,
) -> bool {
    if reading.ends_with(joins_previous_kana)
        && let Some((start, _)) = reading.char_indices().rev().nth(2)
        && let Some(prefix) = shown.strip_suffix(&reading[start..])
        && prefix.ends_with(crate::is_live_boundary_particle_character)
        && let Some(pair) = proposed.strip_prefix(prefix)
        && pair.chars().count() == 2
        && pair.chars().all(is_kanji)
        && dictionary.has_word_completion(&reading[start..])
        && !dictionary.has_exact_entry(&reading[start..], pair)
    {
        return true;
    }
    demonstrative::breaks_boundary(dictionary, reading, shown, proposed)
}

// Two single-mora kanji are very weak evidence when the last kana only
// just joined the preceding one (さぎょ → 差魚). Preserve the earlier
// phrase and wait for the compound instead of flashing both fragments.
fn unfinished_compound(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    previous: Option<&str>,
) -> Option<Decision> {
    let last = reading.chars().next_back()?;
    if !joins_previous_kana(last) {
        return None;
    }
    let [.., a, b] = best.segments.as_slice() else {
        return None;
    };
    if ![a, b].iter().all(|s| {
        single_mora(&s.reading) && s.surface.chars().count() == 1 && s.surface.ends_with(is_kanji)
    }) {
        return None;
    }
    let start = reading
        .len()
        .checked_sub(a.reading.len() + b.reading.len())?;
    let tail = &reading[start..];
    let prefix = best
        .surface
        .strip_suffix(&b.surface)?
        .strip_suffix(&a.surface)?;
    if !prefix.ends_with(crate::is_live_boundary_particle_character)
        || previous.is_some_and(|s| !s.starts_with(prefix))
        || !dictionary.has_word_completion(tail)
    {
        return None;
    }
    Some(Decision::ProtectedLiteral(format!("{prefix}{tail}")))
}

pub(crate) fn decide(
    dictionary: &Dictionary,
    user_data: &UserData,
    reading: &str,
    use_history: bool,
    defer_fragile_exact_words: bool,
    preferred: PreferredSurfaces<'_>,
    display: DisplaySurfaces<'_>,
) -> Decision {
    if let Some(surface) = user_data.exact_dictionary_surfaces(reading).next() {
        return dictionary_override(reading, surface, display.stable);
    }

    let preferred_surface = preferred.resolve(user_data, reading, use_history);
    if let Some(prefix) = display.marked_prefix
        && preferred_surface.is_none()
        && let Some(predicate) = case_particle_predicate(dictionary, reading, prefix)
    {
        return predicate;
    }
    let conversions = dictionary.convert_n_best(reading, INITIAL_PATH_LIMIT);
    let Some(best) = conversions.first() else {
        return Decision::Literal;
    };
    if preferred_surface.is_none()
        && let Some(decision) =
            demonstrative::decide(dictionary, reading, &conversions, display.previous)
                .or_else(|| unfinished_compound(dictionary, reading, best, display.previous))
    {
        return decision;
    }
    if best.surface == reading && preferred.contextual.is_none() {
        if dictionary.is_kana_greeting(reading) {
            return Decision::ProtectedLiteral(reading.to_owned());
        }
        return literal_winner(reading, display.stable, best, conversions.get(1));
    }

    let initial_runner_up = conversions
        .iter()
        .find(|conversion| conversion.surface != best.surface);
    let ambiguous_implicit_numeric = !contains_decimal_digit(reading)
        && contains_decimal_digit(&best.surface)
        && implicit_numeric_cost_margin(best) > MINIMUM_COST_MARGIN;
    let long_unmarked_implicit_numeric = !contains_decimal_digit(reading)
        && contains_decimal_digit(&best.surface)
        && display
            .previous
            .is_none_or(|surface| !contains_decimal_digit(surface))
        && reading.chars().count() >= MINIMUM_UNMARKED_LONG_READING_CHARACTERS
        && display.has_no_prefix();
    let expanded_limit = if ambiguous_implicit_numeric {
        IMPLICIT_NUMERIC_CHALLENGER_PATH_LIMIT
    } else if preferred_surface.is_some() {
        PERSONALIZED_PATH_LIMIT
    } else {
        EXPANDED_PATH_LIMIT
    };
    let expanded =
        (initial_runner_up.is_none() || preferred_surface.is_some() || ambiguous_implicit_numeric)
            .then(|| dictionary.convert_n_best(reading, expanded_limit));
    let ranked = expanded.as_ref().unwrap_or(&conversions);
    let runner_up = ranked
        .iter()
        .find(|conversion| conversion.surface != best.surface);
    if let Some(preferred) = preferred_surface.and_then(|surface| {
        ranked.iter().find(|conversion| {
            conversion.surface == surface
                && conversion.cost.saturating_sub(best.cost) <= MAXIMUM_PERSONALIZED_COST_GAP
        })
    }) {
        return Decision::Confident(Surface::from_conversion(preferred));
    }
    if best.surface == reading {
        return Decision::Literal;
    }
    if incomplete_adverb(dictionary, reading, best) {
        return Decision::ProtectedLiteral(reading.to_owned());
    }
    if let Some(candidate) = continued_heading(dictionary, reading, best, display.previous) {
        return Decision::ProtectedLiteral(candidate);
    }
    if let Some(candidate) = continued_month(dictionary, reading, best, display.previous) {
        return Decision::Continuity(candidate);
    }
    if !implicit_numeric_surface_is_supported(best, ranked, reading, display.marked_prefix) {
        return rejected_implicit_numeric_decision(display.stable, reading);
    }
    if long_unmarked_implicit_numeric
        && implicit_numeric_phrase_has_close_local_challenger(dictionary, best)
    {
        return ambiguous(best, display.previous);
    }
    if display.has_no_prefix() && trailing_fragment_has_close_local_challenger(dictionary, best) {
        return ambiguous(best, display.previous);
    }
    decide_ranked_surface(
        dictionary,
        reading,
        ranked,
        best,
        runner_up,
        display,
        defer_fragile_exact_words,
    )
}

/// An isolated small kana cannot start a new word. Keep the syllable
/// together instead of showing parses like 便器ょ. A costly single
/// ideograph at the same edge (入呂 for にゅうりょ) is similarly fragile.
fn unfinished_kana_tail(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    stable: Option<&str>,
) -> Option<String> {
    let last = best.segments.last()?;
    // A calendar expression may outrank its kanji spelling by exactly
    // the display margin even when the following word is incomplete.
    // Check just the one-kana tail before displaying e.g. 4月の良.
    if last.reading.chars().count() == 1
        && last.surface.starts_with(is_kanji)
        && let Some(stable) = stable
        && let Some(stem) = stable.strip_suffix(&last.reading)
        && stem.ends_with("月の")
        && best.surface.strip_suffix(&last.surface) == Some(stem)
        && dictionary
            .convert_n_best(&last.reading, 1)
            .first()
            .is_some_and(|local| local.surface == last.reading)
    {
        return Some(stable.to_owned());
    }
    // Keep a lone phonetic katakana after a kanji word literal. A
    // following kana can still complete a compound (入力法ほ → 入力方法).
    if last.reading.chars().count() == 1
        && last.surface.chars().count() == 1
        && last.surface.starts_with(is_katakana_letter)
        && let Some(stable) = stable
        && let Some(stem) = stable.strip_suffix(&last.reading)
        && stem.ends_with(is_kanji)
        && best.surface.strip_suffix(&last.surface) == Some(stem)
    {
        return Some(stable.to_owned());
    }
    if reading.ends_with(['ゃ', 'ゅ', 'ょ'])
        && reading.chars().count() <= MAXIMUM_INCOMPLETE_PATH_READING_CHARACTERS
    {
        if last.reading.chars().count() == 1 && last.surface == last.reading {
            let stem = best.segments.iter().rev().nth(1)?;
            if stem.surface == stem.reading {
                return None;
            }
            let prior = best
                .surface
                .strip_suffix(&last.surface)?
                .strip_suffix(&stem.surface)?;
            return Some(format!("{prior}{}{}", stem.reading, last.reading));
        }
        if last.reading.chars().count() == 2
            && last.surface.chars().count() == 1
            && last.cost >= MINIMUM_PREFIX_FRAGILE_KANJI_ENTRY_COST
            && last.surface.starts_with(is_kanji)
        {
            let prior = best.surface.strip_suffix(&last.surface)?;
            if !prior.is_empty() {
                return Some(crate::joined_live_surface(prior, &last.reading));
            }
        }
    }
    let stable = stable?;
    if (reading.ends_with("ていま") || reading.ends_with("でいま") || reading.ends_with("しま"))
        && matches!(last.reading.as_str(), "しま" | "いま")
        && last.surface.starts_with(is_kanji)
        && let Some(prefix) = best.surface.strip_suffix(&last.surface)
        && stable.strip_suffix(&last.reading) == Some(prefix)
        && !contains_decimal_digit(stable)
        && stable != reading
    {
        return Some(stable.to_owned());
    }
    None
}

/// The final す can make an entire phrase in kana cheaper than the
/// already displayed spelling. Check that spelling directly instead of
/// widening the full search for every key.
fn continued_polite_phrase(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    display: DisplaySurfaces<'_>,
) -> Option<Surface> {
    let previous = display.previous?;
    let last = best.segments.last()?;
    if !reading.ends_with("ます")
        || !previous.ends_with('ま')
        || last.surface != last.reading
        || last.reading.chars().count() < MINIMUM_PERSONALIZED_READING_CHARACTERS
        || best.surface.starts_with(previous)
        || contains_decimal_digit(previous)
    {
        return None;
    }
    let candidate = crate::joined_live_surface(previous, "す");
    let path = exact_surface_path(dictionary, reading, &candidate)?;
    (path.cost.saturating_sub(best.cost) <= MAXIMUM_PERSONALIZED_COST_GAP)
        .then(|| Surface::from_conversion(&path))
}

/// Distinguish a close kana spelling from competing kanji meanings.
/// Require matching segmentation, one kana-only alternative, and a
/// completed predicate. Never lower the bar for 晴れます vs 腫れます.
fn predicate_has_literal_alternative(best: &Conversion, other: &Conversion) -> bool {
    if other.cost.saturating_sub(best.cost) < MINIMUM_COST_MARGIN / 2
        || best.segments.len() != other.segments.len()
        || contains_decimal_digit(&best.surface)
    {
        return false;
    }
    let mut differences = best
        .segments
        .iter()
        .zip(&other.segments)
        .enumerate()
        .filter(|(_, (a, b))| a.surface != b.surface || a.reading != b.reading);
    let Some((index, (word, literal))) = differences.next() else {
        return false;
    };
    if differences.next().is_some()
        || word.reading != literal.reading
        || literal.reading != literal.surface
        || !word.surface.contains(is_kanji)
        || word.reading.chars().count() < 3
    {
        return false;
    }
    let tail = &best.segments[index + 1..];
    match tail {
        [ending] if ending.surface == "ます" => word.surface.ends_with(crate::is_hiragana),
        [stem, end] if stem.surface == "まし" && end.surface == "た" => {
            word.surface.ends_with(crate::is_hiragana)
        }
        [object, verb, ..] if object.surface == "を" => {
            verb.surface.starts_with(is_kanji)
                && verb.surface.ends_with(crate::is_hiragana)
                && (best.surface.ends_with("ます")
                    || best.surface.ends_with("ました")
                    || best.surface.ends_with('る'))
        }
        _ => false,
    }
}

/// An ambiguous noun suffix can make a different homophone win for just
/// one key (変換せ → 返還性 → 変換精度). Require both paths to have
/// the same suffix and a complete alternative spelling of the prior stem.
fn continuing_noun_stem<'a>(
    best: &Conversion,
    other: &'a Conversion,
    previous: &str,
) -> Option<&'a str> {
    let [stem, suffix] = other.segments.as_slice() else {
        return None;
    };
    let [winner, ending] = best.segments.as_slice() else {
        return None;
    };
    if other.cost.saturating_sub(best.cost) >= MINIMUM_INCOMPLETE_PATH_COST_MARGIN
        || suffix != ending
        || winner.reading != stem.reading
        || !stem.surface.ends_with(is_kanji)
        || !winner.surface.ends_with(is_kanji)
        || !suffix.surface.starts_with(is_kanji)
        || suffix.surface.chars().count() != 1
        || suffix.reading.chars().count() != 2
        || contains_decimal_digit(previous)
        || !crate::is_one_kana_extension(previous.strip_prefix(&stem.surface)?, &suffix.reading)
    {
        return None;
    }
    Some(&other.surface)
}

/// A close alternative to the left of a completed predicate need not
/// prevent conversion if both paths agree and the predicate wins locally.
fn shared_predicate_has_local_support(
    dictionary: &Dictionary,
    best: &Conversion,
    runner_up: &Conversion,
    previous: &str,
) -> bool {
    let Some(last) = best.segments.last() else {
        return false;
    };
    let Some(prefix) = best.surface.strip_suffix(&last.surface) else {
        return false;
    };
    !contains_decimal_digit(&best.surface)
        && runner_up.segments.last() == Some(last)
        && last.surface.starts_with(is_kanji)
        && last.surface.ends_with(crate::is_hiragana_or_mark)
        && last.reading.chars().count() >= 3
        && prefix.ends_with(crate::is_live_boundary_particle_character)
        && previous
            .strip_prefix(prefix)
            .is_some_and(|tail| last.reading.starts_with(tail))
        && changed_segment_has_local_continuity_margin(dictionary, best, prefix.chars().count())
}

/// A cheap connection between two short entries can obscure the start of
/// a single word (票 + 樹 before 標準, 高 + ニュ before 購入). Only defer
/// the split while the reading can still complete a dictionary word.
fn incomplete_word_preview(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    display: DisplaySurfaces<'_>,
) -> Option<String> {
    let last = best.segments.last()?;
    if last.reading.chars().count() > MAXIMUM_TRAILING_FRAGMENT_READING_CHARACTERS
        || contains_decimal_digit(&best.surface)
    {
        return None;
    }
    let stem = best.surface.strip_suffix(&last.surface)?;
    let previous = display.previous.or(display.stable).unwrap_or(reading);
    let dangling = last.reading.ends_with(['ゃ', 'ゅ', 'ょ', 'っ'])
        && last.surface.chars().all(is_katakana_letter)
        && last.surface.chars().count() <= 2;
    if dangling && !stem.ends_with(is_katakana_letter) && previous.starts_with(stem) {
        return Some(crate::joined_live_surface(stem, &last.reading));
    }
    let [.., left, _] = best.segments.as_slice() else {
        return None;
    };
    let is_word = |c| is_kanji(c) || is_katakana_letter(c) || c == 'ー';
    let literal = last.surface == last.reading && last.reading.chars().count() == 1;
    // A complete compound with a literal inflection is not two
    // converted fragments. Keep it available for the following particle.
    if literal && left.surface.chars().count() >= 2 && left.surface.chars().all(is_kanji) {
        return None;
    }
    // A lone ideograph followed by a particle may be an unfinished
    // compound (系や → 契約, 木の → 機能). Require an established
    // context and an actual dictionary continuation before deferring it.
    let fragile_boundary = best.segments.len() >= 3
        && left.surface.chars().count() == 1
        && left.surface.starts_with(is_kanji)
        && last.reading.starts_with(['や', 'の'])
        && !previous.starts_with(stem);
    if !left.surface.chars().all(is_word)
        || (!last.surface.contains(is_kanji) && !left.surface.contains(is_kanji) && !literal)
        || (!last.surface.chars().all(is_word) && !literal)
        || (literal
            && !fragile_boundary
            && last
                .reading
                .starts_with(crate::is_live_boundary_particle_character))
    {
        return None;
    }
    let prefix = stem.strip_suffix(&left.surface)?;
    let before = reading
        .strip_suffix(&last.reading)?
        .strip_suffix(&left.reading)?;
    let tail = &reading[before.len()..];
    if (!previous.starts_with(prefix) && !reading.starts_with(previous))
        || tail.chars().count() > 8
        || !dictionary.has_word_completion(tail)
        || dictionary.has_exact_entry(tail, best.surface.strip_prefix(prefix)?)
    {
        return None;
    }
    if left.surface.chars().count() >= 2
        && (previous.starts_with(stem)
            || (display.marked_prefix.is_some()
                && left.surface.chars().all(is_kanji)
                && !literal
                && dictionary.has_exact_entry(&left.reading, &left.surface)))
    {
        if literal {
            return None;
        }
        return Some(crate::joined_live_surface(stem, &last.reading));
    }
    Some(crate::joined_live_surface(prefix, tail))
}

/// Look at the last word independently of the length of the sentence.
/// Connection costs can make two short fragments look like a strong
/// winner (確かめる + 日 + 強) even when the local reading is ambiguous.
fn fragment_preview(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    other: Option<&Conversion>,
    display: DisplaySurfaces<'_>,
) -> Option<String> {
    if let Some(surface) = incomplete_word_preview(dictionary, reading, best, display) {
        return Some(surface);
    }
    let [.., left, last] = best.segments.as_slice() else {
        return None;
    };
    if !last.surface.starts_with(is_kanji)
        || last.surface.chars().count() != 1
        || last.reading.chars().count() > 2
        || contains_decimal_digit(&best.surface)
    {
        return None;
    }
    let stem = best.surface.strip_suffix(&last.surface)?;
    // A particle plus nasal can still begin a noun, as in 参加にんずう.
    // Preserve the particle until another kana resolves the boundary.
    if last.reading.ends_with('ん')
        && last
            .reading
            .starts_with(crate::is_live_boundary_particle_character)
        && left.surface.chars().count() >= 2
        && left.surface.chars().all(is_kanji)
        && display
            .previous
            .is_some_and(|p| p.strip_prefix(stem) == last.reading.strip_suffix('ん'))
        && dictionary.has_word_completion(&last.reading)
    {
        return Some(crate::joined_live_surface(stem, &last.reading));
    }
    // Wait for a second kana or particle before turning a single kana
    // after a verb into an ideograph (確かめるひ → 確かめる日が).
    if last.reading.chars().count() == 1
        && (left
            .surface
            .ends_with(['う', 'く', 'ぐ', 'す', 'つ', 'ぬ', 'ぶ', 'む', 'る'])
            || (left.surface.ends_with(crate::is_hiragana) && left.cost <= 3800))
        && (left.surface.contains(is_kanji) || left.surface == "する")
        && (display.previous == Some(stem)
            || display
                .stable
                .and_then(|stable| stable.strip_suffix(&last.reading))
                == Some(stem))
    {
        return Some(crate::joined_live_surface(stem, &last.reading));
    }
    if other?.cost.saturating_sub(best.cost) >= MINIMUM_SINGLE_IDEOGRAPH_COST_MARGIN {
        return None;
    }

    // A dictionary entry may include a literal lead-in (その日).
    // Include only its final kanji in the local check.
    let lead = left.surface.strip_suffix(is_kanji)?;
    let first = left.reading.strip_prefix(lead)?;
    if !lead.chars().all(crate::is_hiragana) || !(1..=2).contains(&first.chars().count()) {
        return None;
    }
    let prefix = stem.strip_suffix(is_kanji)?;
    let surface = best.surface.strip_prefix(prefix)?;
    let before_last = reading.strip_suffix(&last.reading)?;
    let tail = &reading[before_last.strip_suffix(first)?.len()..];
    if dictionary.has_exact_entry(tail, surface) || locally_supported(dictionary, tail, surface) {
        return None;
    }

    // Never invent a new spelling to the left of a weak tail.
    let previous = display.previous.or(display.stable).unwrap_or(reading);
    if previous.starts_with(stem) {
        return Some(crate::joined_live_surface(stem, &last.reading));
    }
    if previous.starts_with(prefix) {
        return Some(crate::joined_live_surface(prefix, tail));
    }
    // If even the verb was still literal, wait for the next key to
    // resolve both words. Never discard an unrelated converted prefix.
    reading.starts_with(previous).then(|| reading.to_owned())
}

fn locally_supported(dictionary: &Dictionary, reading: &str, surface: &str) -> bool {
    let local = dictionary.convert_n_best(reading, INITIAL_PATH_LIMIT);
    local.first().is_some_and(|winner| {
        winner.surface == surface
            && local.get(1).is_none_or(|next| {
                next.cost.saturating_sub(winner.cost) >= MINIMUM_CONTINUITY_LOCAL_COST_MARGIN
            })
    })
}

/// A close homophone to the left of the pending boundary need not hide
/// a whole dictionary word agreed on by both paths (変換や補完の精度).
fn confirmed_word_after_pending_prefix(
    dictionary: &Dictionary,
    best: &Conversion,
    other: &Conversion,
    display: DisplaySurfaces<'_>,
) -> bool {
    let Some(previous) = display.previous else {
        return false;
    };
    let (word, end, suffix) = match best.segments.as_slice() {
        [.., word, end] if is_bunsetsu_particle(&end.surface) => (word, end.surface.as_str(), 2),
        [.., word] => (word, "", 1),
        [] => return false,
    };
    let Some(prefix) = best
        .surface
        .strip_suffix(end)
        .and_then(|s| s.strip_suffix(&word.surface))
    else {
        return false;
    };
    // Both paths must agree on a real particle boundary. 後で and
    // あと + で end in the same kana but split the sentence differently.
    let Some(boundary) = best.segments.len().checked_sub(suffix + 1) else {
        return false;
    };
    is_bunsetsu_particle(&best.segments[boundary].surface)
        && previous.starts_with(prefix)
        && word.reading.chars().count() >= 4
        && word.surface.chars().filter(|&c| is_kanji(c)).count() >= 2
        && !contains_decimal_digit(&word.surface)
        && other.segments.ends_with(&best.segments[boundary..])
        && dictionary.has_exact_entry(&word.reading, &word.surface)
}

// Keep a particle-looking boundary open inside a lexicalized adverb
// (年の + 他 before 念のため) when the dictionary disagrees on its head.
fn incomplete_adverb(dictionary: &Dictionary, reading: &str, best: &Conversion) -> bool {
    let Some((head, _)) = best.surface.split_once('の') else {
        return false;
    };
    !head.is_empty()
        && reading.chars().rev().take(2).any(|c| c == 'の')
        && dictionary.has_competing_adverb(reading, head)
}

// A clause ending confirms its structure, but says little about the
// orthography of a short inflected stem. Keep the normal continuity
// fallback if the only difference is whether to write that stem in kana.
fn short_kana_variant(best: &Conversion, other: &Conversion) -> bool {
    if best.segments.len() != other.segments.len() {
        return false;
    }
    let mut differences = best
        .segments
        .iter()
        .zip(&other.segments)
        .filter(|(a, b)| a.surface != b.surface);
    let Some((word, kana)) = differences.next() else {
        return false;
    };
    word.reading == kana.reading
        && kana.surface == kana.reading
        && word.reading.chars().count() <= 2
        && word.surface.contains(is_kanji)
        && differences.next().is_none()
}

/// Close homophones should stay open to later reranking. Once a whole
/// predicate is present, keeping an entire clause in kana loses the
/// high-confidence portion shared by both paths.
fn complete_clause(best: &Conversion, other: &Conversion) -> bool {
    if best.surface.contains(['。', '「', '」']) {
        return false;
    }
    if contains_decimal_digit(&best.surface)
        || best.segments.len() < 3
        || !best
            .segments
            .iter()
            .any(|s| s.surface == s.reading && is_bunsetsu_particle(&s.reading))
        || !best.segments.iter().any(|s| s.surface.contains(is_kanji))
    {
        return false;
    }
    let gap = other.cost.saturating_sub(best.cost);
    let completed = [
        "ます",
        "です",
        "でした",
        "ました",
        "ません",
        "ください",
        "したい",
        "だった",
        "ている",
        "ていた",
        "である",
        "になる",
        "ない",
        "った",
        "いる",
        "れる",
        "する",
        "した",
    ]
    .iter()
    .any(|end| best.surface.ends_with(end));
    completed
        && (gap >= 250 || best.segments.last() == other.segments.last())
        && !short_kana_variant(best, other)
}

// A frequent compound may be followed by another word. If the only
// competition is a lower-frequency homophone with the same boundaries,
// leave the compound visible without locking its left edge.
fn common_compound(best: &Conversion, other: &Conversion) -> bool {
    let ([lead @ .., word], [other_lead @ .., alternative]) =
        (best.segments.as_slice(), other.segments.as_slice())
    else {
        return false;
    };
    lead.len() <= 1
        && lead == other_lead
        && word.reading == alternative.reading
        && word.cost <= 3600
        && other.cost.saturating_sub(best.cost) >= 380
        && word.reading.chars().count() >= 5
        && word.surface.chars().count() >= 2
        && word.surface.chars().all(is_kanji)
        && alternative.surface.chars().all(is_kanji)
}

/// A single mixed-script word can become several spurious segments as
/// soon as the first kana of the next word arrives. Keep the displayed
/// word when a close path agrees on its boundary. Leave the new kana
/// literal until there is evidence for the next word.
fn mixed_prefix_extension(ranked: &[Conversion], previous: &str) -> Option<String> {
    if !previous.ends_with(crate::is_hiragana) || !previous.contains(is_kanji) {
        return None;
    }
    ranked.iter().take(INITIAL_PATH_LIMIT).find_map(|path| {
        let [lead, last] = path.segments.as_slice() else {
            return None;
        };
        (lead.surface == previous
            && lead.cost <= 3800
            && !is_bunsetsu_particle(&last.reading)
            && last.reading.starts_with(crate::is_hiragana)
            && last.reading.chars().count() == 1
            && (last.surface == last.reading || last.surface.starts_with(is_kanji)))
        .then(|| crate::joined_live_surface(previous, &last.reading))
    })
}

/// The competing paths disagree only on the first word. An exact
/// dictionary phrase beginning with the alternative spelling is stronger
/// evidence of an unfinished tail than either isolated homophone.
fn unfinished_genitive(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    other: &Conversion,
) -> Option<String> {
    let ([head, particle, tail], [alt, marker, word]) =
        (best.segments.as_slice(), other.segments.as_slice())
    else {
        return None;
    };
    if particle.surface != "の"
        || marker != particle
        || tail != word
        || head.reading != alt.reading
        || head.surface == alt.surface
        || !tail.surface.chars().all(is_kanji)
        || tail.reading.chars().count() < 3
    {
        return None;
    }
    let stem = best.surface.strip_suffix(&tail.surface)?;
    dictionary
        .word_completions(reading)
        .iter()
        .any(|entry| {
            entry
                .surface
                .strip_prefix(&alt.surface)
                .is_some_and(|suffix| suffix.starts_with('の'))
        })
        .then(|| crate::joined_live_surface(stem, &tail.reading))
}

/// A complete loanword is independent of a close spelling choice in
/// the preceding phrase (後で / あとで). Both paths must agree on it.
fn shared_loanword(best: &Conversion, alternative: &Conversion, previous: &str) -> bool {
    let [lead, word, tail @ ..] = best.segments.as_slice() else {
        return false;
    };
    previous.starts_with(&lead.surface)
        && word.cost <= 4500
        && word.surface.chars().count() >= 4
        && word
            .surface
            .chars()
            .all(|c| is_katakana_letter(c) || c == 'ー')
        && (tail.is_empty() || matches!(tail, [one] if is_bunsetsu_particle(&one.reading)))
        && alternative.segments.ends_with(&best.segments[1..])
}

fn supported_close_path(
    dictionary: &Dictionary,
    reading: &str,
    ranked: &[Conversion],
    best: &Conversion,
    runner_up: &Conversion,
    display: DisplaySurfaces<'_>,
    required_margin: i32,
) -> Option<Decision> {
    // Agreement on a long prefix says nothing about the last word.
    // Apply the same local fragment check as for an outright winner.
    if best.segments.len() >= 3
        && runner_up
            .segments
            .ends_with(&best.segments[best.segments.len() - 2..])
        && display
            .previous
            .is_some_and(|previous| best.surface.starts_with(previous))
        && let Some(surface) = fragment_preview(dictionary, reading, best, Some(runner_up), display)
    {
        return Some(Decision::ProtectedLiteral(surface));
    }
    if let Some(previous) = display.previous
        && let Some(text) = mixed_prefix_extension(ranked, previous)
    {
        return Some(Decision::ProtectedLiteral(text));
    }
    let ordinary_margin = required_margin == MINIMUM_COST_MARGIN;
    let supported = (ordinary_margin
        && (predicate_has_literal_alternative(best, runner_up)
            || complete_clause(best, runner_up)
            || common_compound(best, runner_up)
            || display
                .previous
                .is_some_and(|previous| shared_loanword(best, runner_up, previous))))
        || confirmed_word_after_pending_prefix(dictionary, best, runner_up, display)
        || shared_predicate_has_local_support(
            dictionary,
            best,
            runner_up,
            display.previous.unwrap_or(reading),
        );
    supported.then(|| Decision::Continuity(best.surface.clone()))
}

fn decide_ranked_surface(
    dictionary: &Dictionary,
    reading: &str,
    ranked: &[Conversion],
    best: &Conversion,
    runner_up: Option<&Conversion>,
    display: DisplaySurfaces<'_>,
    defer_fragile_exact_words: bool,
) -> Decision {
    let protects_pending_prefix = display.protected_pending_prefix.is_some_and(|prefix| {
        !best.surface.starts_with(prefix)
            && !rewrites_pending_boundary_as_katakana(&best.surface, prefix)
    });
    if !protects_pending_prefix
        && let Some(other) = runner_up
        && let Some(previous) = display.previous
        && let Some(surface) = continuing_noun_stem(best, other, previous)
    {
        return Decision::Continuity(surface.to_owned());
    }
    if let Some(surface) = continued_polite_phrase(dictionary, reading, best, display) {
        return Decision::StableExtension(surface);
    }
    if let Some(surface) = unfinished_kana_tail(dictionary, reading, best, display.stable) {
        return Decision::ProtectedLiteral(surface);
    }
    if !protects_pending_prefix
        && let Some(other) = runner_up
        && let Some(text) = unfinished_genitive(dictionary, reading, best, other)
    {
        return Decision::ProtectedLiteral(text);
    }
    let mut required_margin = live_display_cost_margin(best, display.marked_prefix);
    if protects_pending_prefix && display.stable.is_some() {
        required_margin = required_margin.max(MINIMUM_PENDING_PREFIX_REWRITE_COST_MARGIN);
    }
    if let Some(runner_up) = runner_up
        && runner_up.cost.saturating_sub(best.cost) < required_margin
    {
        if !protects_pending_prefix
            && let Some(decision) = supported_close_path(
                dictionary,
                reading,
                ranked,
                best,
                runner_up,
                display,
                required_margin,
            )
        {
            return decision;
        }
        // A ranking can briefly flip at an incomplete suffix boundary. Keep
        // the previous literal extension only when that exact complete surface
        // exists in the already-fetched lattice and remains inside the same
        // confidence margin. No surface is synthesized here.
        if let Some(stable_surface) = display.stable
            && let Some(stable) = ranked.iter().find(|conversion| {
                conversion.surface == stable_surface
                    && conversion.cost.saturating_sub(best.cost) < required_margin
            })
        {
            return if protects_pending_prefix {
                Decision::LatticeFallback(Surface::from_conversion(stable))
            } else {
                Decision::StableExtension(Surface::from_conversion(stable))
            };
        }
        if display.previous_is_continuity_checkpoint
            && protects_pending_prefix
            && let Some(stable_surface) = display.stable
            && let Some(stable) =
                lattice_fallback_path(dictionary, reading, stable_surface, best.cost)
        {
            return Decision::LatticeFallback(Surface::from_conversion(&stable));
        }
        if let Some(fallback) = stable_aligned_literal_suffix_fallback(
            dictionary,
            reading,
            display.stable,
            best,
            runner_up,
        ) {
            return Decision::LatticeFallback(Surface::from_conversion(&fallback));
        }
        if display.previous.is_some_and(|previous| {
            previous_display_strongly_prefers_best(
                dictionary,
                previous,
                display.previous_is_continuity_checkpoint,
                best,
                runner_up,
            )
        }) {
            return Decision::Continuity(best.surface.clone());
        }
        // Suffix searches receive only a literal extension of the
        // previous display. Its aligned portion is checked against the
        // actual previous reading and surface by the caller.
        return ambiguous(best, display.previous.or(display.stable));
    }
    if let Some(surface) = fragment_preview(dictionary, reading, best, runner_up, display) {
        return Decision::ProtectedLiteral(surface);
    }
    if defer_fragile_exact_words
        && display.has_no_prefix()
        && conversion_is_prefix_fragile_exact_word(best)
    {
        return Decision::DeferredFragile(best.surface.clone());
    }
    let best_surface = Surface::from_dictionary_winner(best, runner_up, display.marked_prefix);
    if display.stable == Some(best.surface.as_str()) {
        Decision::StableExtension(best_surface)
    } else {
        Decision::Confident(best_surface)
    }
}

fn previous_display_strongly_prefers_best(
    dictionary: &Dictionary,
    previous: &str,
    previous_is_continuity_checkpoint: bool,
    best: &Conversion,
    runner_up: &Conversion,
) -> bool {
    if contains_decimal_digit(&best.surface) {
        return false;
    }
    let previous_katakana = previous
        .chars()
        .filter(|&character| is_katakana_letter(character))
        .count();
    let best_katakana = best
        .surface
        .chars()
        .filter(|&character| is_katakana_letter(character))
        .count();
    if (1..=2).contains(&best_katakana.saturating_sub(previous_katakana)) {
        return false;
    }
    let best_prefix = common_prefix_characters(previous, &best.surface);
    let runner_up_prefix = common_prefix_characters(previous, &runner_up.surface);
    let required_advantage =
        if previous_is_continuity_checkpoint && best.surface.starts_with(previous) {
            MINIMUM_LITERAL_EXTENSION_CONTINUITY_ADVANTAGE
        } else {
            MINIMUM_PREVIOUS_PATH_CONTINUITY_ADVANTAGE
        };
    if best_prefix < MINIMUM_PREVIOUS_PATH_CONTINUITY_CHARACTERS
        || previous.chars().count().saturating_sub(best_prefix)
            > MAXIMUM_PREVIOUS_PATH_REWRITE_CHARACTERS
        || best_prefix.saturating_sub(runner_up_prefix) < required_advantage
    {
        return false;
    }
    if !best.surface.starts_with(previous)
        && !changed_segment_has_local_continuity_margin(dictionary, best, best_prefix)
    {
        return false;
    }
    true
}

fn changed_segment_has_local_continuity_margin(
    dictionary: &Dictionary,
    conversion: &Conversion,
    unchanged_surface_characters: usize,
) -> bool {
    let mut surface_end = 0;
    let Some(changed) = conversion.segments.iter().find(|segment| {
        surface_end += segment.surface.chars().count();
        surface_end > unchanged_surface_characters
    }) else {
        return false;
    };
    let candidates = dictionary.convert_n_best(&changed.reading, EXPANDED_PATH_LIMIT);
    let Some(selected) = candidates.first() else {
        return false;
    };
    selected.surface == changed.surface
        && candidates
            .iter()
            .find(|candidate| candidate.surface != selected.surface)
            .is_none_or(|runner_up| {
                runner_up.cost.saturating_sub(selected.cost) >= MINIMUM_CONTINUITY_LOCAL_COST_MARGIN
            })
}

fn rejected_implicit_numeric_decision(stable_surface: Option<&str>, reading: &str) -> Decision {
    if let Some(stable_surface) = stable_surface
        && !contains_decimal_digit(stable_surface)
        && stable_surface != reading
    {
        // Reject the numeric parse without throwing away the already displayed
        // conversion to its left. This display-only surface stays unsealable.
        Decision::ProtectedLiteral(stable_surface.to_owned())
    } else {
        Decision::Literal
    }
}

fn rewrites_pending_boundary_as_katakana(surface: &str, pending_prefix: &str) -> bool {
    let Some((boundary, character)) = pending_prefix.char_indices().next_back() else {
        return false;
    };
    matches!(character, 'ぁ'..='ゖ' | 'ー')
        && surface
            .strip_prefix(&pending_prefix[..boundary])
            .and_then(|suffix| suffix.chars().next())
            .is_some_and(is_katakana_letter)
}

fn live_display_cost_margin(conversion: &Conversion, marked_prefix_surface: Option<&str>) -> i32 {
    let reading_characters = conversion
        .segments
        .iter()
        .map(|segment| segment.reading.chars().count())
        .sum::<usize>();
    if reading_characters > MAXIMUM_INCOMPLETE_PATH_READING_CHARACTERS
        || contains_decimal_digit(&conversion.surface)
    {
        return MINIMUM_COST_MARGIN;
    }
    let converted = conversion
        .segments
        .iter()
        .filter(|segment| segment.reading != segment.surface)
        .collect::<Vec<_>>();
    if converted.len() == 1 {
        let segment = converted[0];
        if segment.surface.chars().count() == 1
            && segment.surface.chars().all(is_kanji)
            && conversion.segments.len() > 1
            && !conversion_ends_bunsetsu(conversion)
        {
            // A lone ideograph injected into an otherwise literal phrase is
            // usually an unfinished suffix (`とにかくめ -> とにかく目`).
            // Delay it unless the lattice advantage is overwhelming.
            return MINIMUM_SINGLE_IDEOGRAPH_COST_MARGIN;
        }
        if segment.reading.chars().count() <= MAXIMUM_INCOMPLETE_KATAKANA_READING_CHARACTERS
            && segment.surface.chars().all(is_katakana_letter)
        {
            // Short katakana paths frequently represent a prefix of a longer
            // word (`しんせ -> シンセ`, `とにか -> トニカ`). Weak dictionary
            // entries need a wider gap, while established words such as マジ,
            // ファン, and テスト retain their lower lexical cost and pass the
            // ordinary incomplete-path margin.
            let repeats_in_candidate = conversion
                .surface
                .match_indices(&segment.surface)
                .nth(1)
                .is_some()
                || marked_prefix_surface.is_some_and(|prefix| prefix.contains(&segment.surface));
            return if segment.cost >= MINIMUM_RARE_KATAKANA_ENTRY_COST && !repeats_in_candidate {
                MINIMUM_RARE_KATAKANA_PATH_COST_MARGIN
            } else {
                MINIMUM_INCOMPLETE_PATH_COST_MARGIN
            };
        }
    }
    let converted_reading_characters = converted
        .iter()
        .map(|segment| segment.reading.chars().count())
        .sum::<usize>();
    if converted.len() >= 2
        && converted_reading_characters <= MAXIMUM_FRAGMENTED_READING_CHARACTERS
        && converted
            .iter()
            .all(|segment| segment.surface.chars().all(is_kanji))
        && conversion
            .segments
            .iter()
            .skip_while(|segment| segment.reading == segment.surface)
            .all(|segment| segment.reading != segment.surface)
    {
        // Several tiny converted nodes are a characteristic incomplete-word
        // parse (`めちゃく -> 目着`, `めちゃくち -> 目着地`).
        return MINIMUM_SINGLE_IDEOGRAPH_COST_MARGIN;
    }
    MINIMUM_COST_MARGIN
}

fn trailing_fragment_has_close_local_challenger(
    dictionary: &Dictionary,
    conversion: &Conversion,
) -> bool {
    let reading_characters = conversion
        .segments
        .iter()
        .map(|segment| segment.reading.chars().count())
        .sum::<usize>();
    let Some(last) = conversion.segments.last() else {
        return false;
    };
    let one_kana_converted_segment = |segment: &slime_converter::Segment| {
        segment.reading != segment.surface
            && segment.reading.chars().count() == 1
            && segment.surface.chars().count() == 1
    };
    let short_converted_segment = |segment: &slime_converter::Segment| {
        segment.reading != segment.surface
            && segment.reading.chars().count() <= 2
            && segment.surface.chars().count() == 1
    };
    let ends_in_short_converted_fragment = one_kana_converted_segment(last);
    let ends_in_short_converted_then_literal = last.reading == last.surface
        && last.reading.chars().count() == 1
        && conversion
            .segments
            .get(conversion.segments.len().saturating_sub(2))
            .is_some_and(short_converted_segment);
    if reading_characters < MINIMUM_UNMARKED_LONG_READING_CHARACTERS
        || conversion.segments.len() < 2
        || (!ends_in_short_converted_fragment && !ends_in_short_converted_then_literal)
    {
        return false;
    }

    let mut start = conversion.segments.len() - 1;
    let mut tail_characters = 1;
    while start > 0 {
        let preceding_characters = conversion.segments[start - 1].reading.chars().count();
        if tail_characters + preceding_characters > MAXIMUM_TRAILING_FRAGMENT_READING_CHARACTERS {
            break;
        }
        start -= 1;
        tail_characters += preceding_characters;
    }
    if start == conversion.segments.len() - 1 {
        return false;
    }

    let mut tail_reading = String::new();
    let mut tail_surface = String::new();
    for segment in &conversion.segments[start..] {
        tail_reading.push_str(&segment.reading);
        tail_surface.push_str(&segment.surface);
    }
    let candidates = dictionary.convert_n_best(&tail_reading, EXPANDED_PATH_LIMIT);
    let Some(selected) = candidates
        .iter()
        .find(|candidate| candidate.surface == tail_surface)
    else {
        return false;
    };
    candidates.iter().any(|candidate| {
        candidate.surface != selected.surface
            && (i64::from(candidate.cost) - i64::from(selected.cost)).abs()
                < i64::from(MINIMUM_COST_MARGIN)
    })
}

fn implicit_numeric_phrase_has_close_local_challenger(
    dictionary: &Dictionary,
    conversion: &Conversion,
) -> bool {
    conversion
        .segments
        .iter()
        .enumerate()
        .any(|(index, numeric)| {
            if !contains_decimal_digit(&numeric.surface) || index == 0 {
                return false;
            }
            let preceding = &conversion.segments[index - 1];
            let Some(following) = conversion.segments.get(index + 1) else {
                return false;
            };
            if preceding.surface.ends_with('第') || !is_numeric_unit(&following.surface) {
                return false;
            }

            let local_segments = &conversion.segments[index - 1..=index + 1];
            let local_characters = local_segments
                .iter()
                .map(|segment| segment.reading.chars().count())
                .sum::<usize>();
            if local_characters > MAXIMUM_LOCAL_NUMERIC_READING_CHARACTERS {
                return false;
            }
            let mut local_reading = String::new();
            let mut local_surface = String::new();
            for segment in local_segments {
                local_reading.push_str(&segment.reading);
                local_surface.push_str(&segment.surface);
            }
            let candidates = dictionary.convert_n_best(&local_reading, EXPANDED_PATH_LIMIT);
            let Some(selected) = candidates
                .iter()
                .find(|candidate| candidate.surface == local_surface)
            else {
                return false;
            };
            candidates.iter().any(|candidate| {
                candidate.surface != selected.surface
                    && (i64::from(candidate.cost) - i64::from(selected.cost)).abs()
                        < i64::from(MINIMUM_COST_MARGIN)
            })
        })
}

fn implicit_numeric_surface_is_supported(
    conversion: &Conversion,
    alternatives: &[Conversion],
    reading: &str,
    marked_prefix_surface: Option<&str>,
) -> bool {
    if contains_decimal_digit(reading) || !contains_decimal_digit(&conversion.surface) {
        return true;
    }
    if !conversion
        .segments
        .iter()
        .enumerate()
        .all(|(index, _)| numeric_segment_is_supported(conversion, index, marked_prefix_surface))
    {
        return false;
    }

    let required_margin = implicit_numeric_cost_margin(conversion);
    if required_margin == MINIMUM_COST_MARGIN {
        return true;
    }
    alternatives
        .iter()
        .find(|alternative| !contains_decimal_digit(&alternative.surface))
        .is_none_or(|alternative| {
            alternative.cost.saturating_sub(conversion.cost) >= required_margin
        })
}

/// The first kana of から or まで can change the winning split (3月ま vs
/// さんが妻). Only keep an existing month with an exact dictionary path.
fn continued_month(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    previous: Option<&str>,
) -> Option<String> {
    let previous = previous?;
    let month = reading.strip_suffix(['か', 'ま'])?;
    if !is_calendar_month(month, previous) {
        return None;
    }
    let candidate = crate::joined_live_surface(previous, &reading[month.len()..]);
    (best.surface == candidate
        || exact_surface_path(dictionary, reading, &candidate).is_some_and(|path| {
            path.cost.saturating_sub(best.cost) < MINIMUM_INCOMPLETE_PATH_COST_MARGIN
        }))
    .then_some(candidate)
}

/// Do not read the start of a counter as another digit (第2し → 第24)
/// or revert a displayed ordinal to kana. Require a matching dictionary
/// continuation, and let a complete word such as 第二次 win normally.
fn continued_heading(
    dictionary: &Dictionary,
    reading: &str,
    best: &Conversion,
    previous: Option<&str>,
) -> Option<String> {
    let shown = previous?.strip_prefix('第')?;
    let rest = reading.strip_prefix("だい")?;
    if best.segments.len() == 1 || shown.is_empty() {
        return None;
    }
    // A pending n in "dain..." is temporarily ん. Once it resolves
    // to に, that display no longer belongs to the current reading.
    let digits = shown.trim_end_matches(|c: char| !c.is_ascii_digit());
    if digits.is_empty() && !rest.starts_with(shown) {
        return None;
    }
    let completions = dictionary.word_completions(reading);
    // A numeral can be ambiguous on its own (なな), yet unambiguous
    // after 第 when a generated heading verifies the same numeral.
    if best
        .surface
        .strip_prefix('第')
        .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
        && completions.iter().any(|entry| {
            entry
                .surface
                .strip_prefix(&best.surface)
                .is_some_and(|suffix| suffix.chars().count() == 1 && suffix.ends_with(is_kanji))
        })
    {
        return Some(best.surface.clone());
    }
    let tail = ["しょ", "じょ", "し", "せ", "こ", "か", "じ"]
        .into_iter()
        .find(|suffix| rest.ends_with(suffix))?;
    let candidate = if digits.is_empty() {
        crate::joined_live_surface("第", rest)
    } else {
        format!("第{digits}{tail}")
    };
    completions
        .iter()
        .any(|entry| {
            entry.surface.strip_prefix('第').is_some_and(|number| {
                number.starts_with(|c: char| c.is_ascii_digit())
                    && (digits.is_empty()
                        || number
                            .strip_prefix(digits)
                            .is_some_and(|suffix| suffix.chars().count() == 1))
            })
        })
        .then_some(candidate)
}

fn is_calendar_month(reading: &str, surface: &str) -> bool {
    reading.ends_with("がつ")
        && surface
            .strip_suffix('月')
            .is_some_and(|digits| matches!(digits.parse::<u8>(), Ok(1..=12)))
}

fn numeric_segment_is_supported(
    conversion: &Conversion,
    index: usize,
    marked_prefix_surface: Option<&str>,
) -> bool {
    let segment = &conversion.segments[index];
    if !contains_decimal_digit(&segment.surface) {
        return true;
    }
    // The generated time entry already contains the period, hour and
    // counter. A following particle need not be another numeric unit.
    if (segment.surface.starts_with("午前") || segment.surface.starts_with("午後"))
        && (segment.surface.ends_with('時') || segment.surface.ends_with("時半"))
    {
        return true;
    }
    // The number and its counter are already one dictionary entry.
    if segment.reading.starts_with("だい")
        && segment.surface.starts_with('第')
        && segment.surface.ends_with(is_kanji)
    {
        return true;
    }
    if conversion.segments.len() == 1 && marked_prefix_surface.is_none() {
        return true;
    }
    let preceded_by_ordinal = index
        .checked_sub(1)
        .is_some_and(|previous| conversion.segments[previous].surface.ends_with('第'))
        || (index == 0 && marked_prefix_surface.is_some_and(|prefix| prefix.ends_with('第')));
    let following = conversion.segments.get(index + 1);
    if preceded_by_ordinal {
        // `第2` is a complete display, and `第2次` is supported by the
        // following unit. Do not let the ordinal exception bless an
        // unrelated incomplete-word parse such as `第2歩` for `大日本`.
        return following.is_some_and(|following| is_numeric_unit(&following.surface))
            || (following.is_none()
                && marked_prefix_surface.is_none()
                && conversion.segments.len() == 2
                && index == 1);
    }
    // A dictionary month contains its own counter (しがつ → 4月).
    // Do not treat the start of e.g. いちがつよい as a date.
    if is_calendar_month(&segment.reading, &segment.surface)
        && (index == 0
            || conversion.segments.get(index - 1).is_some_and(|previous| {
                previous.surface.ends_with('年')
                    || previous.surface.ends_with(crate::is_live_fallback_boundary)
                    || (previous.reading == previous.surface
                        && is_bunsetsu_particle(&previous.reading))
            }))
        && following.is_none_or(|next| {
            next.reading == next.surface
                && (is_bunsetsu_particle(&next.reading)
                    || next.reading.starts_with(crate::is_live_fallback_boundary))
        })
    {
        return true;
    }
    if following.is_some_and(|following| is_numeric_unit(&following.surface)) {
        return true;
    }
    // In a longer reading, a bare implicit number is usually an unfinished
    // homophone (`位置 -> 1`, `について -> 2つ`, `新日本 -> 新2歩`).
    // Explicit Space conversion is unaffected, and a following numeric unit
    // will make the candidate eligible as soon as it is actually typed.
    false
}

fn is_numeric_unit(surface: &str) -> bool {
    const UNITS: &[&str] = &[
        "年",
        "月",
        "日",
        "時",
        "分",
        "秒",
        "人",
        "名",
        "個",
        "本",
        "枚",
        "台",
        "基",
        "機",
        "回",
        "階",
        "歳",
        "才",
        "円",
        "万",
        "億",
        "兆",
        "位",
        "次",
        "番",
        "号",
        "件",
        "度",
        "点",
        "割",
        "章",
        "節",
        "話",
        "巻",
        "期",
        "世",
        "世紀",
        "キロ",
        "メートル",
        "センチ",
        "ミリ",
        "グラム",
        "トン",
        "リットル",
        "パーセント",
        "%",
        "％",
    ];
    UNITS.iter().any(|unit| surface.starts_with(unit))
}

fn numeric_segment_cost_margin(conversion: &Conversion, index: usize) -> i32 {
    let following = conversion.segments.get(index + 1);
    // A particle followed by a one-kana fragment can be mistaken for
    // a number and counter (明日までに + ひ → 明日まで2日).
    let number = &conversion.segments[index];
    let ambiguous_particle = number.reading.chars().count() == 1
        && number
            .reading
            .starts_with(crate::is_live_boundary_particle_character);
    if following.is_some_and(|segment| {
        matches!(segment.surface.as_str(), "個" | "度" | "時" | "期")
            || (ambiguous_particle && segment.reading.chars().count() == 1)
    }) {
        MINIMUM_AMBIGUOUS_NUMERIC_UNIT_COST_MARGIN
    } else {
        MINIMUM_COST_MARGIN
    }
}

fn implicit_numeric_cost_margin(conversion: &Conversion) -> i32 {
    conversion
        .segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| contains_decimal_digit(&segment.surface))
        .map(|(index, _)| numeric_segment_cost_margin(conversion, index))
        .max()
        .unwrap_or(MINIMUM_COST_MARGIN)
}

fn is_katakana_letter(character: char) -> bool {
    (matches!(character, 'ァ'..='ヺ') && !matches!(character, '・' | 'ー'))
        || (matches!(character, 'ｦ'..='ﾟ') && !matches!(character, '･' | 'ｰ' | 'ﾞ' | 'ﾟ'))
}

/// Keeps only a current, complete lattice path that preserves more of the
/// previous reliable display than reverting the whole reading to hiragana.
/// It is display-only: callers must not seal it as a stable bunsetsu.
fn stable_aligned_literal_suffix_fallback(
    dictionary: &Dictionary,
    reading: &str,
    stable_surface: Option<&str>,
    best: &Conversion,
    runner_up: &Conversion,
) -> Option<Conversion> {
    let stable_surface = stable_surface?;
    let mut prefix_reading_bytes = 0;
    let mut prefix_surface = String::new();
    for (left, right) in best.segments.iter().zip(&runner_up.segments) {
        if left.reading != right.reading || left.surface != right.surface {
            break;
        }
        prefix_reading_bytes += left.reading.len();
        prefix_surface.push_str(&left.surface);
    }
    if prefix_reading_bytes == 0
        || prefix_reading_bytes == reading.len()
        || prefix_surface.chars().count() < 2
        || prefix_surface == reading[..prefix_reading_bytes]
    {
        return None;
    }

    let mut expected = String::with_capacity(prefix_surface.len() + reading.len());
    expected.push_str(&prefix_surface);
    expected.push_str(&reading[prefix_reading_bytes..]);
    if common_prefix_characters(stable_surface, &expected)
        <= common_prefix_characters(stable_surface, reading)
        || (contains_decimal_digit(&expected) && !contains_decimal_digit(stable_surface))
    {
        return None;
    }
    lattice_fallback_path(dictionary, reading, &expected, best.cost)
}

fn common_prefix_characters(left: &str, right: &str) -> usize {
    left.chars()
        .zip(right.chars())
        .take_while(|(left, right)| left == right)
        .count()
}

fn contains_decimal_digit(surface: &str) -> bool {
    surface
        .chars()
        .any(|character| character.is_ascii_digit() || matches!(character, '０'..='９'))
}

pub(crate) fn conversion_ends_bunsetsu(conversion: &Conversion) -> bool {
    let Some(last) = conversion.segments.last() else {
        return false;
    };
    last.reading == last.surface && is_bunsetsu_particle(&last.reading)
}

fn is_bunsetsu_particle(reading: &str) -> bool {
    matches!(
        reading,
        "は" | "が"
            | "や"
            | "を"
            | "に"
            | "へ"
            | "と"
            | "で"
            | "も"
            | "の"
            | "から"
            | "まで"
            | "より"
            | "こそ"
            | "さえ"
            | "しか"
            | "だけ"
            | "ほど"
            | "って"
    )
}
