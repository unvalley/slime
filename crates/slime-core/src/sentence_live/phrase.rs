//! Break close completion ties using evidence across the particle. Counts
//! within the predicted word alone would just repeat its frequency prior.
use super::SentenceModel;

#[derive(Clone, Copy)]
struct Support {
    pair: u128,
    short: f32,
    left: f32,
    right: Option<f32>,
}

impl Support {
    fn better_than(self, first: Self) -> bool {
        if self.pair == first.pair {
            // 盛り上がり vs 盛り合わせ needs one more character. Never
            // promote a longer extension merely because its base is short.
            return matches!((self.right, first.right), (Some(a), Some(b)) if a >= 24. && a > 8. * b);
        }
        // Require independent support from the longer context as well.
        self.short >= 100.
            && self.short > 8. * first.short
            && self.left >= 10.
            && self.left > 8. * first.left
    }
}

impl SentenceModel {
    // Count only n-grams spanning the proposed split. The unigram
    // frequency of either side does not establish a compound.
    pub(crate) fn join_count(&self, lead: &str, word: &str) -> f32 {
        self.boundary_count(lead, word, 2)
    }

    // A common base (大学) says little about an extension (大学生).
    // Count the next character too before offering a longer compound.
    pub(crate) fn compound_count(&self, lead: &str, word: &str) -> f32 {
        let hits = self.boundary_count(lead, word, 3);
        // A five-character model can also see the fourth character
        // with a shorter left history. Reject unsupported extensions.
        if hits >= 32. && word.chars().nth(3).is_some() && self.boundary_count(lead, word, 4) == 0.
        {
            return 0.;
        }
        hits
    }

    fn boundary_count(&self, lead: &str, word: &str, width: usize) -> f32 {
        let mut key = 0_u128;
        let mut len = 0;
        for c in lead.chars().rev().take(2.min(5 - width)) {
            if u32::from(c) > 0xffff {
                return 0.;
            }
            key |= u128::from(c) << (16 * len);
            len += 1;
        }
        if len == 0 {
            return 0.;
        }
        for c in word.chars().take(width) {
            if u32::from(c) > 0xffff {
                return 0.;
            }
            key = key << 16 | u128::from(c);
            len += 1;
        }
        if len < 3 {
            return 0.;
        }
        self.lookup(Self::count_hash(key))
    }

    fn phrase_support(&self, lead: &str, word: &str) -> Option<Support> {
        let mut chars = lead.chars().rev().map(u128::from);
        let (particle, last, prev) = (chars.next()?, chars.next()?, chars.next()?);
        let mut noun = word.chars().map(u128::from);
        let (start, next) = (noun.next()?, noun.next()?);
        if (particle | last | prev | start | next) > 0xffff {
            return None;
        }
        let pair = start << 16 | next;
        let key = last << 48 | particle << 32 | pair;
        Some(Support {
            pair,
            short: self.lookup(Self::count_hash(key)),
            left: self.lookup(Self::count_hash(prev << 64 | key)),
            right: noun
                .next()
                .filter(|&c| c <= 0xffff)
                .map(|c| self.lookup(Self::count_hash(key << 16 | c))),
        })
    }

    pub(crate) fn confirms_noun(&self, lead: &str, word: &str) -> bool {
        self.phrase_support(lead, word)
            .is_some_and(|s| s.left >= 32. && s.right.is_none_or(|hits| hits > 0.))
    }

    pub(crate) fn rank_phrase(&self, lead: &str, menu: &mut [String]) {
        let support = |item: &str| self.phrase_support(lead, item.strip_prefix(lead)?);
        let Some(first) = menu.first().and_then(|s| support(s)) else {
            return;
        };
        if let Some(index) = menu[1..]
            .iter()
            .position(|item| support(item).is_some_and(|next| next.better_than(first)))
        {
            menu[..=index + 1].rotate_right(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Support;

    #[test]
    fn a_single_frequent_fragment_does_not_override_the_winner() {
        let first = Support {
            pair: 1,
            short: 5.,
            left: 1.,
            right: Some(0.),
        };
        let next = Support {
            pair: 2,
            short: 200.,
            ..first
        };
        assert!(!next.better_than(first));
        assert!(Support { left: 20., ..next }.better_than(first));
        assert!(
            Support {
                right: Some(40.),
                ..first
            }
            .better_than(first)
        );
        assert!(
            !Support {
                right: Some(40.),
                ..first
            }
            .better_than(Support {
                right: None,
                ..first
            })
        );
    }
}
