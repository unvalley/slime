//! Extend a displayed loanword without re-converting its sentence prefix.
//! Keep ambiguous intermediate forms provisional until the next syllable.
use super::{SlimeEngine, homophones::Choice};

const TERMS: &[(&str, &str)] = &[
    ("どっく", "ドック"),
    ("どきゅめんと", "ドキュメント"),
    ("しすてむ", "システム"),
    ("れびゅー", "レビュー"),
];

impl SlimeEngine {
    fn design_tail<'a>(&self, reading: &'a str) -> Option<(&'a str, &str)> {
        if reading.starts_with(['ど', 'し', 'れ'])
            && TERMS.iter().any(|(kana, _)| kana.starts_with(reading))
            && self
                .conversion_contexts(None)
                .0
                .is_some_and(|s| s.ends_with("デザイン"))
        {
            return Some((reading, ""));
        }
        let last = self.live_preview.as_ref()?;
        let (_, suffix) = reading.rsplit_once("でざいん")?;
        if !suffix.is_empty()
            && let Some((_, old)) = last.reading.rsplit_once("でざいん")
            && last.reading.strip_suffix(old) == reading.strip_suffix(suffix)
            && suffix.starts_with(old)
            && let Some((lead, _)) = last.surface.rsplit_once("デザイン")
        {
            return Some((suffix, &last.surface[..lead.len() + "デザイン".len()]));
        }
        None
    }

    pub(super) fn loanword_preview(&self, reading: &str) -> Option<Choice> {
        // A single n may otherwise leave an earlier split frozen until
        // the next vowel (園でざいんd). Reopen at the complete noun.
        if let Some(head) = reading.strip_suffix("でざいん") {
            let surface = match head {
                "" | "この" | "その" | "あの" | "どの" => format!("{head}デザイン"),
                _ => {
                    let best = self.dictionary.convert_best(reading)?.surface;
                    if best.ends_with("デザイン") {
                        best
                    } else {
                        format!("{}デザイン", self.dictionary.convert_best(head)?.surface)
                    }
                }
            };
            return Some(Choice {
                surface,
                contextual: false,
            });
        }
        let (tail, lead) = self.design_tail(reading)?;
        let (_, word) = TERMS.iter().find(|(kana, _)| kana.starts_with(tail))?;
        // シ / レ can start an independent word; wait for another mora.
        if tail != "ど" && tail.len() == 'あ'.len_utf8() {
            return None;
        }
        Some(Choice {
            surface: format!("{lead}{}", &word[..tail.len()]),
            contextual: false,
        })
    }

    pub(super) fn loanword_completion(
        &self,
        reading: &str,
        pending: &str,
    ) -> Option<(String, String)> {
        let (tail, lead) = self.design_tail(reading)?;
        if tail.len() < 2 * 'あ'.len_utf8() {
            return None;
        }
        let (kana, word) = TERMS.iter().find(|(kana, _)| kana.starts_with(tail))?;
        let rest = &kana[tail.len()..];
        if rest.is_empty()
            || (!pending.is_empty()
                && !slime_romaji::kana_continuations(pending).any(|k| rest.starts_with(k)))
        {
            return None;
        }
        Some((format!("{reading}{rest}"), format!("{lead}{word}")))
    }
}
