//! Reuse the text before the caret without including it in the replacement
//! range or learning it as part of the word accepted with Tab.
use super::{SlimeEngine, hokan, homophones, predicate};

impl SlimeEngine {
    pub(super) fn committed_completion(
        &self,
        prefix: &str,
        pending: &str,
    ) -> Option<(String, String)> {
        let (left, right) = self.conversion_contexts(None);
        let left = left?.trim_end_matches([' ', '　']);
        if left.is_empty()
            || self.live_preview_suppressed
            || self
                .user_data
                .exact_dictionary_surfaces(prefix)
                .next()
                .is_some()
        {
            return None;
        }
        if let Some(pair) = predicate::completion(&self.dictionary, prefix, pending, left) {
            return (!right.starts_with(&pair.0[prefix.len()..])).then_some(pair);
        }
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
    fn verbs_keep_their_objects_across_commit_and_in_live_conversion() {
        for (left, keys, expected) in [
            ("", "nosetai", "載せたい"),
            ("READMEに", "nosetai", "載せたい"),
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
            ("写真", "wonoseta", "を載せたい", "をのせたい"),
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
        for c in "noseta".chars() {
            e.handle(InputEvent::Character(c));
        }
        assert_eq!(e.snapshot().candidates, Vec::<String>::new());
    }
}
