//! A period followed by a clock hour is one time expression. Index
//! whole readings so the number parser need not reinterpret 午後 as 55
//! or 午前 as 5000. Keep the numeric alternatives for explicit selection.
use super::{BTreeMap, Entry};

const HOURS: &[(&str, u8)] = &[
    ("れい", 0),
    ("ぜろ", 0),
    ("いち", 1),
    ("に", 2),
    ("さん", 3),
    ("よ", 4),
    ("よん", 4),
    ("ご", 5),
    ("ろく", 6),
    ("しち", 7),
    ("なな", 7),
    ("はち", 8),
    ("く", 9),
    ("きゅう", 9),
    ("じゅう", 10),
    ("じゅういち", 11),
    ("じゅうに", 12),
];

pub(super) fn add(entries: &mut BTreeMap<String, Vec<Entry>>) {
    for (period, label) in [("ごぜん", "午前"), ("ごご", "午後")] {
        for &(hour, value) in HOURS {
            for (suffix, counter, right_id) in [
                ("じ", "時", 2007),
                ("じはん", "時半", 2109),
                ("じかん", "時間", 2011),
            ] {
                entries
                    .entry(format!("{period}{hour}{suffix}"))
                    .or_default()
                    .push(Entry {
                        surface: format!("{label}{value}{counter}"),
                        // Match the period and the hour counter respectively.
                        left_id: 1909,
                        right_id,
                        word_cost: 1500,
                    });
            }
        }
    }
}
