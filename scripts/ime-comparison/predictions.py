"""Compare the first Tab and first three suggestions for identical romaji prefixes."""
import argparse
import hashlib
import json
from pathlib import Path

from compare import OUTPUT, Slime, capture
from completion import cases, romaji


def prompts(groups):
    keys = {romaji(reading[:-2]) for pairs in groups.values() for reading, _ in pairs}
    # Keep corpora interleaved even when a capture is interrupted.
    return sorted(keys, key=lambda k: hashlib.sha256(k.encode()).digest())


def evaluate(groups, outputs):
    regressions = False
    for name, pairs in [*groups.items(), ("total", sum(groups.values(), []))]:
        print(name, len(pairs))
        print("nonempty", {label: sum(bool(results[romaji(r[:-2])]) for r, _ in pairs)
                           for label, results in outputs.items()})
        for rank in (1, 3):
            hits = {}
            for label, results in outputs.items():
                hits[label] = {i for i, (r, w) in enumerate(pairs)
                               if w in results[romaji(r[:-2])][:rank]}
            print(f"top{rank}", {label: len(v) for label, v in hits.items()})
            if "previous" in hits:
                regressions |= bool(hits["previous"] - hits["Slime"])
                print("gained", len(hits["Slime"] - hits["previous"]),
                      "lost", len(hits["previous"] - hits["Slime"]))
    if regressions:
        raise SystemExit("Previously correct completions were lost. Review the paired outputs.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--capture-apple", action="store_true")
    parser.add_argument("--apple", type=Path, default=OUTPUT / "apple-predictions.json")
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--output", type=Path, default=OUTPUT / "slime-predictions.jsonl")
    args = parser.parse_args()
    if args.previous and args.previous.resolve() == args.output.resolve():
        parser.error("Save new predictions separately from --previous")
    groups = {name: cases(name) for name in ("context-validation", "validation", "context-pud", "pud")}
    keys = prompts(groups)
    request = [[k, ""] for k in keys]
    if args.capture_apple:
        args.apple.parent.mkdir(parents=True, exist_ok=True)
        capture(request, args.apple, predictions=True)
    rows = json.loads(args.apple.read_text())
    if [row[:2] for row in rows] != request or any(not 3 <= len(row) <= 6 for row in rows):
        raise ValueError("Incomplete or stale Apple capture")
    outputs = {"Apple": {k: options for k, _, _, *options in rows}}
    if args.previous:
        previous = [json.loads(line) for line in args.previous.read_text().splitlines()]
        if [row[0] for row in previous] != keys:
            raise ValueError("Incomplete or stale baseline")
        outputs["previous"] = {k: options for k, *options in previous}
    engine = Slime.installed(args.bundle)
    results = {k: engine.replay(k, candidates=True, tab=True)[:3] for k in keys}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w") as output:
        for k, options in results.items():
            print(json.dumps([k, *options], ensure_ascii=False), file=output)
    outputs["Slime"] = results
    evaluate(groups, outputs)


if __name__ == "__main__":
    main()
