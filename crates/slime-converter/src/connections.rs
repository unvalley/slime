//! Read-only POS costs shared by the sentence and incremental lattices.
use super::INVALID_CONNECTION_COST;

#[derive(Clone, Copy, Debug)]
pub(super) struct ConnectionMatrix;

impl ConnectionMatrix {
    pub(super) fn bundled() -> Self {
        Self
    }

    #[expect(
        clippy::unused_self,
        reason = "Option<ConnectionMatrix> selects connected scoring without passing table pointers"
    )]
    #[inline]
    pub(super) fn cost(self, right_id: u16, left_id: u16) -> i32 {
        const SIZE: usize = match usize::from_str_radix(env!("SLIME_CONNECTION_SIZE"), 10) {
            Ok(n) => n,
            Err(_) => panic!("invalid connection size"),
        };
        const BLOCKS: &[[u8; 12]] =
            include_bytes!(concat!(env!("OUT_DIR"), "/connection-blocks.bin"))
                .as_chunks::<12>()
                .0;
        const VALUES: &[[u8; 2]] =
            include_bytes!(concat!(env!("OUT_DIR"), "/connection-values.bin"))
                .as_chunks::<2>()
                .0;
        let (right, left) = (usize::from(right_id), usize::from(left_id));
        if right >= SIZE || left >= SIZE {
            return INVALID_CONNECTION_COST;
        }
        let block = &BLOCKS[(left / 64) * SIZE + right];
        let mask = u64::from_le_bytes(block[..8].try_into().unwrap());
        let bit = 1_u64 << (left % 64);
        // An absent bit uses the row default. Otherwise the count of
        // lower set bits gives the position among this block's costs.
        let index = if mask & bit == 0 {
            right
        } else {
            let base = u32::from_le_bytes(block[8..].try_into().unwrap());
            (base + (mask & (bit - 1)).count_ones()) as usize
        };
        i32::from(u16::from_le_bytes(VALUES[index]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_connection_costs_match_the_source_matrix() {
        let data = include_bytes!("../data/mozc-connection.bin");
        let n = u16::from_le_bytes([data[4], data[5]]);
        let (offsets, rest) = data[8..].split_at((usize::from(n) + 1) * 4);
        let (defaults, entries) = rest.split_at(usize::from(n) * 2);
        let matrix = ConnectionMatrix::bundled();
        for right in 0..n {
            let row = usize::from(right);
            let default = u16::from_le_bytes(defaults[2 * row..2 * row + 2].try_into().unwrap());
            let mut costs = vec![default; usize::from(n)];
            let offset = |i: usize| {
                u32::from_le_bytes(offsets[i * 4..i * 4 + 4].try_into().unwrap()) as usize * 4
            };
            for &[l, h, a, b] in entries[offset(row)..offset(row + 1)].as_chunks::<4>().0 {
                costs[usize::from(u16::from_le_bytes([l, h]))] = u16::from_le_bytes([a, b]);
            }
            for left in 0..n {
                assert_eq!(
                    matrix.cost(right, left),
                    i32::from(costs[usize::from(left)]),
                    "{right}/{left}"
                );
            }
        }
        for invalid in [n, u16::MAX] {
            assert_eq!(matrix.cost(invalid, 0), INVALID_CONNECTION_COST);
            assert_eq!(matrix.cost(0, invalid), INVALID_CONNECTION_COST);
        }
    }
}
