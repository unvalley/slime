"""Paired completion scores for nouns and naturally occurring phrase prefixes."""
import argparse
import csv
import hashlib
from pathlib import Path
import re

from compare import OUTPUT, ROOT, add_engine_options, load_engine
from sentences import GSD, GSD_SHA, VALIDATION, romaji, token_reading


PUD = ROOT / "target/evaluation/ud-japanese-pud/r2.18/ja_pud-ud-test.conllu"
PUD_SHA = "7ac51383189bdf5513102f9f8ac7ee1b967d5449f8c2dc1a9108fa21a8f1a688"


def corpus(source, checksum, context=False, *, finished=False, all_scripts=False, leads=None, committed=False):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != checksum:
        raise ValueError("Unexpected UD release")
    pairs = set()
    preceding = []
    for line in data.decode().splitlines():
        if not line or line.startswith("#"):
            preceding.clear()
            continue
        token = line.split("\t")
        surface, pos = token[1], token[3]
        if not re.fullmatch("[ぁ-んァ-ヶ一-龥々ー]+", surface):
            preceding.clear()
            continue
        reading = token_reading(surface, token[-1])
        if not re.fullmatch("[ぁ-んー]+", reading):
            preceding.clear()
            continue
        if finished:
            if not all_scripts:
                if pos == "NOUN" and re.fullmatch("[ァ-ヶー]{3,}", surface):
                    pairs.add((reading, surface))
            elif len(reading) >= 2 and (
                pos in {"NOUN", "PROPN", "ADV"}
                or (pos in {"VERB", "ADJ"} and surface == token[2])
            ):
                # Inflected word stems can still need an ending.
                pairs.add((reading, surface))
            continue
        if pos in {"NOUN", "PROPN"}:
            if not context and len(reading) >= 6:
                pairs.add((reading, surface))
            elif context and len(reading) >= 5 and preceding and preceding[-1][2] == "ADP":
                # Replay the whole bunsetsu unless the test explicitly
                # places the caret after an already committed lead.
                lead = "".join(t[0] for t in preceding)
                expected = "".join(t[1] for t in preceding)
                if len(preceding) >= 2 and len(lead) <= 16:
                    pair = ((expected, reading, surface) if committed
                            else (lead + reading, expected + surface))
                    pairs.add(pair)
                    if leads is not None:
                        leads[pair] = expected
        if "BunsetuBILabel=B" in token[-1]:
            preceding.clear()
        preceding.append((reading, surface, pos))
    return pairs


def nouns():
    return sorted(corpus(GSD, GSD_SHA))


def cases(suite, *, leads=None):
    if suite == "finished-context":
        return [pair for name in ("context", "context-validation", "context-pud")
                for pair in cases(name)]
    if suite in ("finished", "finished-all"):
        return sorted(corpus(GSD, GSD_SHA, finished=True, all_scripts=suite == "finished-all"))
    context = suite.startswith("context")
    train = corpus(GSD, GSD_SHA, context)
    if suite in ("nouns", "context"):
        return sorted(train)
    held = set()
    for split, checksum in VALIDATION:
        held.update(corpus(GSD.with_name(f"ja_gsd-ud-{split}.conllu"), checksum, context, leads=leads))
    if suite.endswith("pud"):
        return sorted(corpus(PUD, PUD_SHA, context, leads=leads) - train - held)
    return sorted(held - train)


def script(word):
    for name, pattern in (("katakana", "[ァ-ヶー]+"), ("hiragana", "[ぁ-んー]+"),
                          ("kanji", "[一-龥々]+")):
        if re.fullmatch(pattern, word):
            return name
    return "mixed"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_engine_options(parser)
    add_engine_options(parser, baseline=True, required=True)
    parser.add_argument("--output", type=Path, default=OUTPUT / "gsd-completion.tsv")
    parser.add_argument("--suite", default="nouns", choices=(
        "nouns", "validation", "context", "context-validation", "pud", "context-pud",
        "finished", "finished-all", "finished-context",
    ))
    parser.add_argument("--omit", type=int, default=2, choices=range(1, 6))
    parser.add_argument("--romaji", action="store_true")
    args = parser.parse_args()
    pairs = cases(args.suite)

    finished = args.suite.startswith("finished")

    def prompt(reading):
        return reading if finished else reading[:-args.omit]

    prefixes = sorted({prompt(reading) for reading, _ in pairs})
    if not pairs:
        raise ValueError("No completion test cases")
    results = {}
    for name in ("baseline", "current"):
        engine = load_engine(args, baseline=name == "baseline")
        results[name] = {p: engine.replay(romaji(p) if args.romaji else p, candidates=True)[:3]
                         for p in prefixes}
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["reading", "expected", "baseline", "current"])
        for reading, expected in pairs:
            prefix = prompt(reading)
            writer.writerow([reading, expected, *("|".join(r[prefix]) for r in results.values())])
    print(args.suite, len(pairs), "distinct prefixes", len(prefixes))
    if finished:
        # A new popup and a removed popup on different words do not cancel.
        previous, current = ({r for r in prefixes if output[r]} for output in results.values())
        print("menus after full words", len(previous), len(current),
              "removed", len(previous - current), "added", len(current - previous))
        if args.suite == "finished-all":
            groups = {}
            for reading, word in pairs:
                groups.setdefault(script(word), set()).add(reading)
            for name, readings in sorted(groups.items()):
                print(name, len(readings), "readings, menus",
                      len(previous & readings), len(current & readings))
        if current - previous:
            raise SystemExit(f"New menus after complete words. See {args.output}")
        return
    for name, output in results.items():
        offered = [w == options[0] for r, w in pairs if (options := output[prompt(r)])]
        precision = f"{sum(offered) / len(offered):.2%}" if offered else "n/a"
        print(name, "shown", len(offered), "top1 when shown", precision)
    lost = set()
    for k in (1, 3):
        previous, current = ({(r, w) for r, w in pairs if w in output[prompt(r)][:k]}
                             for output in results.values())
        lost.update(previous - current)
        print(f"top{k}", len(previous), len(current), "gains", len(current - previous),
              "losses", len(previous - current))
    if lost:
        raise SystemExit(f"{len(lost)} previously correct words lost at least one cutoff. See {args.output}")


if __name__ == "__main__":
    main()
