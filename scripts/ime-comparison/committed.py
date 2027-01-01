"""Measure suggestions after a gold left context, never as part of the marked text."""
import argparse
import csv
from pathlib import Path

from compare import Slime
from completion import GSD, PUD, PUD_SHA, VALIDATION, corpus, romaji


def cases():
    pairs = set()
    sources = [(GSD.with_name(f"ja_gsd-ud-{split}.conllu"), sha) for split, sha in VALIDATION]
    for path, sha in [*sources, (PUD, PUD_SHA)]:
        pairs.update(corpus(path, sha, context=True, committed=True))
    return sorted(pairs)


def evaluate(engine, pairs, dest):
    if not pairs:
        raise ValueError("No committed contexts")
    dest.parent.mkdir(parents=True, exist_ok=True)
    with dest.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["left", "reading", "expected", "predictions", "finished"])
        shown = first = top3 = finished = 0
        for left, reading, word in pairs:
            menu = engine.replay(romaji(reading[:-2]), left=left, candidates=True, tab=True)[:3]
            end = engine.replay(romaji(reading), left=left, candidates=True)
            shown += bool(menu)
            first += menu[:1] == [word]
            top3 += word in menu
            finished += bool(end)
            writer.writerow([left, reading, word, "|".join(menu), "|".join(end)])
    print(f"cases={len(pairs)} menus={shown} first={first} top3={top3} finished={finished}")
    if shown:
        print(f"precision={first / shown:.2%} coverage={shown / len(pairs):.2%}")


def compare(baseline, current):
    def read(path):
        with path.open(encoding="utf-8", newline="") as f:
            return list(csv.DictReader(f, delimiter="\t"))

    old, new = read(baseline), read(current)
    lost_first = lost_top3 = extra = 0
    for a, b in zip(old, new, strict=True):
        if any(a[key] != b[key] for key in ("left", "reading", "expected")):
            raise ValueError("Mismatched committed-context inputs")
        target = b["expected"]
        before = a["predictions"].split("|")
        after = b["predictions"].split("|")
        lost_first += before[0] == target and after[0] != target
        lost_top3 += target in before and target not in after
        extra += not a["finished"] and bool(b["finished"])
    if lost_first or lost_top3 or extra:
        raise SystemExit(f"lost first={lost_first} top3={lost_top3} new finished menus={extra}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--baseline-tsv", type=Path)
    args = parser.parse_args()
    if args.baseline_tsv and args.baseline_tsv.resolve() == args.output.resolve():
        parser.error("Use different files for the baseline and the new results")
    evaluate(Slime.installed(args.bundle), cases(), args.output)
    if args.baseline_tsv:
        compare(args.baseline_tsv, args.output)
