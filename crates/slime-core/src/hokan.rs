//! Resolve ほかん using the adjacent words, whether they are still being
//! composed (kana) or already committed on either side of the cursor.
use super::{Dictionary, SlimeEngine};

const READING: &str = "ほかん";
const COMPLETION: &str = "補完";
const STORAGE: &str = "保管";
const INTERPOLATION: &str = "補間";

#[rustfmt::skip]
const LEFT: &[(&str, &[&str])] = &[
    (INTERPOLATION, &[
        "線形", "せんけい", "スプライン", "すぷらいん", "画素", "がそ",
        "フレーム", "ふれーむ", "画像", "がぞう", "多項式", "たこうしき",
        "曲線", "きょくせん",
    ]),
    (COMPLETION, &[
        "IME", "ime", "入力", "にゅうりょく", "変換", "へんかん",
        "予測", "よそく", "自動", "じどう", "コード", "こーど",
        "単語", "たんご", "文字", "もじ", "文字列", "もじれつ",
        "関数", "かんすう", "コマンド", "こまんど", "文章", "ぶんしょう",
        "日本語", "にほんご", "英語", "えいご", "スペル", "すぺる",
        "パス", "ぱす", "キーワード", "きーわーど", "テキスト", "てきすと",
        "辞書", "じしょ", "タブ", "たぶ", "Tab", "相互",
        "そうご", "候補", "こうほ", "エディタ", "えでぃた", "検索",
        "けんさく",
    ]),
    (STORAGE, &[
        "書類", "しょるい", "資料", "しりょう", "文書", "ぶんしょ",
        "データ", "でーた", "ファイル", "ふぁいる", "倉庫", "そうこ",
        "荷物", "にもつ", "車", "くるま", "冷蔵庫", "れいぞうこ",
        "貴重品", "きちょうひん", "鍵", "かぎ", "金庫", "きんこ",
        "商品", "しょうひん", "原本", "げんぽん", "記録", "きろく",
        "食品", "しょくひん", "現金", "げんきん", "写真", "しゃしん",
        "パスワード", "ぱすわーど", "長期", "ちょうき", "一時", "いちじ",
        "厳重", "げんじゅう", "安全", "あんぜん", "大切", "たいせつ",
    ]),
];

#[rustfmt::skip]
const RIGHT: &[(&str, &[&str])] = &[
    (STORAGE, &[
        "場所", "ばしょ", "期間", "きかん", "期限", "きげん",
        "庫", "方法", "ほうほう", "状態", "じょうたい", "責任",
        "せきにん", "料", "りょう", "環境", "かんきょう", "条件",
        "じょうけん",
    ]),
    (COMPLETION, &[
        "精度", "せいど", "機能", "きのう", "候補", "こうほ",
        "変換", "へんかん", "入力", "にゅうりょく", "的中率", "てきちゅうりつ",
        "関係", "かんけい", "使う", "つかう", "出る", "でる",
        "改善", "かいぜん", "邪魔", "じゃま", "表示", "ひょうじ",
        "サジェスト", "さじぇすと", "修正", "しゅうせい", "設定", "せってい",
        "欲しい", "ほしい", "有効", "ゆうこう", "無効", "むこう",
        "性能", "せいのう", "提案", "ていあん", "うざい", "鬱陶しい",
        "うっとうしい", "オフ", "おふ", "オン", "おん",
    ]),
];

fn left_cue(left: &str) -> Option<&'static str> {
    let previous = left
        .strip_suffix(['の', 'と', 'や', 'を', 'で', 'に', '・'])
        .unwrap_or(left);
    LEFT.iter()
        .find(|(_, cues)| cues.iter().any(|cue| previous.ends_with(cue)))
        .map(|&(word, _)| word)
}

fn following(right: &str) -> &str {
    right
        .strip_prefix(['の', 'と', 'や', 'を', 'が'])
        .unwrap_or(right)
}

fn right_cue(right: &str) -> Option<&'static str> {
    let next = following(right);
    RIGHT
        .iter()
        .find(|(_, cues)| cues.iter().any(|cue| next.starts_with(cue)))
        .map(|&(word, _)| word)
}

pub(super) struct Choice {
    pub surface: String,
    pub contextual: bool,
}

pub(super) fn resolve(
    dictionary: &Dictionary,
    reading: &str,
    left: &str,
    right: &str,
) -> Option<Choice> {
    let (before, after) = reading.split_once(READING)?;
    let previous = if before.is_empty() {
        left.trim_end()
    } else {
        before
    };
    let next = if after.is_empty() {
        right.trim_start()
    } else {
        after
    };
    let preceding = left_cue(previous);
    let following_word = right_cue(next);
    // A precise mathematical term takes precedence even in e.g. 線形補間の精度.
    let cue = preceding
        .filter(|&w| w == INTERPOLATION)
        .or(following_word)
        .or(preceding)
        .or_else(|| {
            // A particle alone cannot justify reopening an active sentence.
            // The final n of ...をほかn may still become 他の or 他に.
            ((before.is_empty() && previous.ends_with(['を', 'で', 'に']))
                || ["して", "する", "した"].iter().any(|s| next.starts_with(s)))
            .then_some(STORAGE)
        });
    // While a following word is incomplete, keep the kana editable. Don't
    // commit the particle to a different analysis such as 保管 + 乗せ.
    let tail = following(after);
    let unfinished = tail.len() < after.len()
        && RIGHT
            .iter()
            .any(|(_, cues)| cues.iter().any(|cue| cue.starts_with(tail) && *cue != tail));
    if !after.is_empty()
        && !unfinished
        && !matches!(
            after,
            "は" | "も" | "に" | "で" | "だ" | "です" | "では" | "について"
        )
        && following_word.is_none()
    {
        return None;
    }
    let word = cue.or_else(|| before.is_empty().then_some(COMPLETION))?;
    if !dictionary.has_exact_entry(READING, word) {
        return None;
    }
    let surface = aligned_surface(dictionary, reading, before, after, word, unfinished)?;
    Some(Choice {
        surface,
        contextual: cue.is_some(),
    })
}

fn aligned_surface(
    dictionary: &Dictionary,
    reading: &str,
    before: &str,
    after: &str,
    word: &str,
    unfinished: bool,
) -> Option<String> {
    if before.is_empty() && (after.is_empty() || unfinished) {
        return Some(format!("{word}{after}"));
    }
    // Reuse a real segmentation. A substring in 保管庫 or across the
    // boundary of unrelated words must never create a new candidate.
    let mut best = dictionary.convert_best(reading)?;
    let mut prefix = before;
    let mut index = 0;
    let mut segments = best.segments.iter();
    while !prefix.is_empty() {
        let segment = segments.next()?;
        prefix = prefix.strip_prefix(&segment.reading)?;
        index += segment.surface.len();
    }
    let segment = segments.next()?;
    if segment.reading == reading[before.len()..]
        && segment.reading != READING
        && segment.surface.starts_with(word)
    {
        return Some(best.surface);
    }
    if segment.reading != READING
        || !matches!(
            segment.surface.as_str(),
            COMPLETION | STORAGE | INTERPOLATION
        )
    {
        return None;
    }
    best.surface
        .replace_range(index..index + segment.surface.len(), word);
    if unfinished {
        best.surface.truncate(index + word.len());
        best.surface.push_str(after);
    }
    Some(best.surface)
}

impl SlimeEngine {
    pub(super) fn hokan_preview(&self, reading: &str) -> Option<String> {
        // Hold 入力のほか as kana until the nasal arrives. A hard
        // checkpoint on 他 would otherwise leave an unconvertible ん.
        if let Some(prefix) = reading.strip_suffix("ほか")
            && left_cue(prefix).is_some()
            && let Some(last) = &self.live_preview
            && last.reading.strip_suffix('ほ') == Some(prefix)
            && last.surface.ends_with('ほ')
            && self
                .user_data
                .exact_dictionary_surfaces(reading)
                .next()
                .is_none()
        {
            return Some(format!("{}か", last.surface));
        }
        let (left, right) = self.conversion_contexts(None);
        let choice = resolve(&self.dictionary, reading, left.unwrap_or_default(), right)?;
        if self
            .user_data
            .exact_dictionary_surfaces(reading)
            .next()
            .is_some()
        {
            return None;
        }
        if self.history_is_available() {
            if !self
                .contextual_history_surfaces_for_reading(reading, None)
                .is_empty()
            {
                return None;
            }
            if !choice.contextual
                && (self.recent_live_selection_surface(reading).is_some()
                    || self
                        .user_data
                        .repeated_live_phrase_surface(reading)
                        .is_some())
            {
                return None;
            }
        }
        Some(choice.surface)
    }
}

pub(super) fn filter_suggestions(reading: &str, shown: &str, suggestions: &mut Vec<String>) {
    let Some((_, after)) = reading.split_once(READING) else {
        return;
    };
    if right_cue(after).is_some()
        && [COMPLETION, STORAGE, INTERPOLATION]
            .iter()
            .any(|w| shown.contains(w))
    {
        suggestions.retain(|s| s.starts_with(shown));
    } else if reading.starts_with(READING)
        && let Some(word) = [COMPLETION, STORAGE, INTERPOLATION]
            .iter()
            .find(|word| shown.starts_with(**word))
    {
        suggestions.retain(|s| s.starts_with(word));
    }
}

/// The sentence model already preserves confirmed compounds in LIVE.
/// Apply the same constraint when Space reranks a longer sentence.
pub(super) fn loses_compound(reading: &str, base: &str, candidate: &str) -> bool {
    base.contains(COMPLETION)
        && !candidate.contains(COMPLETION)
        && reading.contains(READING)
        && Dictionary::protected_sentence_prefix(reading, base)
            .is_some_and(|(prefix, _)| prefix.contains(COMPLETION))
}
