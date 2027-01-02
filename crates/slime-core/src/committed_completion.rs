//! Reuse the text before the caret without including it in the replacement
//! range or learning it as part of the word accepted with Tab.
use super::{SlimeEngine, hokan, homophones, predicate};

impl SlimeEngine {
    pub(super) fn committed_completion(
        &self,
        prefix: &str,
        pending: &str,
    ) -> Option<(String, String)> {
        if self.live_preview_suppressed || self.is_private() {
            return None;
        }
        let (left, right) = self.conversion_contexts(None);
        let (full, word) = self
            .loanword_completion(prefix, pending)
            .or_else(|| self.potential_completion(prefix, pending))
            .or_else(|| {
                let left = left?.trim_end_matches([' ', '　']);
                predicate::completion(&self.dictionary, prefix, pending, left)
                    .or_else(|| self.homophone_completion(prefix, pending, left, right))
            })?;
        // Check personal entries only after finding an actual extension.
        // Most keys should never need to scan the user dictionary.
        if right.starts_with(full.strip_prefix(prefix)?)
            || self
                .user_data
                .exact_dictionary_surfaces(prefix)
                .next()
                .is_some()
            || self
                .user_data
                .exact_dictionary_surfaces(&full)
                .any(|s| s != word)
        {
            return None;
        }
        Some((full, word))
    }

    // When both ordinary menus are empty, require a frequent occurrence
    // across the caret as well as the usual automatic noun confidence.
    pub(super) fn confirmed_noun(
        &self,
        prefix: &str,
        pending: &str,
    ) -> Option<(&'static str, &'static str)> {
        let model = self.sentence_model?;
        let (Some(left), "") = self.conversion_contexts(None) else {
            return None;
        };
        if !pending.is_empty()
            || self.live_preview_suppressed
            || !(9..=27).contains(&prefix.len())
            || !left.ends_with(super::is_live_boundary_particle_character)
            || !self.dictionary.has_noun_continuations(prefix)
            || self.dictionary.has_exact_reading(prefix)
            || self.user_data.has_personalization_in_reading(prefix, false)
        {
            return None;
        }
        // Back up only the dictionary winner. Searching lower-ranked
        // alternatives after a veto can attach a different word ending.
        self.dictionary
            .noun_continuations(prefix, left, true)
            .into_iter()
            .next()
            .filter(|&(full, word)| {
                model.confirms_noun(left, word) && !self.user_data.has_personal_spelling(full)
            })
    }

    fn homophone_completion(
        &self,
        prefix: &str,
        pending: &str,
        left: &str,
        right: &str,
    ) -> Option<(String, String)> {
        let head = if prefix == "ほか" && hokan::left_cue(left).is_some() {
            "ほかん"
        } else if let Some(&head) = homophones::HEADS
            .iter()
            .find(|head| super::is_one_kana_extension(prefix, head))
        {
            head
        } else {
            return None;
        };
        let tail = &head[prefix.len()..];
        if !(pending.is_empty()
            || pending == "n" && tail == "ん"
            || slime_romaji::kana_continuations(pending).any(|k| tail.starts_with(k)))
        {
            return None;
        }
        let choice = homophones::resolve(&self.dictionary, head, left, right)?;
        choice.contextual.then(|| (head.to_owned(), choice.surface))
    }

    // Apply to automatic guesses only, including the frames between kana.
    // A longer noun must not steal the particle in 触れるのかわからない.
    pub(super) fn filter_predicate_suggestions(&self, menu: &mut Vec<String>) {
        let reading = self.reading.as_str();
        let shown = self
            .live_preview
            .as_ref()
            .map_or(reading, |p| p.surface.as_str());
        if let (Some(left), _) = self.conversion_contexts(None)
            && predicate::inflected(reading, left.trim_end_matches([' ', '　'])).is_some()
        {
            menu.clear();
            return;
        }
        if shown.ends_with("デザイン") && self.romaji.pending() == "d" {
            menu.clear();
            return;
        }
        // An explicit long vowel or a continuation with one can be a
        // single loanword across an apparent particle or verb boundary.
        let loanword = |word: &str| {
            word.contains('ー')
                && word
                    .chars()
                    .all(|c| c == 'ー' || super::is_katakana_character(c))
                && (reading.contains('ー')
                    || self
                        .conversion_contexts(None)
                        .0
                        .is_some_and(|s| !s.is_empty()))
        };
        if let Some((kana, suffix)) = reading.rsplit_once('の') {
            let displayed = shown.rsplit_once('の').map(|(head, _)| head);
            let verb = displayed.filter(|head| self.dictionary.ends_completion_verb(kana, head));
            // Do not infer a question from the pronunciation alone.
            // 学校の川… has the same final sound as 買うのか…
            if let Some(particle) = suffix
                .chars()
                .next()
                .filter(|c| matches!(c, 'か' | 'が' | 'で' | 'に' | 'は' | 'を' | 'も' | 'だ'))
                && (verb.is_some()
                    || self.dictionary.has_terminal_verb(kana)
                    || kana.ends_with("する")
                    || displayed.is_some_and(|head| {
                        head.ends_with(['る', 'た', 'い'])
                            && head.contains(super::is_kanji_character)
                    }))
            {
                let chain =
                    &reading[kana.len()..kana.len() + 'の'.len_utf8() + particle.len_utf8()];
                menu.retain(|s| s.contains(chain));
            }
            // A visible noun followed by の is also a boundary. Do not
            // offer a name that replaces it (伊藤の → 井藤ノノハ).
            let anchor = verb.or_else(|| {
                displayed.filter(|head| {
                    suffix.is_empty()
                        && head.contains(super::is_live_converted_character)
                        && self.dictionary.has_exact_entry(kana, head)
                })
            });
            if let Some(head) = anchor {
                menu.retain(|s| {
                    loanword(s)
                        || s.strip_prefix(head)
                            .is_some_and(|tail| tail.starts_with('の'))
                });
                return;
            }
        }
        if self.romaji.pending().is_empty() && self.dictionary.ends_completion_verb(reading, shown)
        {
            // Wait for the first key of a following word (教わる → 教わる側).
            menu.retain(|s| loanword(s));
        }
    }

    // A complete verb alone does not imply a question. Wait for の
    // and respect a trailing consonant (のd can still become ので).
    fn potential_completion(&self, prefix: &str, pending: &str) -> Option<(String, String)> {
        if let Some(verb) = prefix.strip_suffix('の')
            && let Some(stem) = verb.strip_suffix('る')
            && matches!(pending, "" | "k")
        {
            if let Some(word) = self.dictionary.potential_stem(stem) {
                return Some((format!("{prefix}か"), format!("{word}るのか")));
            }
            // Already recorded verbs need no new lexical entry. Only
            // extend the displayed form on explicit phonetic evidence.
            let visible = self.live_preview.as_ref()?.surface.strip_suffix('の')?;
            if pending == "k" && self.dictionary.ends_completion_verb(verb, visible) {
                return Some((format!("{prefix}か"), format!("{visible}のか")));
            }
        }
        if matches!(pending, "" | "r")
            && prefix.ends_with(['え', 'け', 'げ', 'せ', 'て', 'ね', 'べ', 'め', 'れ'])
        {
            let word = self.dictionary.potential_stem(prefix)?;
            return Some((format!("{prefix}る"), format!("{word}る")));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EnginePreferences, InputEvent, SlimeAction};

    fn engine(left: &str, keys: &str) -> SlimeEngine {
        let mut e = SlimeEngine::bundled();
        e.set_preferences(EnginePreferences {
            live_conversion: true,
            history_completion: true,
            history_learning: true,
            ..EnginePreferences::default()
        });
        e.set_external_context(left, "");
        for c in keys.chars() {
            e.handle(InputEvent::Character(c));
        }
        e
    }

    #[test]
    fn potential_verb_questions_preserve_the_verb_at_every_key() {
        for (left, keys, base, expected) in [
            ("", "sawarerunoka", "触れる", "触れるのか"),
            ("これを", "sawarerunoka", "触れる", "触れるのか"),
            ("", "tatakerunoka", "叩ける", "叩けるのか"),
            ("", "mogurerunoka", "潜れる", "潜れるのか"),
            ("", "tsunorerunoka", "募れる", "募れるのか"),
        ] {
            let mut e = engine(left, "");
            for (i, c) in keys.chars().enumerate() {
                e.handle(InputEvent::Character(c));
                let state = e.snapshot();
                if i + 1 >= keys.len() - 4 {
                    assert!(state.preedit.starts_with(base), "{keys}: {state:?}");
                }
                if i + 1 == keys.len() - 4 || i + 1 == keys.len() {
                    assert_eq!(state.candidates, Vec::<String>::new(), "{keys}");
                }
            }
            assert_eq!(e.snapshot().preedit, expected);
            e.handle(InputEvent::Space);
            assert_eq!(e.snapshot().preedit, expected);
            assert!(!e.snapshot().candidates.iter().any(|c| c.contains("割れる")));
        }
    }

    #[test]
    fn potential_completion_respects_boundaries_and_the_next_syllable() {
        for keys in ["sawarerunod", "sawarerunog", "sawarerunoh"] {
            let e = engine("", keys);
            assert!(!e.snapshot().candidates.iter().any(|w| w == "触れるのか"));
        }
        let mut e = engine("", "sawarerunoka");
        for ch in "wakaranai".chars() {
            e.handle(InputEvent::Character(ch));
            assert!(
                e.snapshot()
                    .candidates
                    .iter()
                    .all(|c| c.starts_with("触れるのか"))
            );
        }
        let mut e = engine("", "");
        e.set_external_context("これを", "か");
        assert!(e.committed_completion("さわれるの", "k").is_none());
        for (keys, expected) in [
            ("sawareruno", "触れるの"),
            ("sawarenai", "触れない"),
            ("sawaremasu", "触れます"),
            ("sawarerunodesuka", "触れるのですか"),
            ("sawarerunokawakaranai", "触れるのかわからない"),
        ] {
            let mut e = engine("", keys);
            assert_eq!(e.snapshot().preedit, expected, "{keys}");
            assert!(
                e.handle(InputEvent::Enter)
                    .contains(&SlimeAction::Commit(expected.into()))
            );
        }
    }

    #[test]
    fn questions_do_not_turn_into_nouns_and_nouns_still_complete() {
        for verb in [
            "kau", "yomu", "otosu", "aruku", "oyogu", "asobu", "matsu", "sawareru",
        ] {
            let mut e = engine("", verb);
            for ch in "nokawakaranai".chars() {
                e.handle(InputEvent::Character(ch));
                for candidate in e.snapshot().candidates {
                    assert!(
                        !candidate.contains("の川") && !candidate.contains("ノ川"),
                        "{candidate}"
                    );
                }
            }
        }
        let e = engine("", "gakkounokawaka");
        let mut menu = vec!["学校の川上".to_owned()];
        e.filter_predicate_suggestions(&mut menu);
        assert_eq!(menu, ["学校の川上"]);
        for (keys, expected) in [
            ("haorerunokawakaranai", "羽織れるのかわからない"),
            ("sawarerunokawakaranai", "触れるのかわからない"),
        ] {
            let mut e = engine("", keys);
            assert_eq!(e.snapshot().preedit, expected);
            e.handle(InputEvent::Space);
            assert_eq!(e.snapshot().preedit, expected);
        }
    }

    #[test]
    fn automatic_menus_keep_the_displayed_noun_and_particle() {
        for (keys, lead) in [
            ("itouno", "伊藤の"),
            ("itounon", "伊藤の"),
            ("kurasuno", "クラスの"),
            ("aisuno", "アイスの"),
        ] {
            let e = engine("", keys);
            let snapshot = e.snapshot();
            assert!(snapshot.preedit.starts_with(lead), "{keys}: {snapshot:?}");
            assert!(
                snapshot.candidates.iter().all(|w| w.starts_with(lead)),
                "{keys}: {snapshot:?}"
            );
        }
        let e = engine("", "osowaru");
        assert_eq!(e.snapshot().candidates, Vec::<String>::new());
    }

    #[test]
    fn design_compounds_keep_the_sentence_while_typing() {
        for (keys, lead) in [
            ("konodezain", "この"),
            ("sonodezain", "その"),
            ("imadezain", "今"),
            ("purojekutonodezain", "プロジェクトの"),
            ("konokinounodezain", "この機能の"),
            ("mazudezain", "まず"),
            ("atarashiidezain", "新しい"),
            ("dezainn", ""),
        ] {
            let mut e = engine("", keys);
            for (key, tail) in [
                ('d', "d"),
                ('o', "ド"),
                ('k', "ドk"),
                ('k', "ドッk"),
                ('u', "ドック"),
            ] {
                e.handle(InputEvent::Character(key));
                assert_eq!(
                    e.snapshot().preedit,
                    format!("{lead}デザイン{tail}"),
                    "{keys}"
                );
                if tail != "ドッk" {
                    assert!(
                        e.snapshot().candidates.is_empty(),
                        "{keys} {tail} {:?}",
                        e.snapshot().candidates
                    );
                }
            }
        }
    }

    #[test]
    fn inflected_verbs_cross_one_particle_only() {
        for (left, keys, expected) in [
            ("記事を", "kaku", "書く"),
            ("絵", "wokaita", "を描いた"),
            ("写真を", "totte", "撮って"),
            ("猫", "wokawanai", "を飼わない"),
            ("道具を", "tsukaeru", "使える"),
            ("ギターを", "hikenai", "弾けない"),
            ("風邪を", "naoshiteiru", "治している"),
            ("友達に", "atta", "会った"),
        ] {
            let mut e = engine(left, keys);
            assert_eq!(e.snapshot().preedit, expected, "{left}{keys}");
            assert!(e.snapshot().candidates.is_empty(), "{left}{keys}");
            e.handle(InputEvent::Space);
            assert_eq!(e.snapshot().preedit, expected, "Space {left}{keys}");
        }
        for (left, reading) in [
            ("猫を", "かいた"),
            ("記事を", "かった"),
            ("絵を", "をかいた"),
            ("道具", "つかう"),
            ("友達を", "あった"),
        ] {
            assert!(predicate::inflected(reading, left).is_none());
        }
    }

    #[test]
    fn verbs_keep_their_objects_across_commit_and_in_live_conversion() {
        for (left, keys, expected) in [
            ("", "nosetai", "載せたい"),
            ("READMEに", "nosetai", "載せたい"),
            (
                "",
                "konodezaindokkuwokyouyuusuru",
                "このデザインドックを共有する",
            ),
            ("", "mazudezaindokkuwokaku", "まずデザインドックを書く"),
            (
                "",
                "atarashiidezaindokkuwotsukuru",
                "新しいデザインドックを作る",
            ),
            ("", "konodezaindokyumentowo", "このデザインドキュメントを"),
            ("", "konodezaindoha", "このデザイン度は"),
            ("ブログに写真を", "nosetai", "載せたい"),
            ("友達を車に", "nosetai", "乗せたい"),
            ("子どもを", "noseru", "乗せる"),
            ("", "kurumaninosetai", "車に乗せたい"),
            ("", "shashinwonosetai", "写真を載せたい"),
            ("本を", "kaitai", "買いたい"),
            ("文章を", "naoshitai", "直したい"),
            ("風邪を", "naoshitai", "治したい"),
            ("動画を", "mitai", "見たい"),
            ("辞書を", "tsukaitai", "使いたい"),
            ("犬を", "kaitai", "飼いたい"),
            ("写真を", "toritai", "撮りたい"),
            ("休みを", "toritai", "取りたい"),
            ("絵を", "kakitai", "描きたい"),
            ("コードを", "kakitai", "書きたい"),
            ("ギターを", "hikitai", "弾きたい"),
            ("話を", "kikitai", "聞きたい"),
            ("音楽を", "kikitai", "聴きたい"),
        ] {
            let mut e = engine(left, keys);
            assert_eq!(e.snapshot().preedit, expected, "{left} {keys}");
            assert!(
                e.snapshot().candidates.is_empty(),
                "{left} {keys} {:?}",
                e.snapshot().candidates
            );
            e.handle(InputEvent::Space);
            assert_eq!(e.snapshot().preedit, expected, "Space {left} {keys}");
        }
    }
    #[test]
    fn tab_uses_the_committed_context_but_only_learns_the_complete_target() {
        for (left, keys, word, full) in [
            (
                "",
                "konodezaindokk",
                "このデザインドック",
                "このでざいんどっく",
            ),
            ("デザイン", "dokk", "ドック", "どっく"),
            ("記事を", "kaitekuda", "書いてください", "かいてください"),
            ("絵", "wokaiteir", "を描いている", "をかいている"),
            ("写真を", "tottekudas", "撮ってください", "とってください"),
            ("写真", "wonoseta", "を載せたい", "をのせたい"),
            ("", "sawarer", "触れる", "さわれる"),
            ("", "sawareruno", "触れるのか", "さわれるのか"),
            ("これを", "sawarerunok", "触れるのか", "さわれるのか"),
            ("", "yomerunok", "読めるのか", "よめるのか"),
            ("写真を", "noseta", "載せたい", "のせたい"),
            ("車に", "noset", "乗せたい", "のせたい"),
            ("コードを", "kakita", "書きたい", "かきたい"),
            ("絵を", "kakita", "描きたい", "かきたい"),
            ("動画を", "mita", "見たい", "みたい"),
            ("辞書を", "tsukait", "使いたい", "つかいたい"),
            ("犬を", "kaim", "飼います", "かいます"),
            ("変換の", "seid", "精度", "せいど"),
            ("社会保障", "sei", "制度", "せいど"),
            ("入力の", "hoka", "補完", "ほかん"),
            ("線形", "hoka", "補間", "ほかん"),
        ] {
            let mut e = engine(left, keys);
            let short = e.reading.clone();
            assert_eq!(
                e.snapshot().candidates.first().map(String::as_str),
                Some(word),
                "{left} {keys}"
            );
            assert!(
                e.handle(InputEvent::AcceptCandidate)
                    .contains(&SlimeAction::Commit(word.to_owned()))
            );
            assert_eq!(e.user_data.exact_history_surfaces(full), [word], "{keys}");
            assert_eq!(e.user_data.exact_history_surfaces(&short), [] as [&str; 0]);
        }
    }

    #[test]
    fn inflections_do_not_flash_a_competing_word() {
        for (left, keys, expected, rejected) in [
            ("ブログに", "nosetainodesu", "載せたいのです", "世帯"),
            ("車に", "nosetaindesu", "乗せたいんです", "載せ"),
            ("犬を", "kaitai", "飼いたい", "書"),
            ("風邪を", "naoshitai", "治したい", "直"),
        ] {
            let mut e = engine(left, "");
            for c in keys.chars() {
                e.handle(InputEvent::Character(c));
                assert!(!e.snapshot().preedit.contains(rejected), "{left} {keys}");
            }
            assert_eq!(e.snapshot().preedit, expected);
        }
    }

    #[test]
    fn a_matching_object_beats_an_unrelated_frequent_choice() {
        let mut e = engine("犬を", "");
        for _ in 0..5 {
            e.user_data.record("かいたい", "買いたい");
        }
        assert_eq!(e.user_data.completion_surfaces("かい", 1), ["買いたい"]);
        for c in "kait".chars() {
            e.handle(InputEvent::Character(c));
        }
        assert_eq!(e.snapshot().candidates[0], "飼いたい");
    }

    #[test]
    fn a_prediction_is_not_a_replacement_for_the_typed_past_tense() {
        let mut e = engine("ブログに写真を", "noseta");
        assert_eq!(e.snapshot().candidates[0], "載せたい");
        assert!(
            e.handle(InputEvent::Enter)
                .contains(&SlimeAction::Commit("載せた".into()))
        );
    }

    #[test]
    fn committed_particles_keep_the_object_but_are_never_inserted_twice() {
        let mut e = engine("", "shashin");
        e.handle(InputEvent::Space);
        assert!(
            e.handle(InputEvent::Enter)
                .contains(&SlimeAction::Commit("写真".into()))
        );
        for c in "wo".chars() {
            e.handle(InputEvent::Character(c));
        }
        assert!(
            e.handle(InputEvent::Enter)
                .contains(&SlimeAction::Commit("を".into()))
        );
        for c in "nosetai".chars() {
            e.handle(InputEvent::Character(c));
            assert!(!e.snapshot().preedit.contains("世帯"));
            if e.reading == "のせた" {
                assert_eq!(
                    e.snapshot().candidates.first().map(String::as_str),
                    Some("載せたい")
                );
            }
        }
        assert_eq!(e.snapshot().preedit, "載せたい");
        assert!(
            e.handle(InputEvent::Enter)
                .contains(&SlimeAction::Commit("載せたい".into()))
        );
    }

    #[test]
    fn do_not_rewrite_households_or_cross_boundaries_or_private_mode() {
        let mut e = engine("全国", "nosetai");
        assert_eq!(e.snapshot().preedit, "の世帯");
        e.handle(InputEvent::Space);
        assert_eq!(e.snapshot().preedit, "の世帯");
        let mut e = engine("車に。", "");
        assert!(e.committed_completion("のせた", "").is_none());
        e.set_external_context("写真を", "");
        assert!(e.committed_completion("のせ", "k").is_none());
        e.set_external_context("写真を", "いです");
        assert!(e.committed_completion("のせた", "").is_none());
        e.set_external_context("変換の", "");
        assert!(e.committed_completion("せい", "k").is_none());
        e.set_external_context("車に", "");
        e.set_preferences(EnginePreferences {
            private_mode: true,
            ..e.preferences
        });
        assert!(e.committed_completion("のせた", "").is_none());
        assert!(e.committed_completion("さわれるの", "k").is_none());
        for c in "noseta".chars() {
            e.handle(InputEvent::Character(c));
        }
        assert_eq!(e.snapshot().candidates, Vec::<String>::new());
    }
}
