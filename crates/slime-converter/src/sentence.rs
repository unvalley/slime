//! Bounded full-reading search for long live compositions. Keep incoming
//! dictionary edges, not a separate K-best list for every POS. Viterbi costs
//! are lower bounds for a backward search from the end of the sentence.
use super::{
    BOS_EOS_POS_ID, ConnectionMatrix, Dictionary, EntryView, NUMERIC_START_PROTECTED, UNKNOWN_COST,
    UNKNOWN_POS_ID, guarded_cost, numeric_start_states, synthetic_entries_by_start,
};
use bumpalo::Bump;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashSet},
};

#[derive(Clone, Copy)]
struct Edge<'a> {
    start: usize,
    word: EntryView<'a>,
    best: i32,
}

#[derive(Default)]
struct Column<'a> {
    edges: Vec<Edge<'a>>,
    states: Vec<(u16, i32)>,
}

impl Column<'_> {
    fn cost(&self, left: u16, matrix: ConnectionMatrix) -> i32 {
        self.states
            .iter()
            .map(|&(right, cost)| cost.saturating_add(matrix.cost(right, left)))
            .min()
            .unwrap_or(i32::MAX)
    }
}

impl Dictionary {
    /// Slime's compound layer supplies domain vocabulary that is easily
    /// outvoted by frequencies from general text. Only honor a compound
    /// when both its reading and its selected spelling are already present.
    #[must_use]
    pub fn uses_bundled_compound(reading: &str, surface: &str) -> bool {
        static COMPOUNDS: std::sync::OnceLock<Vec<(&str, &str)>> = std::sync::OnceLock::new();
        COMPOUNDS
            .get_or_init(|| {
                include_str!("../data/slime-compounds.tsv")
                    .lines()
                    .filter_map(|line| {
                        let mut fields = line.split('\t');
                        Some((fields.next()?, fields.next()?))
                    })
                    .collect()
            })
            .iter()
            .any(|&(kana, word)| reading.contains(kana) && surface.contains(word))
    }

    /// A single dictionary word spanning several kana provides stronger
    /// evidence of a boundary than two independently converted fragments.
    #[must_use]
    pub fn has_sentence_word_tail(&self, reading: &str, surface: &str) -> bool {
        reading.char_indices().rev().skip(2).take(6).any(|(i, _)| {
            let tail = &reading[i..];
            let mut found = false;
            self.for_each_prefix(tail, |n, w| {
                if n == tail.len() && surface.ends_with(w.surface) {
                    found = true;
                }
            });
            found
        })
    }

    #[must_use]
    /// Lowest-cost distinct surfaces for the live sentence scorer. Return
    /// an empty list when the ordinary incremental path should be used.
    pub fn sentence_paths(&self, reading: &str, limit: usize) -> Vec<(i32, String)> {
        if !self.uses_connection_costs || !(1..=256).contains(&reading.len()) || limit == 0 {
            return Vec::new();
        }
        let matrix = ConnectionMatrix::bundled();
        let arena = Bump::new();
        let synth =
            synthetic_entries_by_start(self, reading, &arena, self.katakana_run_character_cost);
        let mut numeric = numeric_start_states(reading, &synth);
        let mut cols: Vec<Column> = (0..=reading.len()).map(|_| Column::default()).collect();
        cols[0].states.push((BOS_EOS_POS_ID, 0));
        let mut cache = Vec::new();
        let mut words = Vec::new();
        for (start, ch) in reading.char_indices() {
            cache.clear();
            let (before, after) = cols.split_at_mut(start + 1);
            words.clear();
            self.for_each_prefix_guarding_numeric_starts(reading, start, &mut numeric, |n, w| {
                words.push((n, w));
            });
            for s in &synth[start] {
                words.push((
                    s.end - start,
                    EntryView {
                        surface: s.surface,
                        left_id: s.left_id,
                        right_id: s.right_id,
                        word_cost: guarded_cost(s, numeric[start] == NUMERIC_START_PROTECTED),
                    },
                ));
            }
            words.push((
                ch.len_utf8(),
                EntryView {
                    surface: &reading[start..start + ch.len_utf8()],
                    left_id: UNKNOWN_POS_ID,
                    right_id: UNKNOWN_POS_ID,
                    word_cost: UNKNOWN_COST,
                },
            ));
            for &(len, word) in &words {
                let cost = if let Some(&(_, v)) = cache.iter().find(|&&(id, _)| id == word.left_id)
                {
                    v
                } else {
                    let v = before[start].cost(word.left_id, matrix);
                    cache.push((word.left_id, v));
                    v
                };
                let best = cost.saturating_add(word.word_cost);
                let col = &mut after[len - 1];
                if let Some((_, c)) = col.states.iter_mut().find(|(id, _)| *id == word.right_id) {
                    *c = (*c).min(best);
                } else {
                    col.states.push((word.right_id, best));
                }
                col.edges.push(Edge { start, word, best });
            }
        }
        enumerate(&cols, matrix, limit.min(80))
    }
}

fn enumerate(cols: &[Column<'_>], matrix: ConnectionMatrix, limit: usize) -> Vec<(i32, String)> {
    let mut result = Vec::new();
    let mut heap = BinaryHeap::new();
    let mut seen = HashSet::new();
    let last = cols.len() - 1;
    let best = cols[last].cost(BOS_EOS_POS_ID, matrix);
    heap.push(Reverse((best, last, BOS_EOS_POS_ID, 0_i32, String::new())));
    for _ in 0..4096 {
        let Some(Reverse((bound, pos, next, cost, suffix))) = heap.pop() else {
            break;
        };
        if pos == 0 {
            if result.iter().all(|(_, s)| s != &suffix) {
                result.push((bound, suffix));
                if result.len() == limit {
                    break;
                }
            }
            continue;
        }
        if !seen.insert((pos, next, suffix.clone())) {
            continue;
        }
        for edge in &cols[pos].edges {
            let rest = cost.saturating_add(matrix.cost(edge.word.right_id, next));
            let estimate = edge.best.saturating_add(rest);
            if estimate > best.saturating_add(4200) {
                continue;
            }
            // Also bound queued alternatives for highly ambiguous input.
            if heap.len() >= 16_384 {
                return result;
            }
            let mut s = String::with_capacity(edge.word.surface.len() + suffix.len());
            s.push_str(edge.word.surface);
            s.push_str(&suffix);
            heap.push(Reverse((
                estimate,
                edge.start,
                edge.word.left_id,
                rest.saturating_add(edge.word.word_cost),
                s,
            )));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_reading_preserves_best_cost_and_unique_order() {
        let dictionary = Dictionary::bundled();
        for reading in [
            "まんぞくいくしあがりだった",
            "おみせでかいものをする",
            "はしでたべる",
        ] {
            let paths = dictionary.sentence_paths(reading, 12);
            let original = dictionary.convert_n_best(reading, 1);
            assert_eq!(original[0].cost, paths[0].0, "{reading}");
            assert_eq!(original[0].surface, paths[0].1, "{reading}");
            assert!((2..=12).contains(&paths.len()));
            assert!(paths.windows(2).all(|v| v[0].0 <= v[1].0));
            assert_eq!(
                paths.iter().map(|p| &p.1).collect::<HashSet<_>>().len(),
                paths.len()
            );
        }
    }

    #[test]
    fn known_compounds_require_both_the_reading_and_spelling() {
        assert!(Dictionary::uses_bundled_compound(
            "にほんごのへんかんせいど",
            "日本語の変換精度"
        ));
        assert!(!Dictionary::uses_bundled_compound(
            "にほんごのへんかんせいど",
            "日本語の変換制度"
        ));
        assert!(!Dictionary::uses_bundled_compound("せいど", "制度"));
    }

    #[test]
    fn search_rejects_unsupported_or_unbounded_requests() {
        let dictionary = Dictionary::bundled();
        assert_eq!(dictionary.sentence_paths("", 10), []);
        assert_eq!(dictionary.sentence_paths("かな", 0), []);
        assert_eq!(dictionary.sentence_paths(&"あ".repeat(86), 1), []);
        assert_eq!(Dictionary::new(vec![]).sentence_paths("かな", 1), []);
    }
}
