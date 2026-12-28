"""Investigate every Apple-only win and regression against a previous Slime."""
import argparse
from collections import Counter
import csv
from difflib import SequenceMatcher
import json
from pathlib import Path
import re

from compare import OUTPUT, Slime
from regression import trace
from sentences import cases
from transitions import changes


def difference(shown, expected):
    # Describe observable text differences. An edit span is not a word
    # boundary and the class does not identify the cause of the error.
    edits = [(shown[i:j], expected[a:b])
             for op, i, j, a, b in SequenceMatcher(None, shown, expected).get_opcodes()
             if op != "equal"]
    if len(edits) != 1:
        return "multiple"
    current, correct = edits[0]
    if re.fullmatch("[ぁ-んー]+", current):
        return "kana-katakana" if re.fullmatch("[ァ-ヺー]+", correct) else "literal"
    if re.fullmatch("[ぁ-んー]+", correct):
        return "overconversion"
    if all(re.fullmatch("[一-鿿]+", text) for text in (current, correct)):
        return "kanji"
    return "mixed"


def analyze(engine, inputs, apple, output, previous=None, candidate=None):
    if [r[:2] for r in apple] != [[keys, ""] for keys, _, _ in inputs]:
        raise ValueError("Missing or stale Apple results")
    summary = Counter()
    movement = Counter()
    breakdown = Counter()
    output.parent.mkdir(parents=True, exist_ok=True)
    groups = Counter()
    with output.open("w", encoding="utf-8", newline="") as file:
        writer = csv.writer(file, delimiter="\t")
        writer.writerow(["index", "reading", "expected", "live", "menu first", "rank", "difference",
                         "apple only", "regression", "previous", "candidate", "recovered"])
        for index, ((keys, reading, expected), row) in enumerate(zip(inputs, apple, strict=True), 1):
            updates = trace(engine, keys)
            movement.update(kind for _, kind, *_ in changes(updates))
            shown = updates[-1]
            match = (shown == expected, row[2] == expected)
            summary[{(True, True): "both", (False, True): "Apple only",
                     (True, False): "Slime only", (False, False): "neither"}[match]] += 1
            if match[0]:
                continue
            earlier = trace(previous, keys)[-1] if previous else None
            regression = earlier == expected
            if not (match[1] or regression):
                continue
            result = trace(candidate, keys)[-1] if candidate else None
            recovered = result == expected if candidate else None
            groups[match[1], regression, recovered] += 1
            menu = engine.replay(keys, space_candidates=True)
            rank = menu.index(expected) + 1 if expected in menu else 0
            category = difference(shown, expected)
            breakdown[category, ("absent", "first", "lower")[min(2, rank)]] += 1
            writer.writerow([index, reading, expected, shown, menu[0] if menu else "", rank, category,
                             match[1], regression if previous else None, earlier, result, recovered])
            file.flush()
    print(summary, movement)
    print("Apple only / regression / recovered", groups)
    for category in sorted(breakdown):
        print(*category, breakdown[category])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--output", type=Path, default=OUTPUT / "live-losses.tsv")
    parser.add_argument("--previous", type=Path, help="Older high-accuracy bundle to identify regressions")
    parser.add_argument("--candidate", type=Path, help="New high-accuracy bundle to check recovery")
    args = parser.parse_args()
    reference = json.loads((OUTPUT / "apple-sentences-general.json").read_text())
    analyze(Slime.installed(args.bundle), cases("general"), reference, args.output,
            Slime.installed(args.previous) if args.previous else None,
            Slime.installed(args.candidate) if args.candidate else None)
