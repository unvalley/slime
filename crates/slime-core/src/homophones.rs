//! Local evidence shared by LIVE and Space. Match individual dictionary
//! words on either side of a particle. The second word may already be
//! present to the right of the caret.
use super::{Dictionary, SlimeEngine, hokan};

pub(super) struct Choice {
    pub surface: String,
    pub contextual: bool,
}

struct Sense {
    word: &'static str,
    preceding: &'static [&'static str],
    // Allowed links, neighboring reading, neighboring spelling.
    cues: &'static [(&'static str, &'static str, &'static str)],
}

fn senses(head: &str) -> &'static [Sense] {
    match head {
        "せいど" => &[
            Sense {
                word: "制度",
                preceding: &[
                    "社会保障",
                    "人事",
                    "教育",
                    "年金",
                    "雇用",
                    "医療",
                    "税制",
                    "評価",
                    "選挙",
                ],
                cues: &[],
            },
            Sense {
                word: "精度",
                preceding: &[
                    "変換", "入力", "補完", "認識", "測定", "予測", "検索", "検出", "分析", "翻訳",
                    "計測", "表示", "判定",
                ],
                cues: &[
                    ("を", "あげる", "上げる"),
                    ("を", "たかめる", "高める"),
                    ("を", "さげる", "下げる"),
                    ("を", "はかる", "測る"),
                    ("がのは", "たかい", "高い"),
                    ("がのは", "ひくい", "低い"),
                    ("がのは", "わるい", "悪い"),
                    ("がのは", "よい", "良い"),
                    ("がのは", "いい", "いい"),
                    ("のを", "こうじょう", "向上"),
                    ("のを", "かいぜん", "改善"),
                ],
            },
        ],
        "かんじ" => &[
            Sense {
                word: "漢字",
                preceding: &["ひらがなを", "平仮名を", "仮名を", "カタカナを"],
                cues: &[
                    ("", "へんかん", "変換"),
                    ("のをに", "へんかん", "変換"),
                    ("のでを", "にゅうりょく", "入力"),
                    ("の", "よみかた", "読み方"),
                    ("の", "かきかた", "書き方"),
                    ("の", "よみ", "読み"),
                    ("を", "かく", "書く"),
                    ("を", "よむ", "読む"),
                    ("の", "かくすう", "画数"),
                    ("の", "ぶしゅ", "部首"),
                ],
            },
            Sense {
                word: "幹事",
                preceding: &["宴会", "飲み会", "忘年会", "新年会", "同窓会"],
                cues: &[
                    ("の", "せきにん", "責任"),
                    ("の", "やくわり", "役割"),
                    ("を", "つとめる", "務める"),
                    ("を", "ひきうける", "引き受ける"),
                ],
            },
        ],
        "こうじょう" => &[Sense {
            word: "工場",
            preceding: &["製造", "生産", "自動車", "食品"],
            cues: &[
                ("で", "はたらく", "働く"),
                ("での", "きんむ", "勤務"),
                ("の", "せつび", "設備"),
                ("での", "せいさん", "生産"),
                ("のを", "けんがく", "見学"),
                ("の", "けんせつ", "建設"),
            ],
        }],
        _ => &[],
    }
}

fn collocation(dictionary: &Dictionary, reading: &str, left: &str, right: &str) -> Option<String> {
    // Require a complete head. A suffix of いい感じ or 社会保障制度
    // must not be reinterpreted in isolation.
    let head = ["せいど", "かんじ", "こうじょう"]
        .into_iter()
        .find(|head| reading.starts_with(head))?;
    let rest = &reading[head.len()..];
    let next = if rest.is_empty() {
        right.trim_start()
    } else {
        rest
    };
    let previous = left.trim_end();
    let previous = previous.strip_suffix('の').unwrap_or(previous);
    for sense in senses(head) {
        if !dictionary.has_exact_entry(head, sense.word) {
            continue;
        }
        if sense.preceding.iter().any(|w| previous.ends_with(w)) {
            if rest.is_empty() {
                return Some(sense.word.to_owned());
            }
            if sense.cues.is_empty() {
                return None;
            }
        }
        let Some(first) = next.chars().next() else {
            continue;
        };
        for &(links, kana, spelling) in sense.cues {
            let (link, tail) = if links.contains(first) {
                next.split_at(first.len_utf8())
            } else if links.is_empty() {
                ("", next)
            } else {
                continue;
            };
            if rest.is_empty() && tail.starts_with(spelling) {
                return Some(sense.word.to_owned());
            }
            let Some(ending) = tail.strip_prefix(kana) else {
                continue;
            };
            if rest.is_empty()
                || !matches!(
                    ending,
                    "" | "を" | "が" | "は" | "の" | "に" | "も" | "ため"
                )
                || !dictionary.has_exact_entry(kana, spelling)
            {
                continue;
            }
            return Some(format!("{}{link}{spelling}{ending}", sense.word));
        }
    }
    None
}

pub(super) fn resolve(
    dictionary: &Dictionary,
    reading: &str,
    left: &str,
    right: &str,
) -> Option<Choice> {
    hokan::resolve(dictionary, reading, left, right).or_else(|| {
        collocation(dictionary, reading, left, right).map(|surface| Choice {
            surface,
            contextual: true,
        })
    })
}

impl SlimeEngine {
    pub(super) fn homophone_preview(&self, reading: &str) -> Option<String> {
        // Hold 入力のほか as kana until the nasal arrives. A hard
        // checkpoint on 他 would otherwise leave an unconvertible ん.
        if let Some(prefix) = reading.strip_suffix("ほか")
            && hokan::left_cue(prefix).is_some()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EnginePreferences, InputEvent};

    #[test]
    fn the_same_word_pair_can_straddle_a_commit_or_the_cursor() {
        for (left, reading, right, expected) in [
            ("変換の", "せいど", "", "精度"),
            ("社会保障", "せいど", "の改善", "制度"),
            ("人事", "せいど", "の改善", "制度"),
            ("", "せいどをあげるため", "", "精度を上げるため"),
            ("", "せいど", "を上げるため", "精度"),
            ("", "せいど", "を改正", "制度"),
            ("", "かんじ", "に変換", "漢字"),
            ("忘年会の", "かんじ", "", "幹事"),
            ("", "こうじょう", "で働く", "工場"),
            ("", "かんじのよみかた", "", "漢字の読み方"),
            ("", "かんじのやくわり", "", "幹事の役割"),
            ("", "せいどをあげる", "", "精度を上げる"),
            ("", "せいどがひくい", "", "精度が低い"),
        ] {
            let mut engine = SlimeEngine::bundled();
            engine.set_preferences(EnginePreferences {
                live_conversion: true,
                ..EnginePreferences::default()
            });
            engine.set_external_context(left, right);
            for c in reading.chars() {
                engine.handle(InputEvent::Character(c));
            }
            assert_eq!(
                engine.snapshot().preedit,
                expected,
                "{left}{reading}{right}"
            );
            engine.handle(InputEvent::Space);
            assert_eq!(
                engine.snapshot().preedit,
                expected,
                "{left}{reading}{right}"
            );
        }
    }

    #[test]
    fn do_not_rewrite_an_unrelated_prefix_or_an_incomplete_neighbor() {
        let dictionary = Dictionary::bundled();
        for reading in [
            "せいどのかい",
            "いいかんじにへんかん",
            "しゃかいほしょうせいど",
            "かんじがいい",
            "こうじょうしている",
        ] {
            assert!(
                collocation(&dictionary, reading, "", "").is_none(),
                "{reading}"
            );
        }
    }
}
