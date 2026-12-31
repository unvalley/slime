//! Immutable keys shared by in-memory dictionaries and corpus tools.
use std::{
    borrow::Borrow,
    cmp::Ordering,
    fmt,
    hash::{Hash, Hasher},
    ops::Deref,
};

// Leave one byte for the discriminant and one for the byte length. A pair
// of keys and the POS/cost fields still fit in one cache line.
const CAPACITY: usize = 22;

#[derive(Clone)]
enum Storage {
    Inline { len: u8, bytes: [u8; CAPACITY] },
    Long(Box<str>),
}

#[derive(Clone)]
pub struct DictionaryText(Storage);

impl DictionaryText {
    #[must_use]
    pub fn as_str(&self) -> &str {
        match &self.0 {
            Storage::Long(text) => text,
            Storage::Inline { len, bytes } => {
                // SAFETY: The private constructor copies a complete UTF-8
                // string. No mutable access to the stored bytes is exposed.
                unsafe { std::str::from_utf8_unchecked(&bytes[..usize::from(*len)]) }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn is_heap_allocated(&self) -> bool {
        matches!(self.0, Storage::Long(_))
    }
}

impl From<&str> for DictionaryText {
    fn from(text: &str) -> Self {
        if text.len() > CAPACITY {
            return Self(Storage::Long(text.into()));
        }
        let mut bytes = [0; CAPACITY];
        bytes[..text.len()].copy_from_slice(text.as_bytes());
        Self(Storage::Inline {
            len: u8::try_from(text.len()).unwrap(),
            bytes,
        })
    }
}

impl From<String> for DictionaryText {
    fn from(value: String) -> Self {
        if value.len() > CAPACITY {
            Self(Storage::Long(value.into_boxed_str()))
        } else {
            Self::from(value.as_str())
        }
    }
}

impl From<&String> for DictionaryText {
    fn from(value: &String) -> Self {
        Self::from(value.as_str())
    }
}

impl Deref for DictionaryText {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}
impl AsRef<str> for DictionaryText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}
impl Borrow<str> for DictionaryText {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}
impl Hash for DictionaryText {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.as_str().hash(state);
    }
}
impl<T: AsRef<str> + ?Sized> PartialEq<T> for DictionaryText {
    fn eq(&self, other: &T) -> bool {
        self.as_str() == other.as_ref()
    }
}
impl Eq for DictionaryText {}
impl PartialOrd for DictionaryText {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for DictionaryText {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}
impl fmt::Debug for DictionaryText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}
impl fmt::Display for DictionaryText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self.as_str(), f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_and_long_keys_borrow_and_sort_as_utf8() {
        let text = [
            "漢字",
            "",
            "あいうえおかきa",
            "あいうえおかきく",
            "z",
            "a\\0",
            "👨‍👩‍👧‍👦",
        ];
        let entries = text.map(DictionaryText::from);
        assert!(!entries[2].is_heap_allocated());
        assert!(entries[3].is_heap_allocated());
        let keys = std::collections::HashSet::from(entries.clone());
        for s in text {
            assert_eq!(keys.get(s), Some(&DictionaryText::from(s.to_owned())));
        }
        let mut expected = text;
        expected.sort_unstable();
        let mut actual = entries;
        actual.sort_unstable();
        assert_eq!(actual, expected);
    }
}
