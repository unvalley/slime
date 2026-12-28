//! Compare only close alternatives to the first-pass winner. Training
//! and inference use the same feature layout and the same path search.
use super::{Counts, SentenceModel};

type Features = [f32; 64];
const DEPTH: usize = 6;
const SPLITS: usize = DEPTH * 5;
const TREE: usize = SPLITS + 4 * (1 << DEPTH);
pub(super) const SIZE: usize = 150 * TREE;

pub(super) fn valid(bytes: &[u8]) -> bool {
    bytes.len() == SIZE
        && bytes.as_chunks::<TREE>().0.iter().all(|tree| {
            tree[..SPLITS]
                .as_chunks::<5>()
                .0
                .iter()
                .all(|&[k, a, b, c, d]| k < 64 && f32::from_le_bytes([a, b, c, d]).is_finite())
                && tree[SPLITS..]
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|&v| f32::from_le_bytes(v).is_finite())
        })
}

// Each depth of a symmetric tree has one (feature, threshold) split.
// The resulting bit mask indexes the leaf directly, without pointers.
fn margin(model: &[u8], x: &Features) -> f32 {
    let mut total = 0.;
    for tree in model.as_chunks::<TREE>().0 {
        let mut leaf = 0;
        for (depth, &[feature, a, b, c, d]) in tree[..SPLITS].as_chunks::<5>().0.iter().enumerate()
        {
            let threshold = f32::from_le_bytes([a, b, c, d]);
            leaf |= usize::from(x[usize::from(feature)] > threshold) << depth;
        }
        let i = SPLITS + 4 * leaf;
        total += f32::from_le_bytes([tree[i], tree[i + 1], tree[i + 2], tree[i + 3]]);
    }
    total
}

struct Path {
    cost: i32,
    score: f64,
    surface: String,
    stop: f32,
}

impl Path {
    #[allow(clippy::cast_precision_loss)]
    fn features(&self, model: &SentenceModel, cache: &mut Counts) -> Option<Features> {
        let mut x = [0.; 64];
        x[48..60].copy_from_slice(&slime_converter::sentence_context(&self.surface)?);
        x[0] = self.cost as f32;
        let mut prev = 0;
        let mut chars = self.surface.chars().peekable();
        while let Some(c) = chars.next() {
            let idx = match c {
                'ぁ'..='ゖ' => 2,
                'ァ'..='ヺ' | 'ー' => 3,
                '一'..='鿿' | '々' => 4,
                _ => 5,
            };
            x[1] += 1.;
            x[idx] += 1.;
            if prev != idx {
                x[idx + 4] += 1.;
            }
            if prev == 0 || chars.peek().is_none() {
                x[idx + 8] += 1.;
            }
            prev = idx;
        }
        model.measure::<false, true>(self.surface.chars(), cache, &mut x);
        model.measure::<true, true>(self.surface.chars().rev(), cache, &mut x);
        Some(x)
    }
}

impl SentenceModel {
    fn shortlist(&self, paths: Vec<(i32, String)>, cache: &mut Counts, limit: usize) -> Vec<Path> {
        let mut ranked = Vec::with_capacity(paths.len());
        for (cost, surface) in paths {
            let (left, stop) = self.likelihood::<false>(surface.chars(), cache);
            let (right, _) = self.likelihood::<true>(surface.chars().rev(), cache);
            // Offset the bias toward short kanji spellings, especially
            // for longer transliterations.
            let mut penalty = 0;
            for c in surface.chars() {
                penalty += if matches!(c, 'ァ'..='ヺ') { 350 } else { 150 };
            }
            let score = f64::from(cost) - 250. * f64::from(left + right) - f64::from(penalty);
            ranked.push(Path {
                cost,
                score,
                surface,
                stop,
            });
        }
        let cmp = |a: &Path, b: &Path| a.score.total_cmp(&b.score).then(a.cost.cmp(&b.cost));
        if ranked.len() > limit {
            ranked.select_nth_unstable_by(limit, cmp);
            ranked.truncate(limit);
        }
        ranked.sort_unstable_by(cmp);
        ranked
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    fn compare_paths(
        &self,
        ranked: &[Path],
        minimum: i32,
        cache: &mut Counts,
        mut compare: impl FnMut(usize, &Features),
    ) {
        let Some((leader, rest)) = ranked.split_first() else {
            return;
        };
        let Some(reference) = leader.features(self, cache) else {
            return;
        };
        for (i, other) in rest.iter().enumerate() {
            let Some(mut x) = other.features(self, cache) else {
                continue;
            };
            for (v, r) in x.iter_mut().zip(reference) {
                *v -= r;
            }
            // Trainer stores both the relative cost and the distance to
            // the leader, which coincide for pairwise comparisons.
            x[60] = (other.score - leader.score) as f32;
            x[61] = x[60];
            x[62] = other.cost.saturating_sub(minimum) as f32;
            compare(i + 1, &x);
        }
    }

    /// Offline training only. Compare each alternate against the leader
    /// when exactly one of them is the original spelling in public text.
    #[cfg(feature = "ranker-training")]
    pub fn training_pairs(
        &self,
        paths: Vec<(i32, String)>,
        expected: &str,
        mut emit: impl FnMut(bool, &[f32; 64]),
    ) {
        let Some(&(minimum, _)) = paths.first() else {
            return;
        };
        let mut cache = Counts::new();
        let ranked = self.shortlist(paths, &mut cache, 6);
        if ranked.len() < 2 || !ranked.iter().any(|p| p.surface == expected) {
            return;
        }
        self.compare_paths(&ranked, minimum, &mut cache, |i, x| {
            let positive = ranked[i].surface == expected;
            if x[61] > 0. && (positive || ranked[0].surface == expected) {
                emit(positive, x);
            }
        });
    }

    pub(super) fn rank(&self, paths: Vec<(i32, String)>) -> Option<(String, f32)> {
        let minimum = paths.first()?.0;
        let mut cache = Counts::new();
        let mut ranked = self.shortlist(paths, &mut cache, 4);
        let mut winner = 0;
        let first = &ranked[0];
        // Incomplete words are poor evidence. Avoid doing the expensive
        // semantic pass on speculative text in the middle of a word.
        if self.table.len() == Self::RANKED_SIZE
            && (first.stop >= -4.1 || first.surface.ends_with(super::is_live_converted_character))
        {
            let count = ranked.partition_point(|p| p.score - first.score <= 3000.);
            if count > 1 {
                let mut best = 0.4;
                self.compare_paths(&ranked[..count], minimum, &mut cache, |i, x| {
                    let confidence = margin(&self.table[Self::SIZE..], x);
                    if confidence > best {
                        winner = i;
                        best = confidence;
                    }
                });
            }
        }
        let path = ranked.swap_remove(winner);
        Some((path.surface, path.stop))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_invalid_splits_and_nonfinite_leaves() {
        let mut model = vec![0; SIZE];
        assert!(valid(&model));
        assert!(!valid(&model[1..]));
        model[0] = 64;
        assert!(!valid(&model));
        model[0] = 0;
        model[SPLITS..SPLITS + 4].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(!valid(&model));
    }

    #[test]
    fn split_order_and_strict_threshold_match_export() {
        let mut model = vec![0; SIZE];
        model[5] = 1;
        let start = SPLITS + 2 * 4;
        model[start..start + 4].copy_from_slice(&1.25_f32.to_le_bytes());
        let mut x = [0.; 64];
        assert_eq!(margin(&model, &x).to_bits(), 0_f32.to_bits());
        x[1] = 1.;
        assert_eq!(margin(&model, &x).to_bits(), 1.25_f32.to_bits());
    }
}
