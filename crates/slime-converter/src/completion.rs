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

/// Shared by the cold-start suggestion index and the runtime entry filter.
/// Region and general proper nouns have separate cost distributions from
/// common nouns. Exclude given and family names and very short prefixes.
pub(crate) fn eligible(pos: u16, surface: &str, cost: i32, short: bool) -> bool {
    if cost > 8_000 {
        return false;
    }
    // A lexicalized adverb can look like a noun + particle while
    // incomplete. Index the strong mixed-script entries as well.
    if pos == 12 {
        return cost <= 3800
            && surface.contains('の')
            && surface.contains(|c| matches!(c, '一'..='鿿'));
    }
    let heading = pos == 2639 && surface.starts_with('第');
    let proper = matches!(pos, 1920 | 1924..=1928);
    if !heading && !proper && !matches!(pos, 1841 | 1851 | 1931 | 1929) {
        return false;
    }
    let loanword = surface.chars().all(|c| matches!(c, 'ァ'..='ヺ' | 'ー'));
    if short && (proper || cost > 4200 || !(heading || loanword)) {
        return false;
    }
    if proper && surface.chars().count() < 3 {
        return false;
    }
    // Only admit less frequent entries when the spelling is unambiguous
    // in script. Keep mixed-script fragments and rare short names out.
    if secondary(pos, surface, cost) {
        let compound = surface.split_once('の').is_some_and(|(lead, tail)| {
            [lead, tail].iter().all(|word| {
                word.chars().count() >= 2 && word.chars().all(|c| matches!(c, '一'..='鿿'))
            })
        });
        return !short
            && !heading
            && (loanword
                || compound
                || surface.chars().count() >= 2
                    && surface.chars().all(|c| matches!(c, '一'..='鿿')));
    }
    heading
        || loanword
        || surface
            .chars()
            .filter(|c| matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}'))
            .nth(1)
            .is_some()
}

/// Additional candidates fill empty slots only. A narrow prefix is not
/// enough evidence to let uncommon entries displace ordinary suggestions.
pub(crate) fn secondary(pos: u16, surface: &str, cost: i32) -> bool {
    (matches!(pos, 1920 | 1924..=1928) && cost > 4000)
        || cost > 7000
        || (cost > 5500 && surface.chars().count() < 4)
}
