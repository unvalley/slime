"""Compare top-k recall on natural nouns, including out-of-dictionary words."""
import argparse
import csv
import hashlib
from pathlib import Path
import re

from compare import OUTPUT, ROOT, Slime
from sentences import GSD, GSD_SHA, token_reading


def nouns():
    data = GSD.read_bytes()
    if hashlib.sha256(data).hexdigest() != GSD_SHA:
        raise ValueError("Unexpected GSD release")
    pairs = set()
    for line in data.decode().splitlines():
        if not line or line.startswith("#"):
            continue
        token = line.split("\t")
        if token[3] not in {"NOUN", "PROPN"}:
            continue
        if not re.fullmatch("[ぁ-んァ-ヶ一-龥々ー]+", token[1]):
            continue
        reading = token_reading(token[1], token[-1])
        if re.fullmatch("[ぁ-んー]{6,}", reading):
            pairs.add((reading, token[1]))
    return sorted(pairs)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=ROOT / "target/release/libslime_ffi.dylib")
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=OUTPUT / "gsd-completion.tsv")
    args = parser.parse_args()
    pairs = nouns()
    prefixes = sorted({reading[:-2] for reading, _ in pairs})
    results = {}
    for name, library in (("baseline", args.baseline), ("current", args.library)):
        engine = Slime(library)
        results[name] = {p: engine.replay(p, candidates=True)[:3] for p in prefixes}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["reading", "expected", "baseline", "current"])
        for reading, expected in pairs:
            writer.writerow([reading, expected, *("|".join(r[reading[:-2]]) for r in results.values())])
    print("nouns", len(pairs), "distinct prefixes", len(prefixes))
    lost = set()
    for k in (1, 3):
        previous, current = ({(r, w) for r, w in pairs if w in output[r[:-2]][:k]}
                             for output in results.values())
        lost.update(previous - current)
        print(f"top{k}", len(previous), len(current), "gains", len(current - previous),
              "losses", len(previous - current))
    if lost:
        raise SystemExit(f"{len(lost)} previously correct words lost at least one cutoff. See {args.output}")


if __name__ == "__main__":
    main()
