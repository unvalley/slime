//! Export bounded pairwise features for scripts/ime-comparison/train_live_ranker.py.
use slime_converter::Dictionary;
use slime_core::SentenceModel;
use std::io::{self, BufRead, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("missing sentence model")?;
    let model = SentenceModel::load(std::fs::read(path)?).ok_or("invalid sentence model")?;
    let dict = Dictionary::bundled();
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut row = Vec::with_capacity(5 * 65 * 4);
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (reading, surface) = line.split_once('\t').ok_or("missing surface")?;
        row.clear();
        model.training_pairs(
            dict.sentence_paths(reading, 80),
            surface,
            |label, values| {
                row.extend_from_slice(&f32::from(label).to_le_bytes());
                for v in values {
                    row.extend_from_slice(&v.to_le_bytes());
                }
            },
        );
        out.write_all(&row)?;
    }
    out.flush()?;
    Ok(())
}
