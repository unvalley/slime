"""Replay the fixed expression lexicon through the installed high-accuracy engines."""
import argparse
from collections import Counter
import csv
from pathlib import Path
import re

from compare import OUTPUT, ROOT, Slime
from regression import trace
from sentences import romaji
from transitions import changes


def expressions():
    source = ROOT / "crates/slime-core/src/expressions.rs"
    table = source.read_text().split("expressions! {", 1)[1].split("}", 1)[0]
    for line in table.strip().splitlines():
        match = re.fullmatch(r'"(.+?)" "(.+?)" => "(.+?)" "(.+?)", [0-9]+;', line.strip())
        if not match:
            raise ValueError(f"Unrecognized expression: {line}")
        head, tail, first, last = match.groups()
        yield head + tail, first + last


def measure(engine, reading, word):
    keys = romaji(reading)
    updates = trace(engine, keys)
    live = updates[-1]
    space = engine.replay(keys)[1]
    menu = engine.replay(romaji(reading[:-2]), candidates=True, tab=True)
    after = engine.replay(keys, candidates=True)
    unstable = sum(kind != "retained" for _, kind, *_ in changes(updates))
    scores = Counter(live=int(live == word), space=int(space == word),
                     first=int(word in menu[:1]), top3=int(word in menu[:3]),
                     unstable=unstable, after=int(bool(after)))
    return scores, [live, space, "|".join(menu), unstable, "|".join(after)]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-bundle", type=Path, required=True)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=OUTPUT / "expressions.tsv")
    args = parser.parse_args()
    engines = [Slime.installed(path) for path in (args.baseline_bundle, args.bundle)]
    totals = [Counter(), Counter()]
    paired = Counter()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f, delimiter="\t")
        writer.writerow(["reading", "word", "version", "live", "space", "menu", "unstable", "after"])
        for reading, word in expressions():
            results = []
            for engine, total, version in zip(engines, totals, ("before", "after"), strict=True):
                scores, fields = measure(engine, reading, word)
                writer.writerow([reading, word, version, *fields])
                total.update(scores)
                results.append(scores)
            old, new = results
            paired["count"] += 1
            for metric in ("first", "top3", "live", "space"):
                paired["lost_" + metric] += old[metric] > new[metric]
            paired["more_rewrites"] += old["unstable"] < new["unstable"]
            paired["fewer_rewrites"] += old["unstable"] > new["unstable"]
    print("lexicon checks", dict(paired))
    print("before", dict(totals[0]))
    print("after", dict(totals[1]))
    if not paired["count"] or totals[1]["unstable"] > totals[0]["unstable"] or totals[1]["after"]:
        raise SystemExit("Review expression display regressions")
    if any(value for key, value in paired.items() if key.startswith("lost_")):
        raise SystemExit("Previously correct expressions were lost")


if __name__ == "__main__":
    main()
