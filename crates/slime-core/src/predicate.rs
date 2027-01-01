//! Keep a verb and its auxiliaries together across the commit boundary.
//! Only the uncommitted reading can contribute text to the result.
use super::{Dictionary, homophones::Choice};

pub(super) struct Verb {
    stem: &'static str,
    spelling: &'static str,
    cues: &'static [&'static str],
}

// Include the case particle. 車に乗せる and 車の写真を載せる must
// not share a cue just because both sentences contain 車.
#[rustfmt::skip]
const VERBS: &[Verb] = &[
    Verb { stem: "み", spelling: "見", cues: &["動画を", "映画を", "写真を", "テレビを", "景色を", "試合を", "画面を"] },
    Verb { stem: "み", spelling: "観", cues: &["舞台を", "演劇を", "芝居を"] },
    Verb { stem: "なおし", spelling: "直し", cues: &["文章を", "コードを", "間違いを", "誤字を", "バグを", "不具合を", "故障を"] },
    Verb { stem: "なおし", spelling: "治し", cues: &["風邪を", "病気を", "怪我を", "けがを", "虫歯を"] },
    Verb { stem: "つかい", spelling: "使い", cues: &["辞書を", "機能を", "アプリを", "ツールを", "道具を", "ソフトを"] },
    Verb { stem: "のせ", spelling: "載せ", cues: &[
        "写真を", "画像を", "記事を", "情報を", "動画を", "文章を", "リンクを", "図を", "表を",
        "広告を", "名前を", "イラストを", "スクショを", "アイコンを", "ロゴを", "内容を",
        "ページに", "ブログに", "サイトに", "新聞に", "雑誌に", "記事に", "資料に", "広告に",
        "READMEに", "readmeに", "SNSに", "本に", "ホームページに", "地図に", "表紙に",
        "皿に", "台に", "机に", "上に", "荷台に", "荷物を",
    ]},
    Verb { stem: "のせ", spelling: "乗せ", cues: &[
        "車に", "バスに", "電車に", "船に", "飛行機に", "タクシーに", "バイクに",
        "自転車に", "助手席に", "人を", "友達を", "友人を", "子供を", "子どもを",
        "赤ちゃんを", "お客さんを", "客を", "家族を", "リズムに", "音楽に", "調子に",
    ]},
    Verb { stem: "かい", spelling: "買い", cues: &[
        "本を", "服を", "商品を", "車を", "切符を", "チケットを", "お土産を", "靴を",
        "野菜を", "家を", "パソコンを", "スマホを", "プレゼントを", "お菓子を",
    ]},
    Verb { stem: "かい", spelling: "飼い", cues: &["犬を", "猫を", "ペットを", "動物を", "金魚を", "うさぎを"] },
    Verb { stem: "かき", spelling: "書き", cues: &["文を", "文章を", "コードを", "デザインドックを", "ドキュメントを", "記事を", "手紙を", "日記を", "本を", "名前を", "メールを"] },
    Verb { stem: "かき", spelling: "描き", cues: &["絵を", "漫画を", "イラストを", "図を", "地図を"] },
    Verb { stem: "とり", spelling: "撮り", cues: &["写真を", "動画を", "映像を", "映画を", "スクショを", "記念に"] },
    Verb { stem: "とり", spelling: "取り", cues: &["休みを", "休暇を", "休憩を", "連絡を", "予約を", "資格を", "時間を", "メモを"] },
    Verb { stem: "きき", spelling: "聴き", cues: &["音楽を", "曲を", "演奏を", "歌を"] },
    Verb { stem: "きき", spelling: "聞き", cues: &["話を", "意見を", "理由を", "質問を", "感想を", "詳しく"] },
    Verb { stem: "あい", spelling: "会い", cues: &["友達に", "友人に", "家族に", "両親に", "先生に", "あなたに", "君に"] },
    Verb { stem: "ひき", spelling: "弾き", cues: &["ピアノを", "ギターを", "曲を", "楽器を"] },
    Verb { stem: "ひき", spelling: "引き", cues: &["線を", "辞書を", "くじを", "カードを"] },
    Verb { stem: "とき", spelling: "解き", cues: &["問題を", "謎を", "パズルを", "方程式を"] },
    Verb { stem: "はき", spelling: "履き", cues: &["靴を", "靴下を", "ブーツを", "スニーカーを"] },
    Verb { stem: "あけ", spelling: "開け", cues: &["ドアを", "窓を", "鍵を", "箱を", "扉を"] },
    Verb { stem: "あけ", spelling: "空け", cues: &["席を", "予定を", "時間を", "場所を", "間隔を"] },
    Verb { stem: "かけ", spelling: "掛け", cues: &["電話を", "声を", "鍵を", "眼鏡を", "メガネを"] },
];

fn verb(stem: &str, left: &str) -> Option<&'static Verb> {
    VERBS
        .iter()
        .find(|v| v.stem == stem && v.cues.iter().any(|s| left.ends_with(s)))
}

fn split_stem(reading: &str) -> Option<(&str, &str)> {
    let stem = VERBS.iter().find(|v| reading.starts_with(v.stem))?.stem;
    Some((stem, &reading[stem.len()..]))
}

fn split(reading: &str) -> Option<(&str, &str)> {
    let (stem, ending) = split_stem(reading)?;
    // Keep the stem in partial auxiliary forms too (たいの → たいので
    // → たいのです). An arbitrary following noun must reopen the lattice.
    let valid = match ending {
        "" => stem.len() > 'あ'.len_utf8(),
        "た" | "て" => matches!(stem, "のせ" | "あけ" | "かけ" | "み" | "なおし"),
        "る" | "ている" | "てください" | "ない" | "られる" => {
            matches!(stem, "のせ" | "あけ" | "かけ" | "み")
        }
        _ => [
            "たいですか",
            "たいですよ",
            "たいですね",
            "たいですが",
            "たいのです",
            "たいので",
            "たいと",
            "たいけど",
            "たいな",
            "たいんです",
            "たくない",
            "たかった",
            "たくて",
            "ます",
            "ました",
            "ません",
            "ましょう",
            "ながら",
        ]
        .iter()
        .any(|suffix| suffix.starts_with(ending)),
    };
    valid.then_some((stem, ending))
}

// Match the inflection before resolving a homophone. The same sound can
// belong to different paradigms (書いた vs 買いたい). The object, including
// its particle, may straddle a commit. Never include committed bytes.
pub(super) fn inflected<'a>(
    reading: &'a str,
    left: &str,
) -> Option<(&'static Verb, &'a str, &'a str)> {
    if left.is_empty() {
        return None;
    }
    let tail = reading.strip_prefix(['を', 'に']).unwrap_or(reading);
    let particle = &reading[..reading.len() - tail.len()];
    let (root, ending) =
        tail.split_at_checked(if tail.starts_with("なお") || tail.starts_with("つか") {
            "なお".len()
        } else {
            "あ".len()
        })?;
    let stem = match (root, ending) {
        (
            "か" | "ひ" | "き" | "と" | "は",
            "く" | "いた" | "いて" | "いてい" | "いている" | "いていた" | "いてく" | "いてくだ"
            | "いてくださ" | "いてください" | "かない" | "かなかった" | "ける" | "けない",
        ) => match root {
            "か" => "かき",
            "ひ" => "ひき",
            "き" => "きき",
            "と" => "とき",
            _ => "はき",
        },
        (
            "なお",
            "す" | "した" | "して" | "してい" | "している" | "していた" | "してく" | "してくだ"
            | "してくださ" | "してください" | "さない" | "さなかった" | "せる" | "せない",
        ) => "なおし",
        ("と", "る" | "らない" | "らなかった" | "れる" | "れない") => "とり",
        ("か" | "つか" | "あ", "う" | "わない" | "わなかった" | "える" | "えない")
        | (
            "か" | "つか" | "あ" | "と",
            "った" | "って" | "ってい" | "っている" | "っていた" | "ってく" | "ってくだ"
            | "ってくださ" | "ってください",
        ) => match root {
            "か" => "かい",
            "つか" => "つかい",
            "あ" => "あい",
            _ => "とり",
        },
        _ => return None,
    };
    let v = VERBS.iter().find(|v| {
        v.stem == stem
            && v.cues.iter().any(|s| {
                s.strip_suffix(particle)
                    .is_some_and(|cue| left.ends_with(cue))
            })
    })?;
    Some((v, particle, ending))
}

fn conjugated(dictionary: &Dictionary, reading: &str, left: &str) -> Option<String> {
    let (v, particle, ending) = inflected(reading, left)?;
    if !dictionary.has_exact_entry(v.stem, v.spelling) {
        return None;
    }
    let (end, _) = v.spelling.char_indices().next_back()?;
    Some(format!("{particle}{}{ending}", &v.spelling[..end]))
}

pub(super) fn resolve(
    dictionary: &Dictionary,
    reading: &str,
    left: &str,
    right: &str,
) -> Option<Choice> {
    // Do not run a second conversion on a long prefix. Only a particle
    // followed by a recognized inflection warrants checking the boundary.
    if reading.len() > 24 * 'あ'.len_utf8() {
        return None;
    }
    let left = left.trim_end_matches([' ', '　']);
    if let Some(surface) = conjugated(dictionary, reading, left) {
        return Some(Choice {
            surface,
            contextual: true,
        });
    }
    if let Some(object) = reading.strip_suffix("かく")
        && (object.ends_with("でざいんどっくを")
            || object.ends_with("どきゅめんとを")
            || (object.is_empty() && left.ends_with("デザインドックを")))
        && dictionary.has_exact_entry("かく", "書く")
    {
        let prefix = if object.is_empty() {
            String::new()
        } else {
            dictionary.convert_best(object)?.surface
        };
        if prefix.is_empty()
            || prefix.ends_with("デザインドックを")
            || prefix.ends_with("ドキュメントを")
        {
            return Some(Choice {
                surface: format!("{prefix}書く"),
                contextual: true,
            });
        }
    }
    if reading == "のせたい"
        && (["全国", "地域", "全体", "以上", "以下", "一部"]
            .iter()
            .any(|s| left.ends_with(s))
            || right.starts_with(['数', '主', '員', '別', '当']))
        && dictionary.has_exact_entry("せたい", "世帯")
    {
        return Some(Choice {
            surface: "の世帯".into(),
            contextual: true,
        });
    }
    if left.is_empty() && !reading.contains(['を', 'に']) && !reading.starts_with("のせ") {
        return None;
    }
    let (prefix, tail) = reading
        .rsplit_once(['を', 'に'])
        .map_or(("", reading), |(_, tail)| {
            (&reading[..reading.len() - tail.len()], tail)
        });
    let (stem, ending) = split(tail)?;
    let lead;
    let cue = if prefix.is_empty() {
        left
    } else {
        // Leave other uncommitted predicates to the sentence ranker.
        if (prefix.len() > 'を'.len_utf8() && stem != "のせ") || prefix.len() > 16 * 'あ'.len_utf8()
        {
            return None;
        }
        lead = if prefix.len() == 'を'.len_utf8() {
            format!("{left}{prefix}")
        } else {
            let best = dictionary.convert_best(prefix)?;
            if !best.surface.ends_with(prefix.chars().next_back()?) {
                return None;
            }
            best.surface
        };
        &lead
    };
    let selected = verb(stem, cue);
    let word = if let Some(v) = selected {
        v.spelling
    } else if stem == "のせ"
        && ending.starts_with("たい")
        && prefix.is_empty()
        && (left.is_empty() || left.ends_with(['。', '！', '？', '、', 'を', 'に']))
        && !right.starts_with(['数', '主', '員', '別', '当'])
    {
        // Without an object prefer the verb to the segmentation の + 世帯.
        // A noun to the left (全国の世帯) still licenses that segmentation.
        "載せ"
    } else {
        return None;
    };
    if !dictionary.has_exact_entry(stem, word) {
        return None;
    }
    let shown = if prefix.len() <= 'を'.len_utf8() {
        prefix
    } else {
        cue
    };
    Some(Choice {
        surface: format!("{shown}{word}{ending}"),
        contextual: selected.is_some(),
    })
}

// かいた can be the past tense of 書く or 描く, but it is never
// the past tense of 買う or 飼う. Wait for the disambiguating kana
// in LIVE instead of flashing a competing verb or inventing 買いた.
pub(super) fn ambiguous_stem(reading: &str, left: &str) -> bool {
    matches!(reading, "かい" | "かいた") && verb("かい", left).is_some()
}

pub(super) fn completion(
    dictionary: &Dictionary,
    prefix: &str,
    pending: &str,
    left: &str,
) -> Option<(String, String)> {
    if left.is_empty() {
        return None;
    }
    // Wait for the auxiliary itself. Bare て and past tense are complete.
    let suffix = match pending {
        "" | "s" if prefix.ends_with("てくだ") => Some("さい"),
        "" | "i" if prefix.ends_with("てくださ") => Some("い"),
        "r" if prefix.ends_with("てい") => Some("る"),
        "i" if prefix.ends_with('な') => Some("い"),
        _ => None,
    };
    if let Some(rest) = suffix {
        let full = format!("{prefix}{rest}");
        let surface = conjugated(dictionary, &full, left)?;
        return Some((full, surface));
    }
    let tail = prefix.strip_prefix(['を', 'に']).unwrap_or(prefix);
    let particle = &prefix[..prefix.len() - tail.len()];
    let (stem, rest) = split_stem(tail)?;
    let ending = match (rest, pending) {
        ("た", "") if stem == "なおし" => return None,
        ("", "t") | ("た", "") => "たい",
        ("", "m") | ("ま", "") => "ます",
        _ => return None,
    };
    let joined;
    let cue = if particle.is_empty() {
        left
    } else {
        joined = format!("{left}{particle}");
        &joined
    };
    let v = verb(stem, cue)?;
    if !dictionary.has_exact_entry(stem, v.spelling) {
        return None;
    }
    Some((
        format!("{particle}{stem}{ending}"),
        format!("{particle}{}{ending}", v.spelling),
    ))
}
