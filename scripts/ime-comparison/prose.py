"""Replay local Japanese MDX prose one kana at a time. Never upload the corpus."""
import argparse
import json
from collections import Counter
from pathlib import Path
import re

from compare import Slime
from regression import trace
from transitions import changes

KANA = str.maketrans({i: i - 96 for i in range(ord("ァ"), ord("ヶ") + 1)})
PHRASE = re.compile("[ぁ-んァ-ヶ一-鿿々ー、]+")
SYLLABLES = re.compile("[ぁ-んァ-ヶー、]+")


def fragments(text):
    # Keep Japanese link labels. Do not join across diagrams, code or Latin words.
    text = re.sub(r"(?ms)^export const metadata\s*=\s*\{.*?^\};?", "", text)
    text = re.sub(r"(?ms)^ *(\x60{3,}|~{3,}).*?^ *\1.*?$", "", text)
    text = re.sub(r"!?\[([^\]]*)\]\([^)]+\)", r"\1", text)
    text = re.sub(r"\x60[^\x60\n]*\x60|<[^>]*>|\{[^{}]*\}|https?://\S+", " ", text)
    for line in text.splitlines():
        if line.lstrip().startswith(("import ", "export ", "|", "//")):
            continue
        for part in PHRASE.findall(line.replace("**", "")):
            for span in (part.split("、") if len(part) > 64 else [part]):
                yield span.strip("、")


def corpus(root):
    # Same optional tokenizer and kana field as train_live_ranker.py.
    import fugashi
    tagger = fugashi.Tagger()
    seen = set()
    for path in sorted(root.rglob("*.mdx")):
        for text in fragments(path.read_text(encoding="utf-8")):
            if not 4 <= len(text) <= 64 or text in seen:
                continue
            seen.add(text)
            kana = "".join(token.surface if SYLLABLES.fullmatch(token.surface)
                           else token.feature.kana or "?" for token in tagger(text)).translate(KANA)
            if re.fullmatch("[ぁ-んー、]{4,96}", kana):
                yield [str(path.relative_to(root)), kana, text]


def metrics(steps, expected):
    kinds = Counter(event[1] for event in changes(steps))
    return Counter(cases=1, kana=len(steps), exact=int(steps[-1] == expected),
                   unstable=kinds["reverted"] + kinds["changed_again"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--articles", type=Path)
    parser.add_argument("--previous", type=Path, help="JSONL output of the first run")
    parser.add_argument("--bundle", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    if bool(args.articles) == bool(args.previous) or (args.strict and not args.previous):
        parser.error("provide --articles for extraction or --previous for comparison")
    if args.previous and args.previous.resolve() == args.output.resolve():
        parser.error("use a new output file")
    engine = Slime.installed(args.bundle)
    if args.previous:
        cases = [json.loads(line) for line in args.previous.read_text().splitlines()]
    else:
        cases = list(corpus(args.articles))
    if not cases:
        parser.error("empty corpus")
    files = set()
    total = Counter()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", encoding="utf-8") as output:
        for source, reading, expected, *old in cases:
            steps = trace(engine, reading)
            files.add(source)
            current = metrics(steps, expected)
            total.update(current)
            if old:
                before = metrics(old[0], expected)
                total.update(changed=steps != old[0], gained=current["exact"] > before["exact"],
                             lost=current["exact"] < before["exact"],
                             smoother=current["unstable"] < before["unstable"],
                             worse=current["unstable"] > before["unstable"])
            print(json.dumps([source, reading, expected, steps], ensure_ascii=False), file=output)
    print(len(files), "files", dict(total))
    if args.strict and (total["lost"] or total["worse"]):
        raise SystemExit("lost a final match or added a transient rewrite")


if __name__ == "__main__":
    main()
