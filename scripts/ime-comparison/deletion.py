"""Replay Delete through Slime's public event API on thousands of compositions."""
import argparse
from pathlib import Path
import runpy

from compare import ROOT, add_engine_options, load_engine


def marked(actions):
    for action in actions:
        if action["type"] == "update_preedit":
            return action["text"]
        if action["type"] == "clear":
            return ""
    raise AssertionError(f"Missing marked-text mutation {actions}")


def exercise(engine, keys):
    handle = engine.create()
    try:
        engine.read(engine.options(handle, True, True, False, 7))
        for key in keys:
            actions = engine.read(engine.process(handle, 0, ord(key)))
        before = marked(actions)
        if not before:
            raise AssertionError(f"No composition for {keys}")
        # Generated targets are precomposed Japanese and ASCII. Combined
        # emoji and decomposed dakuten are covered by Rust grapheme tests.
        for _ in range(len(before)):
            actions = engine.read(engine.process(handle, 4, 0))
            after = marked(actions)
            if after != before[:-1] or any(a["type"] == "commit" for a in actions):
                raise AssertionError(f"{keys}: Delete {before!r} -> {actions!r}")
            before = after
    finally:
        engine.destroy(handle)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_engine_options(parser)
    args = parser.parse_args()
    engine = load_engine(args)
    corpus = runpy.run_path(str(ROOT / "scripts/evaluate-live-stability.py"))
    keys = ["seidonokoujou", "koujou", "tatoebakoujou", "tashikameruhitsuyou",
            "kan", "kann", "hennkann", "tashikan", "nihongony", "koujouk"]
    # A finished word does not exercise pending consonants, doubled
    # consonants, or particles inside unfinished compounds.
    probes = keys + [
        "kaiginomaenitan", "shiboukouniippoippo", "tsuginogamennnisusumu",
        "kouhonoseidowoageru", "rannpugatenntou", "yuusyoukouhonohittoukaku",
        "tashikameruhitsuyougaaru", "pasokonnnosettei", "sakkinaiteita",
        "zettai", "kyoujuuni", "gakkou", "nyuuryokuchuu", "hora,hokannnoseido",
    ]
    sentences = [r["input"] for r in corpus["sentences"]() if r["index"].startswith("romaji-")]
    keys.extend(r["input"] for r in corpus["words"]() if r["index"].endswith("-0"))
    keys.extend(sentences)
    probes.extend(sentences[::80])
    prefixes = {seq[:i] for seq in probes for i in range(1, len(seq))}
    for seq in keys:
        exercise(engine, seq)
    for prefix in sorted(prefixes):
        exercise(engine, prefix)
    print("All Delete transitions preserved the visible prefix in", len(keys),
          "cases and", len(prefixes), "intermediate inputs")


if __name__ == "__main__":
    main()
