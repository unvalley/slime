"""Compare the first Tab and first three suggestions for identical romaji prefixes."""
from collections import Counter
import argparse
import csv
import hashlib
import json
from pathlib import Path

from compare import OUTPUT, Slime, capture
from completion import cases, romaji


def prompts(groups):
    keys = {romaji(reading[:-2]) for pairs in groups.values() for reading, _ in pairs}
    # Keep corpora interleaved even when a capture is interrupted.
    return sorted(keys, key=lambda k: hashlib.sha256(k.encode()).digest())


def rank_of(menu, word):
    return menu.index(word) + 1 if word in menu else 0


def miss_reason(menu, expected, lead):
    if not menu:
        return "no-menu"
    if expected == menu[0]:
        return "hit"
    if expected in menu:
        return "lower-rank"
    if lead and not any(item.startswith(lead) for item in menu):
        return "different-lead"
    return "missing-word"


def loss_report(groups, outputs, leads, path):
    """Keep the union of Apple-only hits before and after, at either cutoff."""
    path.parent.mkdir(parents=True, exist_ok=True)
    counts = Counter()
    with path.open("w", newline="", encoding="utf-8") as f:
        writer = csv.writer(f, delimiter="\t")
        writer.writerow(["group", "keys", "reading", "expected", "lead", "apple_rank",
                         "engine", "rank", "lost_top1", "lost_top3", "reason", "menu"])
        for group, pairs in groups.items():
            for reading, word in pairs:
                keys = romaji(reading[:-2])
                apple = rank_of(outputs["Apple"][keys], word)
                if not apple:
                    continue
                lead = leads.get((reading, word), "") if group.startswith("context") else ""
                rows = []
                for label, results in outputs.items():
                    if label == "Apple":
                        continue
                    menu = results[keys]
                    rank = rank_of(menu, word)
                    reason = miss_reason(menu, word, lead)
                    lost_first, lost_three = apple == 1 and rank != 1, not rank
                    if lost_first or lost_three:
                        counts[label, reason] += 1
                    rows.append([group, keys, reading, word, lead, apple, label, rank,
                                 lost_first, lost_three, reason, "|".join(menu)])
                if any(row[8] or row[9] for row in rows):
                    writer.writerows(rows)
    print("Apple-only cases", dict(counts))


def evaluate(groups, outputs):
    regressions = False
    more_errors = False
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
            if rank == 1:
                wrong = {}
                for label, values in outputs.items():
                    shown = sum(bool(values[romaji(r[:-2])]) for r, _ in pairs)
                    wrong[label] = shown - len(hits[label])
                    print(label, "first when shown", f"{len(hits[label])}/{shown}",
                          "wrong first", wrong[label])
                if name == "total" and "previous" in wrong:
                    more_errors = wrong["Slime"] > wrong["previous"]
            for label in hits.keys() - {"Apple"}:
                print(label, "only", len(hits[label] - hits["Apple"]),
                      "Apple only", len(hits["Apple"] - hits[label]))
            if "previous" in hits:
                regressions |= bool(hits["previous"] - hits["Slime"])
                print("gained", len(hits["Slime"] - hits["previous"]),
                      "lost", len(hits["previous"] - hits["Slime"]))
    if more_errors:
        raise SystemExit("More incorrect first suggestions were shown.")
    if regressions:
        raise SystemExit("Previously correct completions were lost. Review the paired outputs.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--capture-apple", action="store_true")
    parser.add_argument("--apple", type=Path, default=OUTPUT / "apple-predictions.json")
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--output", type=Path, default=OUTPUT / "slime-predictions.jsonl")
    parser.add_argument("--loss-report", type=Path, help="Local TSV of Apple-only hits and outcomes")
    args = parser.parse_args()
    paths = [p.resolve() for p in (args.apple, args.output, args.previous, args.loss_report) if p]
    if len(set(paths)) != len(paths):
        parser.error("Use distinct files for captures, results and reports")
    leads = {} if args.loss_report else None
    groups = {name: cases(name, leads=leads) for name in ("context-validation", "validation", "context-pud", "pud")}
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
    if args.loss_report:
        loss_report(groups, outputs, leads, args.loss_report)
    evaluate(groups, outputs)


if __name__ == "__main__":
    main()
