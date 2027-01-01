//! Resolve homophones after both sides of a word are visible. A beam can
//! drop the right spelling long before its disambiguating object arrives.
//! Keep the underlying hypothesis and other Space choices intact.

use super::SlimeEngine;

struct Sense {
    kana: &'static str,
    source: &'static str,
    target: &'static str,
    before: &'static [&'static str],
    after: &'static [&'static str],
}

macro_rules! sense {
    ($kana:literal, $from:literal => $to:literal, [$($l:literal),*], [$($r:literal),*]) => {
        Sense { kana: $kana, source: $from, target: $to, before: &[$($l),*], after: &[$($r),*] }
    };
}

// Group by the first character of the original spelling. Most positions
// need one dispatch and no dictionary lookups or allocations.
#[rustfmt::skip]
fn senses(first: char) -> &'static [Sense] {
    match first {
        'い' => &[
            // Motion to a destination vs a continuing action. In
            // particular, leave progressive 〜していきます alone.
            sense!("いきたい", "いきたい" => "行きたい", ["友達を誘って","家族を連れて","電車で","バスで","徒歩で","遊びに","旅行に","食べに","見に","買いに","一緒に"], []),
            sense!("いきました", "いきました" => "行きました", ["チラシを見て","広告を見て","看板を見て","紹介されて","誘われて","勧められて","行きたいと思って","たいと思って","地図を見て","予約して","電車で","車で","バスで","徒歩で","自転車で","歩いて","初めて","一緒に","家族で","友達と"], []),
            sense!("いった", "いった" => "行った", ["風邪引いて","風邪を引いて","誘われて","チラシを見て","予約して","電車で","バスで","歩いて","徒歩で","買いに","見に","食べに"], []),
        ],
        '言' => &[sense!("いっ", "言っ" => "行っ", ["学校に","学校へ","病院に","病院へ","病院ばかり","店に","会社に","旅行に","電車で","車で","電車に乗って","食べに","買いに","遊びに"], ["た","て"])],
        '行' => &[sense!("をいっ", "行っ" => "言っ", ["要望を","本音を","冗談を","意見を","文句を","悪口を","嘘を","名前を","お礼を","愚痴を","わがままを","感想を"], ["た","て"])],
        '外' => &[sense!("ほかを", "外を" => "他を", [], ["選","探","検討","当た","あた","試","勧","おすすめ"])],
        'み' => &[sense!("みせ", "みせ" => "店", ["この","その","あの","どの","近所の","最初の","最後の","次の","行きつけの","お気に入りの","駅前の","近くの","いつもの","人気の","好みの","お邪魔する","立ち寄る","営業する","経営する","にある","にあるお","のある","がある"], [])],
        '状' => &[sense!("じょうたい", "状たい" => "状態", [], [])],
        'き' => &[sense!("きょうじゅ", "きょうじゅ" => "教授", ["学部","大学","研究科","学科","学の","学部の","研究室の","指導","名誉","上司の","准","客員","特任"], [])],
        '中' => &[sense!("ちゅうかん", "中韓" => "中間", [], ["地点","報告","発表","試験","テスト","管理職","結果","層","距離","段階","の位置"])],
        '解' => &[sense!("かいとう", "解答" => "回答", ["質問への","アンケートの","アンケートに","お問い合わせへの"], [])],
        '回' => &[
            sense!("かいとう", "回答" => "解凍", ["ファイルを","圧縮ファイルの","アーカイブを","冷凍食品を","冷凍肉を","電子レンジで"], []),
            sense!("かいとう", "回答" => "解答", ["問題の","試験の","模範","正しい","テストの"], ["用紙","欄","例"]),
            sense!("かいせん", "回線" => "海鮮", [], ["丼","料理","市場","居酒屋","鍋","をふんだん","を使った料理","を堪能","を味わ","を食べ"]),
        ],
        '宿' => &[sense!("じゅく", "宿" => "塾", ["進学","学習","個別指導の","受験の","実力のある","小学生向けの","中学生向けの"], [])],
        '繁' => &[sense!("はんえい", "繁栄" => "反映", ["を","設定に","結果に","画面に","本番に","資料に","コードに","文書に","に即時","に自動"], [])],
        '反' => &[sense!("はんえい", "反映" => "繁栄", ["国が","国家が","経済が","都市が","地域が","文明が","国の","国家の","都市の","経済の","商売の","一族の","子孫の","地域の","文化の","文明の","平和と"], [])],
        '近' => &[sense!("きんだい", "近代" => "近大", [], ["病院","附属病院","医学部","附属高校","マグロ"])],
        '再' => &[
            sense!("さいかどう", "再稼動" => "再稼働", [], []),
            sense!("さいかい", "再会" => "再開", [], ["ボタン","のめど","の見通し","に向けた準備"]),
        ],
        '国' => &[sense!("こっか", "国家" => "国歌", [], ["斉唱","を斉唱","を歌","を演奏","独唱","の歌詞","のメロディー"])],
        '社' => &[sense!("しゃない", "社内" => "車内", [], ["精算","アナウンス","放送を聞","の座席","に乗客"])],
        '専' => &[sense!("せんようせん", "専用専" => "専用線", [], [])],
        '制' => &[
            sense!("せいど", "制度" => "精度", ["測定","予測","推定","認識","計算","検出","変換","加工","厳密な","分類","検索","補完","翻訳","入力"], ["を高め","を改善","を上げ","が高","が低","の向上","や耐久","を測","を求","が必要","を維持","が向上","を検証"]),
            sense!("せいど", "制度" => "精度", ["測定","予測","推定","認識","計算","検出","変換","加工","分類","検索","補完","翻訳","照準","誤差と"], []),
            sense!("せいさく", "制作" => "製作", ["部品を","家具を","模型を","試作品を","金型を","機械を"], []),
        ],
        '精' => &[sense!("せいど", "精度" => "制度", ["社会保障","人事","福利厚生","選挙","税制","教育","保険","年金","裁判員"], [])],
        '公' => &[
            sense!("こうひょう", "公表" => "好評", [], ["を博","を得","につき","発売中","を呼","をいただ","を頂"]),
            sense!("こうひょう", "公表" => "好評", ["お客様に","読者に","利用者に","ユーザーに","大変","非常に"], ["です","だった","でし","を","だっ"]),
        ],
        '好' => &[sense!("こうひょう", "好評" => "公表", ["結果を","調査結果を","報告書を","情報を","氏名を","詳細を"], ["し","する","され"])],
        '披' => &[sense!("ひろう", "披露" => "疲労", [], ["がたま","が溜","が蓄積","を感じ","を軽減","は限界","困憊","骨折","回復","が抜","の蓄積","を回復","が限界"])],
        '疲' => &[sense!("ひろう", "疲労" => "披露", ["演奏を","歌を","新曲を","踊りを","手品を","技を"], [])],
        '立' => &[sense!("た", "立" => "断", ["関係を","連絡を","消息を","退路を","補給路を","悪循環を","望みを","命を","未練を","交流を"], ["つ","た","ち","っ","てる"])],
        '自' => &[
            sense!("じしん", "自身" => "自信", [], ["がつ","が付","が持","を持","を失","が湧","をつけ","を深め","に満ち","に溢","にあふ","を取り戻","満々","過剰"]),
            sense!("じしん", "自身" => "地震", [], ["が発生","が起","が頻発","速報","の揺","の震","の震源","のシーン","による被害","対策","の規模"]),
        ],
        '海' => &[sense!("かいせん", "海鮮" => "回線", ["通信","電話","ネット","光","専用"], [])],
         '見' => &[
            sense!("みて", "見て" => "診て", ["患ったら先生に","ここの先生に","主治医に","病院の先生に","専門医に"], ["もら","いただ"]),
            sense!("みた", "見た" => "観た", ["映画を","ビデオを","演劇を","舞台を"], ["際","とき","感想"]),
            sense!("み", "見" => "診", ["医師に","医者に","お医者さんに","病院で","外来で","医院で","小児科で","内科で","歯科で","患部を","患者を","症状を"], ["て","た","る","てもら","ます"])],
        '読' => &[sense!("よ", "読" => "呼", [], ["んでも来な","んでも返事","んで来て","んで来る","んでも応答"]),
        sense!("よんかい", "読んかい" => "四回", ["日に","週に","月に","年に","一日","毎日","合計"], [])],
        '投' => &[sense!("とうこう", "投稿" => "投降", ["敵に","軍に","兵に","警察に","部隊に","武器を捨てて","武装解除し"], ["し","する","を"])],
        '資' => &[sense!("しかく", "資格" => "刺客", ["放った","送り込んだ","雇った","からの","差し向けた"], ["に殺","によって殺","に襲","が襲","を倒","を撃退"])],
        '上' => &[sense!("あげ", "上げ" => "挙げ", ["例を","理由を","具体例を","名前を","候補に","一例に","筆頭に","筆頭格に","一人に","例として","問題点を","成果を"], [])],
        '往' => &[sense!("おうじ", "往時" => "王子", [], ["駅","の駅","と姫","と王女","様","殿下"])],
        '剃' => &[sense!("すっ", "剃っ" => "吸っ", ["タバコを","たばこを","煙草を","葉巻を","パイプで","パイプを使って","煙を","息を","空気を"], ["て","た"])],
        '下' => &[
            sense!("かき", "下記" => "牡蠣", [], ["の天ぷら","の佃煮","の土手鍋","の養殖","の殻","のバター焼き","フライ","を蒸","を焼いて食べ","を生で"]),
            sense!("かき", "下記" => "夏季", [], ["休暇","休業","講習","限定","オリンピック","大会"]),
        ],
        '変' => &[
            sense!("かわり", "変わり" => "代わり", ["依頼者に","担当者に","相談者に","代理人に","本人に","社長に","上司に","お客様に","私に","彼に","彼女に"], ["、","に","まし","ます"]),
            sense!("かえ", "変え" => "買え", ["マンションを","住宅を","新車を","物件を","チケットを","切符を","限定品を"], ["満足","て満足","てよかった","て良かった","て嬉し","てうれし"]),
        ],
        '商' => &[sense!("しょうばいけ", "商売家" => "商売気", [], ["が","の","を"])],
        '偉' => &[sense!("いだい", "偉大" => "医大", [], ["に進","に入学","を卒業","の医学部","を受験","附属病院"])],
        '死' => &[sense!("しご", "死後" => "私語", ["居眠りや","授業中の","講義中の","試験中の"], ["、","は禁","を慎","を禁","や","が多"])],
        '探' => &[sense!("さが", "探" => "捜", ["行方不明者を","遭難者を","容疑者を","犯人を","迷子を","行方を"], ["す","し","さ","せ"])],
        '開' => &[sense!("あいて", "開いて" => "相手", [], ["ストライカー","チームの","チームが","チームに","選手の","選手が","ゴールに","投手を"])],
        '時' => &[sense!("じきりんく", "時期リンク" => "直リンク", [], [])],
        '関' => &[sense!("かん", "関" => "館", [], ["内放送","内案内","内施設","内禁煙"])],
        '止' => &[sense!("と", "止ま" => "泊ま", ["ホテルに","旅館に","宿に","民宿に","実家に","一泊","連泊で"], ["る","り","っ","れ","ら"])],
        '易' => &[sense!("やさ", "易し" => "優し", [], ["い人","い方","い言葉","い声","い気持ち"])],
        '優' => &[sense!("やさ", "優し" => "易し", [], ["い問題","いモード","い難易度","い設問"])],
        '対' => &[sense!("たいしょう", "対象" => "対称", ["左右","上下","線","点","回転"], ["な","に","形","性","軸","移動"])],
        '検' => &[sense!("けんしょう", "検証" => "顕彰", ["功績を","偉業を","功労を","業績を"], [])],
        '怒' => &[sense!("どなり", "怒鳴り" => "隣り", ["東","西","南","北"], ["に","の","で","を"])],
        '重' => &[sense!("じゅうりょくは", "重力は" => "重力波", [], ["バリア","望遠鏡","検出器","天文学","観測所"])],
        'か' => &[sense!("かきゅうせい", "か急性" => "下級生", ["と","や","の","、","は"], ["の","に","を","が","たち"])],
        '保' => &[
            sense!("ほかん", "保管" => "補完", ["入力","変換","予測","コード","自動","タブ","文脈","単語","候補","文章","関数名","インライン"], ["機能","精度","候補","の精度","を改善","の候補","が出","を無効","を有効"]),
            sense!("ほかん", "保管" => "補間", ["線形","スプライン","双線形","フレーム"], []),
        ],
        '補' => &[sense!("ほかん", "補完" => "保管", ["書類を","荷物を","データを","食品を","鍵を","冷蔵庫で","倉庫に","安全に"], [])],
        '証' => &[sense!("しょうめい", "証明" => "照明", [], ["を消","を点","が暗","を暗","を明る","器具","が明る","がついて","の明るさ","を落と"])],
        '撮' => &[sense!("と", "撮" => "取", ["予約を","メモを","休暇を","休みを","連絡を","資格を"], ["る","っ","り","れ","ら"])],
        '取' => &[sense!("と", "取" => "撮", ["写真を","動画を","映像を","スクショを","記念写真を"], ["る","っ","り","れ","ら"])],
        '描' => &[sense!("か", "描" => "書", ["コードを","記事を","文章を","手紙を","日記を","メールを","ドキュメントを","デザインドックを"], ["く","い","き","け","か"])],
        '書' => &[sense!("か", "書" => "描", ["絵を","漫画を","イラストを","地図を","図を","肖像画を"], ["く","い","き","け","か"])],
        '乗' => &[sense!("のせ", "乗せ" => "載せ", ["写真を","画像を","記事を","動画を","文章を","ブログに","サイトに","資料に","リンクを"], [])],
        '載' => &[sense!("のせ", "載せ" => "乗せ", ["助手席に","バスに","電車に","友達を","子どもを","タクシーに","飛行機に"], [])],
        '治' => &[sense!("なお", "治" => "直", ["コードを","文章を","不具合を","誤字を","故障を","板金屋で","修理店で"], ["し","す","せ","さ"])],
        '直' => &[sense!("なお", "直" => "治", ["風邪を","病気を","怪我を","虫歯を","けがを"], ["し","す","せ","さ"])],
        _ => &[],
    }
}

// A cue may straddle the caret. Only the surface in the marked range
// changes. In particular, never copy the committed prefix into a commit.
fn replacement(
    text: &str,
    reading: &str,
    left: &str,
    right: &str,
    offset: usize,
) -> Option<(usize, &'static Sense)> {
    for (relative, c) in text[offset..].char_indices() {
        let index = offset + relative;
        for entry in senses(c) {
            let Some(rest) = text[index..].strip_prefix(entry.source) else {
                continue;
            };
            if (entry.before.is_empty()
                || entry.before.iter().any(|cue| {
                    let head = &text[..index];
                    head.ends_with(cue)
                        || (!left.is_empty()
                            && cue
                                .strip_suffix(head)
                                .is_some_and(|part| left.ends_with(part)))
                }))
                && (entry.after.is_empty()
                    || entry.after.iter().any(|cue| {
                        rest.starts_with(cue)
                            || (!right.is_empty()
                                && cue
                                    .strip_prefix(rest)
                                    .is_some_and(|part| right.starts_with(part)))
                    }))
                && (entry.source != "みせ"
                    || rest.is_empty()
                    || rest.starts_with(['を', 'で', 'が', 'に', 'の', '、', '。']))
                && reading.contains(entry.kana)
                && !(entry.source == "描" && reading.contains("えが"))
            {
                return Some((index, entry));
            }
        }
    }
    None
}

fn revise(text: &str, reading: &str, left: &str, right: &str) -> Option<String> {
    // With no subject or object, keep the same default as bare はんえい
    // when the only new evidence is an inflection of する.
    if left.is_empty()
        && right.is_empty()
        && let Some(tail) = text.strip_prefix("繁栄")
        && matches!(
            tail,
            "する" | "して" | "した" | "したい" | "します" | "しました" | "してください"
        )
        && reading.strip_prefix("はんえい") == Some(tail)
    {
        return Some(format!("反映{tail}"));
    }
    let mut hit = replacement(text, reading, left, right, 0);
    hit?;
    let mut result = String::with_capacity(text.len());
    let mut offset = 0;
    // Match on the original text. One repair must never trigger another.
    while let Some((index, sense)) = hit {
        result.push_str(&text[offset..index]);
        result.push_str(sense.target);
        offset = index + sense.source.len();
        hit = replacement(text, reading, left, right, offset);
    }
    result.push_str(&text[offset..]);
    Some(result)
}

impl SlimeEngine {
    pub(super) fn repair_winner(&self, reading: &str, pending_candidates: &mut Vec<String>) {
        // Only repair the winner once neural ranking has resolved the
        // rest of the sentence. Keep the original spelling selectable.
        if self.sentence_model.is_some()
            && let Some(first) = pending_candidates.first()
            && let Some(corrected) = self.usage_choice(reading, first)
        {
            pending_candidates.retain(|candidate| *candidate != corrected);
            pending_candidates.insert(0, corrected);
        }
    }

    pub(super) fn usage_choice(&self, reading: &str, text: &str) -> Option<String> {
        let (left, right) = self.conversion_contexts(None);
        let corrected = revise(text, reading, left.unwrap_or_default(), right)?;
        if self.is_private()
            || self.live_ranking_target_is_personalized(reading)
            || self
                .user_data
                .has_personalization_in_reading(reading, false)
        {
            return None;
        }
        Some(corrected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EnginePreferences;

    fn corrected(reading: &str, surface: &str, left: &str, right: &str) -> String {
        revise(surface, reading, left, right).unwrap_or_else(|| surface.to_owned())
    }

    #[test]
    fn revise_only_the_word_disambiguated_by_its_neighbors() {
        for (reading, shown, expected) in [
            (
                "はっぴょうがこうひょうをはくした",
                "発表が公表を博した",
                "発表が好評を博した",
            ),
            (
                "かきのからとかきのようしょく",
                "下記の殻と下記の養殖",
                "牡蠣の殻と牡蠣の養殖",
            ),
            ("かきのじこう", "下記の事項", "下記の事項"),
            ("こうひょうをよてい", "公表を予定", "公表を予定"),
            (
                "こうひょうのけっかをこうひょうする",
                "好評の結果を好評する",
                "好評の結果を公表する",
            ),
            (
                "しんさくにじしんをもつ",
                "新作に自身を持つ",
                "新作に自信を持つ",
            ),
            ("わたしじしんがかくにん", "私自身が確認", "私自身が確認"),
            (
                "かいぜんしていきます",
                "改善していきます",
                "改善していきます",
            ),
            ("あるいていきました", "歩いていきました", "歩いて行きました"),
            ("そとをえらぶ", "外を選ぶ", "外を選ぶ"),
            ("ほかをえらぶ", "外を選ぶ", "他を選ぶ"),
            ("このみせる", "このみせる", "このみせる"),
            (
                "しごとをおえてでかける",
                "仕事を終えて出かける",
                "仕事を終えて出かける",
            ),
        ] {
            let actual = corrected(reading, shown, "", "");
            assert_eq!(actual, expected, "{reading}");
            assert_eq!(corrected(reading, &actual, "", ""), actual);
        }
    }

    #[test]
    fn cues_can_cross_either_edge_without_inserting_committed_text() {
        assert_eq!(
            corrected("はんえいする", "繁栄する", "変更を", ""),
            "反映する"
        );
        assert_eq!(corrected("はんえい", "反映", "国の", ""), "繁栄");
        assert_eq!(corrected("をとる", "を取る", "写真", ""), "を撮る");
        assert_eq!(corrected("こうひょうを", "公表を", "", "博した"), "好評を");
        assert_eq!(corrected("かいとう", "回答", "ファイルを", "する"), "解凍");
        assert_eq!(corrected("かいとう", "回答", "質問に", "する"), "回答");
        assert_eq!(
            corrected("はんえいする", "繁栄する", "変更を", ""),
            "反映する"
        );
        assert_eq!(corrected("はんえい", "反映", "国の", ""), "繁栄");
        assert_eq!(corrected("をとる", "を取る", "写真。", ""), "を取る");
    }

    #[test]
    fn respect_personal_spelling_and_private_mode() {
        let mut e = SlimeEngine::bundled();
        let reading = "じしんをもつ";
        let shown = "自身を持つ";
        e.set_preferences(EnginePreferences {
            history_completion: true,
            history_learning: true,
            ..e.preferences
        });
        assert!(e.usage_choice(reading, shown).is_some());
        e.record_recent_live_selection(reading, shown);
        assert!(e.usage_choice(reading, shown).is_none());
        e.set_preferences(EnginePreferences {
            private_mode: true,
            ..e.preferences
        });
        assert!(e.usage_choice("ほかをえらぶ", "外を選ぶ").is_none());
    }
}
