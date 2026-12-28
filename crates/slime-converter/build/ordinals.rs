//! Compile numbered headings as a unit. The ordinary counter lattice
//! cannot tell 一章 from 一勝, and loses the sokuon in だいいっしょう.
use super::{BTreeMap, Entry};

const DIGITS: [(&str, &str); 10] = [
    ("", ""),
    ("いち", "一"),
    ("に", "二"),
    ("さん", "三"),
    ("よん", "四"),
    ("ご", "五"),
    ("ろく", "六"),
    ("なな", "七"),
    ("はち", "八"),
    ("きゅう", "九"),
];

pub(super) fn add(entries: &mut BTreeMap<String, Vec<Entry>>) {
    for n in 1..=99 {
        let (tens, unit) = (n / 10, n % 10);
        let (mut kana, mut kanji) = (String::from("だい"), String::from("第"));
        if tens != 0 {
            if tens > 1 {
                kana.push_str(DIGITS[tens].0);
                kanji.push_str(DIGITS[tens].1);
            }
            kana.push_str("じゅう");
            kanji.push('十');
        }
        kana.push_str(DIGITS[unit].0);
        kanji.push_str(DIGITS[unit].1);
        for (suffix, counter) in [
            ("しょう", '章'),
            ("せつ", '節'),
            ("じょう", '条'),
            ("わ", '話'),
            ("かい", '回'),
            ("ぶ", '部'),
            ("かん", '巻'),
            ("こう", '項'),
        ] {
            let mut insert = |stem: &str| {
                let block = entries.entry(format!("{stem}{suffix}")).or_default();
                // Match the POS of 第 and the counter, so particles can
                // follow a heading just as they follow standalone 章.
                for (surface, word_cost) in [
                    (format!("第{n}{counter}"), 2700),
                    (format!("{kanji}{counter}"), 3750),
                ] {
                    block.push(Entry {
                        surface,
                        left_id: 2639,
                        right_id: if counter == '回' { 2014 } else { 2011 },
                        word_cost,
                    });
                }
            };
            insert(&kana);
            let k_row = suffix.starts_with('か') || suffix.starts_with('こ');
            if k_row || suffix.starts_with(['し', 'せ']) {
                let contracted = match unit {
                    1 => Some(("いち", "いっ")),
                    6 if k_row => Some(("ろく", "ろっ")),
                    8 => Some(("はち", "はっ")),
                    0 => Some(("じゅう", "じゅっ")),
                    _ => None,
                };
                if let Some((ending, short)) = contracted {
                    let head = kana.strip_suffix(ending).expect("generated digit suffix");
                    insert(&format!("{head}{short}"));
                    if unit == 0 {
                        insert(&format!("{head}じっ"));
                    }
                }
            }
        }
    }
}
