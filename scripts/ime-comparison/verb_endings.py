"""Replay every key of questions and connectives following common dictionary verbs."""
import argparse
import csv
from pathlib import Path
import re

from compare import ROOT, Slime
from sentences import romaji


def verbs():
    # Independent verb, dictionary form. Preserve all plausible spellings
    # for one reading instead of assuming the cheapest one is the only one.
    rows = {}
    source = ROOT / "crates/slime-converter/data/mozc-basic.tsv"
    with source.open(encoding="utf-8") as f:
        for row in f:
            kana, word, left, right, cost = row.rstrip().split("\t")
            if (left == right and left in {"680", "723", "731", "813", "837"}
                    and int(cost) <= 4500 and re.fullmatch("[ぁ-んー]{3,10}", kana)
                    and kana.endswith(("る", "う", "つ", "す", "ぶ", "く", "ぐ", "む", "ぬ"))):
                rows.setdefault(kana, set()).add(word)
    return rows


def replay(engine, keys, tail):
    handle = engine.create()
    try:
        engine.read(engine.options(handle, True, True, False, 7))
        events = []
        for i, c in enumerate(keys + tail, 1):
            steps = engine.read(engine.process(handle, 0, ord(c)))
            if i < len(keys):
                continue
            live = next(a["text"] for a in steps if a["type"] == "update_preedit")
            menu = next((a["candidates"] for a in steps if a["type"] == "show_candidates"), [])
            events.append((tail[:i - len(keys)], live, menu))
        return events
    finally:
        engine.destroy(handle)


def evaluate(engine, path):
    rows = verbs()
    path.parent.mkdir(parents=True, exist_ok=True)
    shown = changed = finished = hits = total = broken = 0
    with path.open("w", encoding="utf-8", newline="") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["reading", "suffix", "verb", "shown", "candidates", "conflict", "hit"])
        for i, (reading, words) in enumerate(sorted(rows.items())):
            keys = romaji(reading)
            for tail in ("nokawakaranai", "noga", "node", "noni"):
                events = replay(engine, keys, tail)
                verb = events[0][1]
                total += 1
                for part, live, menu in events:
                    if tail != "nokawakaranai" and len(part) < 3:
                        continue
                    if not menu:
                        continue
                    conflict = verb in words and any(not w.startswith(verb) for w in menu)
                    if part.startswith("noka") and any("のか" not in w for w in menu):
                        broken += 1
                    hit = part == "nok" and menu[0] in {w + "のか" for w in words}
                    finished += part in {"", "noka", "noga", "node", "noni", "nokawakaranai"}
                    hits += hit
                    changed += conflict
                    shown += 1
                    writer.writerow([reading, part, verb, live, "|".join(menu), int(conflict), int(hit)])
            if i % 100 == 0:
                out.flush()
                print(i, len(rows), flush=True)
    print(f"verbs={len(rows)} cases={total} menus={shown} conflicts={changed} "
          f"finished={finished} hits={hits} broken_questions={broken}")
    if broken:
        raise SystemExit(f"{broken} automatic menus lost the question particle in {path}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    evaluate(Slime.installed(args.bundle), args.output)
