"""Count transient rewrites of converted text, including returns to the previous spelling."""
import argparse
from collections import Counter
import csv
from pathlib import Path
import re

from compare import OUTPUT, Slime
from regression import trace
from sentences import cases


def changes(updates):
    # A pending consonant disappearing is normal. Count changes only
    # where an already converted character was removed or replaced.
    text = [re.sub("[a-z]+$", "", s) for s in updates]
    for i, (old, new) in enumerate(zip(text, text[1:]), 1):
        if new.startswith(old):
            continue
        offset = next((k for k, (x, y) in enumerate(zip(old, new)) if x != y), len(new))
        if not re.search("[一-鿿ァ-ヺ]", old[offset:]):
            continue
        # At the first changed position, did the new spelling last?
        # An A -> B -> A oscillation counts just once, at A -> B.
        for later in text[i + 1:]:
            if later[:offset + 1] != new[:offset + 1]:
                kind = "reverted" if later.startswith(old[:offset + 1]) else "changed_again"
                yield i, kind, old, new, later
                break
        else:
            yield i, "retained", old, new, ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline-bundle", type=Path, required=True)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--output", type=Path, default=OUTPUT / "transitions.tsv")
    parser.add_argument("--strict", action="store_true",
                        help="Fail on any lost exact match or sentence with more transient rewrites")
    args = parser.parse_args()
    engines = [Slime.installed(path) for path in (args.baseline_bundle, args.bundle)]
    totals = [Counter(), Counter()]
    paired = Counter()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", encoding="utf-8", newline="") as f:
        writer = csv.writer(f, delimiter="\t")
        writer.writerow(["keys", "engine", "position", "kind", "old", "new", "later"])
        for keys, _, expected in cases("general"):
            results = []
            for engine, name, counts in zip(engines, ("previous", "current"), totals, strict=True):
                values = trace(engine, keys)
                counts["keys"] += len(keys)
                exact = values[-1] == expected
                counts["exact"] += exact
                transient = 0
                for index, kind, old, new, later in changes(values):
                    counts[kind] += 1
                    transient += kind in ("reverted", "changed_again")
                    writer.writerow([keys, name, index, kind, old, new, later])
                results.append((exact, transient))
            (was_exact, before), (is_exact, after) = results
            paired["gained"] += is_exact and not was_exact
            paired["lost"] += was_exact and not is_exact
            paired["fewer_rewrites"] += after < before
            paired["more_rewrites"] += after > before
    print("paired sentences", dict(paired))
    print("previous", dict(totals[0]))
    print("current", dict(totals[1]))
    if args.strict and (paired["lost"] or paired["more_rewrites"]):
        raise SystemExit("Review individual sentence regressions")
    if (totals[1]["exact"] < totals[0]["exact"] or
            totals[1]["reverted"] > totals[0]["reverted"] or
            totals[1]["changed_again"] > totals[0]["changed_again"]):
        raise SystemExit("Review conversion and transition regressions")


if __name__ == "__main__":
    main()
