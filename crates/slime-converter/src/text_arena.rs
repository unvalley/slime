//! Append-only storage for strings borrowed by a single conversion lattice.
use std::cell::RefCell;

#[derive(Default)]
pub(crate) struct TextArena {
    chunks: RefCell<Vec<Vec<u8>>>,
}

impl TextArena {
    pub(crate) fn alloc_str(&self, text: &str) -> &str {
        self.join(text, "")
    }

    pub(crate) fn join(&self, left: &str, right: &str) -> &str {
        let len = left.len().checked_add(right.len()).expect("surface length");
        let mut chunks = self.chunks.borrow_mut();
        if chunks
            .last()
            .is_none_or(|chunk| chunk.capacity() - chunk.len() < len)
        {
            chunks.push(Vec::with_capacity(len.max(1024)));
        }
        let chunk = chunks.last_mut().expect("allocated chunk");
        let start = chunk.len();
        let spare = &mut chunk.spare_capacity_mut()[..len];
        let (head, tail) = spare.split_at_mut(left.len());
        head.write_copy_of_slice(left.as_bytes());
        tail.write_copy_of_slice(right.as_bytes());
        let data = spare.as_ptr().cast::<u8>();
        // SAFETY: This range was initialized with two complete UTF-8 strings.
        // Chunks never grow past capacity or move their backing buffers, and
        // future writes borrow only the uninitialized tail. Slices expire
        // before the arena can be dropped.
        unsafe {
            chunk.set_len(start + len);
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(data, len))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TextArena;

    #[test]
    fn earlier_surfaces_survive_growth_and_can_be_reused() {
        let arena = TextArena::default();
        let first = arena.join("追加", "候補");
        let second = arena.join(first, "です");
        for _ in 0..64 {
            let large = arena.join(second, &"あ".repeat(512));
            assert_eq!(large.len(), second.len() + 3 * 512);
        }
        assert_eq!(first, "追加候補");
        assert_eq!(second, "追加候補です");
        assert_eq!(arena.alloc_str(""), "");
    }
}
