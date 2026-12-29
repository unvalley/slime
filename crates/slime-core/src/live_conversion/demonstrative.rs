//! Keep a visible determiner available while its noun is still being typed.
use super::{Conversion, Decision, Dictionary, MINIMUM_COST_MARGIN, Surface};

// Bound the backwards scan even for a long unsegmented composition.
const MAX_NOUN_KANA: usize = 8;
const KANA_SPELLING_MARGIN: i32 = 100;

fn split(reading: &str) -> Option<(&str, &str, &str)> {
    let (i, _) = reading
        .char_indices()
        .rev()
        .take(MAX_NOUN_KANA + 1)
        .find(|&(_, c)| c == 'の')?;
    let (start, c) = reading[..i].char_indices().next_back()?;
    if !matches!(c, 'こ' | 'そ' | 'あ' | 'ど') {
        return None;
    }
    let end = i + 'の'.len_utf8();
    Some((&reading[..start], &reading[start..end], &reading[end..]))
}

// このまし can continue into either 好ましい or このマシン.
fn crosses_stem(dictionary: &Dictionary, best: &Conversion, shown: &str, marker: &str) -> bool {
    best.surface.strip_prefix(shown).is_some_and(|rest| {
        best.segments.iter().any(|s| {
            s.reading.starts_with(marker)
                && rest.starts_with(&s.surface)
                && dictionary.is_predicate_stem(&s.reading, &s.surface)
        })
    })
}

// Keep the existing stability thresholds for standalone compounds. Only
// relax the short-word gate if competing paths disagree about the boundary.
fn reconsider_noun(paths: &[Conversion], tail: &str) -> bool {
    let [best, other, ..] = paths else {
        return false;
    };
    let close = other.cost - best.cost < MINIMUM_COST_MARGIN;
    if tail.chars().nth(2).is_none() {
        return tail.ends_with('ん')
            || other.cost - best.cost < MINIMUM_COST_MARGIN / 3
            // あの doubles as a hesitation. An independent noun following
            // it resolves that ambiguity when the local margin is clear.
            || (best.segments.first().is_some_and(|s|s.surface=="あの") && !close)
            || other.segments.last().is_some_and(|n| {
                n.reading == tail
                    && (best.surface.ends_with(&n.surface) || n.surface != tail && close)
            });
    }
    close
        || !best.segments.last().is_some_and(|n| {
            n.surface.chars().nth(1).is_some() && n.surface.starts_with(crate::is_kanji_character)
        })
}

// Once a particle starts, keep the noun that was just confirmed.
// Include prefixes of multi-kana particles so から does not flicker on か.
fn confirmed_particle(dictionary: &Dictionary, reading: &str, shown: &str) -> bool {
    reading.char_indices().rev().take(2).any(|(i, _)| {
        let (base, part) = reading.split_at(i);
        if !super::is_bunsetsu_particle(part) && !matches!(part, "か" | "ま" | "よ") {
            return false;
        }
        let Some((head, marker, tail)) = split(base) else {
            return false;
        };
        let Some((lead, noun)) = shown.strip_suffix(part).and_then(|s| s.rsplit_once(marker))
        else {
            return false;
        };
        !head.is_empty()
            && dictionary.is_discourse_lead(head, lead)
            && dictionary.is_attributive_noun(tail, noun)
    })
}

fn extend_noun(
    dictionary: &Dictionary,
    reading: &str,
    previous: &str,
    best: &Conversion,
) -> Option<Decision> {
    let last = reading.chars().next_back()?;
    if !(crate::is_live_boundary_particle_character(last)
        || matches!(last, 'か' | 'ま' | 'よ' | 'ら' | 'り'))
        || !previous.contains('の')
        || best.surface.starts_with(previous)
    {
        return None;
    }
    let text = format!("{previous}{last}");
    confirmed_particle(dictionary, reading, &text).then_some(Decision::Confident(Surface {
        text,
        ends_bunsetsu: crate::is_live_boundary_particle_character(last)
            || reading.ends_with("から"),
        prefix_fragile: false,
    }))
}

// A weak inflected fragment like 増し is not a complete noun.
fn unfinished_stem(dictionary: &Dictionary, best: &Conversion, tail: &str) -> bool {
    best.segments.last().is_some_and(|n| {
        n.reading == tail
            && n.surface != tail
            && n.surface.ends_with(crate::is_hiragana)
            && dictionary.has_word_completion(tail)
            && !dictionary.is_attributive_noun(tail, &n.surface)
    })
}

pub(super) fn decide(
    dictionary: &Dictionary,
    reading: &str,
    paths: &[Conversion],
    previous: Option<&str>,
) -> Option<Decision> {
    if let Some(before) = previous
        && let Some(extension) = extend_noun(dictionary, reading, before, paths.first()?)
    {
        return Some(extension);
    }
    let (lead, marker, tail) = split(reading)?;
    let (end, _) = tail.char_indices().next_back()?;
    let before = previous.unwrap_or(&reading[..reading.len() - tail.len() + end]);
    let best = paths.first()?;
    let visible = before.rsplit_once(marker).map(|(s, _)| s);
    let discourse = visible.filter(|s| !lead.is_empty() && dictionary.is_discourse_lead(lead, s));
    let short = tail.chars().nth(2).is_none();
    let changed_marker = visible.is_some_and(|shown| {
        !best
            .surface
            .strip_prefix(shown)
            .is_some_and(|rest| rest.starts_with(marker))
    });
    if let Some(shown) = visible
        && short
        && changed_marker
        && before
            .strip_suffix(&tail[..end])
            .is_some_and(|s| s.ends_with(marker))
        && ((discourse.is_some() && end == 0) || crosses_stem(dictionary, best, shown, marker))
    {
        return Some(Decision::ProtectedLiteral(format!("{shown}{marker}{tail}")));
    }

    // Do not reopen an unambiguous prefix or reanalyse an unrelated clause.
    // A provisional ん cannot turn an established kanji into a loanword.
    if end == 0
        || !lead.is_empty() && discourse.is_none() && (previous.is_none() || visible.is_some())
        || tail.ends_with('ん')
            && before.ends_with(crate::is_kanji_character)
            && best.surface.ends_with('ン')
    {
        return None;
    }
    if lead.is_empty() && visible.is_some() && !changed_marker && !reconsider_noun(paths, tail) {
        return None;
    }
    let (shown, aligned) = if let Some(lead) = discourse {
        (lead, None)
    } else {
        let (prefix, noun) = aligned_noun(paths, marker, tail)?;
        let shown = visible
            .filter(|s| lead.is_empty() == s.is_empty())
            .or_else(|| before.starts_with(prefix).then_some(prefix))?;
        (shown, Some(noun))
    };
    // Compare the noun in its local context. A close runner-up that
    // differs only in the lead (あと / 後) says nothing about the noun.
    let local;
    let ranked = if lead.is_empty() {
        paths
    } else {
        local = dictionary.convert_n_best(&reading[lead.len()..], 2);
        &local
    };
    let fallback = || {
        (discourse.is_some()
            && changed_marker
            && (short || !best.surface.starts_with(shown))
            && dictionary.has_word_completion(tail))
        .then(|| Decision::ProtectedLiteral(format!("{shown}{marker}{tail}")))
    };
    if short && discourse.is_some() && unfinished_stem(dictionary, best, tail) {
        return Some(Decision::ProtectedLiteral(format!("{shown}{marker}{tail}")));
    }
    let Some((winner, noun)) = local_noun(dictionary, ranked, &reading[lead.len()..], marker, tail)
    else {
        return fallback();
    };
    if short
        && tail.ends_with('ん')
        && noun.chars().count() == 1
        && !dictionary.is_common_counter(tail, noun)
    {
        return None;
    }
    if !dictionary.is_attributive_noun(tail, noun) {
        if discourse.is_some()
            && (short
                && !noun.ends_with('ー')
                && crate::is_katakana_character(noun.chars().next()?)
                || !short && noun.chars().all(crate::is_kanji_character))
            && dictionary.has_word_completion(tail)
        {
            return Some(Decision::ProtectedLiteral(format!("{shown}{marker}{tail}")));
        }
        return fallback();
    }
    if aligned.is_some_and(|n| n != noun && n != tail) {
        return None;
    }
    if competing_noun(dictionary, ranked, winner, tail, noun) {
        return None;
    }
    let mut surface = Surface::from_conversion(winner);
    surface.text.insert_str(0, shown);
    Some(Decision::StableExtension(surface))
}

fn competing_noun(
    dictionary: &Dictionary,
    ranked: &[Conversion],
    winner: &Conversion,
    tail: &str,
    noun: &str,
) -> bool {
    ranked.get(1).is_some_and(|other| {
        other.cost - winner.cost < MINIMUM_COST_MARGIN
            && other.segments.last().is_some_and(|n| {
                n.reading == tail
                    && n.surface != noun
                    && dictionary.is_attributive_noun(tail, &n.surface)
            })
    })
}

// Require an actual determiner on a competitive path before splitting
// inside a phrase. The kana alone can also be part of 男の or ここの.
fn aligned_noun<'a>(
    paths: &'a [Conversion],
    marker: &str,
    tail: &str,
) -> Option<(&'a str, &'a str)> {
    paths.iter().find_map(|p| {
        let [.., m, n] = p.segments.as_slice() else {
            return None;
        };
        if m.reading != marker || m.surface != marker || n.reading != tail {
            return None;
        }
        Some((
            p.surface.strip_suffix(&n.surface)?.strip_suffix(marker)?,
            n.surface.as_str(),
        ))
    })
}

fn local_noun<'a>(
    dictionary: &Dictionary,
    ranked: &'a [Conversion],
    reading: &str,
    marker: &str,
    tail: &str,
) -> Option<(&'a Conversion, &'a str)> {
    let best = ranked.first()?;
    // Prefer a nearly tied noun spelling to the same phrase in plain kana.
    let winner=ranked.get(1).filter(|other|
        best.surface==reading && other.cost-best.cost<KANA_SPELLING_MARGIN
        && matches!(other.segments.as_slice(),[m,n] if m.surface==marker && dictionary.is_attributive_noun(tail,&n.surface))
    ).unwrap_or(best);
    let [m, n] = winner.segments.as_slice() else {
        return None;
    };
    (m.surface == marker && n.reading == tail).then_some((winner, n.surface.as_str()))
}

// Require a complete boundary on both sides. The final どの in
// などの / ほどの is not a determiner and must not close the menu.
fn complete_noun(dictionary: &Dictionary, reading: &str, shown: &str) -> bool {
    let Some((head, marker, tail)) = split(reading) else {
        return false;
    };
    let Some((lead, noun)) = shown.rsplit_once(marker) else {
        return false;
    };
    (head.is_empty() && lead.is_empty() || dictionary.is_discourse_lead(head, lead))
        && dictionary.is_attributive_noun(tail, noun)
}

// Only retire an old sentence preview when the context up to the
// noun is unchanged. Earlier kana may already be converted (確かに).
pub(crate) fn completes_visible_noun(
    dictionary: &Dictionary,
    reading: &str,
    shown: &str,
    previous: &str,
) -> bool {
    let Some((_, marker, _)) = split(reading) else {
        return false;
    };
    let Some((lead, _)) = shown.rsplit_once(marker) else {
        return false;
    };
    previous
        .strip_prefix(lead)
        .is_some_and(|s| s.starts_with(marker))
        && complete_noun(dictionary, reading, shown)
}

// A lone n can still introduce に or の after a temporal noun.
// Do not flash a loanword in この際に while n is unresolved.
pub(crate) fn may_take_particle(dictionary: &Dictionary, reading: &str, shown: &str) -> bool {
    split(reading).is_some_and(|(head, marker, tail)| {
        shown
            .strip_suffix(tail)
            .and_then(|s| s.strip_suffix(marker))
            .is_some_and(|lead| {
                (head.is_empty() && lead.is_empty() || dictionary.is_discourse_lead(head, lead))
                    && dictionary.has_adverbial_noun(tail)
            })
    })
}

pub(crate) fn complete(dictionary: &Dictionary, reading: &str, shown: &str) -> bool {
    complete_noun(dictionary, reading, shown)
        || reading.chars().next_back().is_some_and(|ch| {
            crate::is_live_boundary_particle_character(ch)
                && shown.strip_suffix(ch).is_some_and(|base| {
                    complete_noun(dictionary, &reading[..reading.len() - ch.len_utf8()], base)
                })
        })
}

pub(crate) fn breaks_boundary(
    dictionary: &Dictionary,
    reading: &str,
    shown: &str,
    proposal: &str,
) -> bool {
    if shown.contains('の')
        && confirmed_particle(dictionary, reading, shown)
        && !proposal.starts_with(shown)
        && !shown
            .rsplit_once('の')
            .is_some_and(|(_, tail)| proposal.ends_with(tail) && proposal.contains('の'))
    {
        return true;
    }
    let Some((head, marker, tail)) = split(reading) else {
        return false;
    };
    let Some((lead, noun)) = shown.rsplit_once(marker) else {
        return false;
    };
    if !(head.is_empty() && lead.is_empty() || dictionary.is_discourse_lead(head, lead)) {
        return false;
    }
    // A new spelling may still be a real noun. A split into
    // unrelated fragments (研究 → 件きゅう) is not an improvement.
    if let Some((_, alt)) = proposal.rsplit_once(marker) {
        return alt != noun
            && !head.is_empty()
            && dictionary.is_attributive_noun(tail, noun)
            && !dictionary.is_attributive_noun(tail, alt);
    }
    dictionary.is_attributive_noun(tail, noun)
        || (tail == noun
            && tail.chars().nth(2).is_none()
            && proposal.strip_prefix(lead).is_some_and(|s| {
                dictionary
                    .is_predicate_stem(&reading[reading.len() - marker.len() - tail.len()..], s)
            }))
}
