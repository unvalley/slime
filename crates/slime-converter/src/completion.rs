//! Shared by the bundled dictionary compiler and supplemental layers.
//! Only index proper prefixes. A one-kana prefix has too many completions
//! to distinguish unfinished input from an independent word.
pub(crate) fn word_prefixes<'a>(
    reading: &'a str,
    surface: &str,
    word_cost: i32,
) -> impl Iterator<Item = &'a str> {
    // Expect stronger evidence the further we are from the word ending.
    let depth = match word_cost {
        ..=5_000 => 3,
        5_001..=5_500 => 2,
        5_501..=6_000 => 1,
        _ => 0,
    };
    let eligible = depth > 0
        && surface.chars().nth(1).is_some()
        && (surface.chars().all(|c| matches!(c, '一'..='鿿' | '々'))
            || surface.chars().all(|c| matches!(c, 'ァ'..='ヺ' | 'ー')))
        && reading.chars().all(|c| matches!(c, 'ぁ'..='ゖ' | 'ー'));
    reading
        .char_indices()
        .rev()
        .take(if eligible { depth } else { 0 })
        .take_while(|(index, _)| *index >= 2 * 'あ'.len_utf8())
        .map(move |(index, _)| &reading[..index])
}
