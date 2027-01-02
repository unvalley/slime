"""Reproduce the frozen, out-of-tuning general prose and Tab comparison."""
import argparse
import hashlib
import json
from pathlib import Path

from compare import Slime, capture
from completion import cases
from predictions import prompts
from sentences import GSD, natural, romaji, token_reading

# Pin both order and labels. These sets are now evaluation data, not a
# source of additional rules or a fresh holdout for subsequent tuning.
DIGESTS = {
    "sentences": "03c8c398e7065a73eaf82e4cc34dd232493fd6440331ef1f7ce66b8575c78a29",
    "predictions": "23b924f1ace1f96aac31474bf528bf2c73e2dd5d2aed7bee86dd431f17b86eae",
}


def noun_prompts(held):
    groups = {k: cases(k) for k in ("context-validation", "validation", "context-pud", "pud")}
    seen = set(prompts(groups))
    texts = {text for _, _, text in held}
    samples = {}
    for doc in GSD.read_text(encoding="utf-8").split("\n\n"):
        lines = doc.splitlines()
        text = next((line[9:] for line in lines if line.startswith("# text = ")), "")
        if text.removesuffix("。") not in texts:
            continue
        context = lead = ""
        for line in lines:
            if not line or not line[0].isdigit():
                continue
            row = line.split("\t")
            if row[1] == "。":
                continue
            reading = token_reading(row[1], row[-1])
            if row[3] in ("NOUN", "PROPN") and len(reading) >= (5 if context else 6):
                full = context + reading
                keys = romaji(full[:-2])
                if keys not in seen:
                    samples.setdefault(keys, (keys, full, lead + row[1]))
            context += reading
            lead += row[1]
            if len(context) > 16:
                break
    return sorted(samples.values())


def inputs(suite):
    held = natural()[2400:]
    rows = held if suite == "sentences" else noun_prompts(held)
    encoded = json.dumps(rows, ensure_ascii=False).encode()
    if hashlib.sha256(encoded).hexdigest() != DIGESTS[suite]:
        raise ValueError(f"Unexpected {suite} inputs")
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=DIGESTS)
    parser.add_argument("--bundle", required=True, type=Path)
    parser.add_argument("--apple", required=True, type=Path)
    parser.add_argument("--capture-apple", action="store_true")
    args = parser.parse_args()
    rows = inputs(args.suite)
    tab = args.suite == "predictions"
    request = [[key, ""] for key, _, _ in rows]
    if args.capture_apple:
        if args.apple.exists():
            parser.error("Choose a new capture path or reuse the existing capture")
        capture(request, args.apple, predictions=tab)
    apple = json.loads(args.apple.read_text(encoding="utf-8"))
    if [r[:2] for r in apple] != request or any(
        not (3 <= len(r) <= 6 if tab else len(r) == 5) or not r[2] for r in apple
    ):
        raise ValueError("Incomplete or stale Apple capture")
    engine = Slime.installed(args.bundle)
    expected = [word for _, _, word in rows]
    if tab:
        results = [engine.replay(k, candidates=True, tab=True)[:3] for k, _, _ in rows]
        for name, menus in [("Apple", [r[3:] for r in apple]), ("Slime", results)]:
            shown = sum(map(bool, menus))
            first = sum(menu[:1] == [w] for w, menu in zip(expected, menus, strict=True))
            three = sum(w in menu for w, menu in zip(expected, menus, strict=True))
            print(name, len(rows), "shown", shown, "top1", first, "top3", three,
                  "wrong first", shown - first, "precision", first / shown if shown else None)
    else:
        results = [engine.replay(k) for k, _, _ in rows]
        for i, metric in enumerate(("live", "space")):
            a = {j for j, row in enumerate(apple) if row[i + 2] == expected[j]}
            b = {j for j, row in enumerate(results) if row[i] == expected[j]}
            print(metric, len(rows), "Apple", len(a), "Slime", len(b),
                  "Apple only", len(a - b), "Slime only", len(b - a))


if __name__ == "__main__":
    main()
