"""Replay short nasal inputs and compare warm key processing times on macOS."""
import argparse
import csv
import json
from pathlib import Path
import re
import statistics
import time

from compare import HERE, OUTPUT, ROOT, Slime

CONTEXTS = ("", "kyouno", "watashiha", "ashitano", "honnwo", "karega", "sorede", "koreha", "tesuto,")


def nasal_inputs():
    source = (ROOT / "crates/slime-romaji/src/lib.rs").read_text()
    table = source.split("const ROMAJI_TABLE:")[1].split("];")[0]
    pairs = re.findall(r'\("([a-z]+)", "([ぁ-ゖ]+)"\)', table)
    spellings = sorted({keys for keys, kana in pairs if kana != "ん"})
    if not spellings:
        raise ValueError("No romaji entries found")
    return [lead + keys + "n" for lead in CONTEXTS for keys in spellings]


def replay(engine, cases, path):
    # Reuse one handle to cover a real sequence of transient commits.
    handle = engine.create()
    if not handle:
        raise RuntimeError("Could not create engine")
    converted = 0
    try:
        engine.read(engine.options(handle, True, True, False, 7))
        with path.open("w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t")
            writer.writerow(["keys", "before", "after", "ends_in_kanji"])
            for keys in cases:
                shown = ""
                for key in keys:
                    previous = shown
                    actions = engine.read(engine.process(handle, 0, ord(key)))
                    shown = next(a["text"] for a in actions if a["type"] == "update_preedit")
                flagged = bool(re.search("[一-龥]$", shown))
                writer.writerow([keys, previous, shown, int(flagged)])
                converted += flagged
                engine.read(engine.process(handle, 2, 0))
    finally:
        engine.destroy(handle)
    return converted


def benchmark(engines, path):
    daily = ROOT / "crates/slime-tools/testdata/live_daily_romaji.json"
    cases = [line.split("\t")[1] for line in (HERE / "cases.tsv").read_text().splitlines()
             if line and not line.startswith("#")]
    cases.extend(item["input"] for item in json.loads(daily.read_text()))
    samples = {name: [] for name in engines}
    with path.open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t")
        writer.writerow(["engine", "trial", "case", "offset", "microseconds"])
        # Warm up both libraries and alternate their order for every pass.
        for trial in range(5):
            for index, keys in enumerate(cases):
                for name in list(engines)[::(-1) ** trial]:
                    engine = engines[name]
                    handle = engine.create()
                    if not handle:
                        raise RuntimeError("Could not create engine")
                    try:
                        engine.read(engine.options(handle, True, True, False, 7))
                        for offset, key in enumerate(keys):
                            code = ord(key)
                            start = time.perf_counter_ns()
                            engine.read(engine.process(handle, 0, code))
                            elapsed = (time.perf_counter_ns() - start) / 1000
                            if trial:
                                samples[name].append(elapsed)
                                writer.writerow([name, trial, index, offset, elapsed])
                    finally:
                        engine.destroy(handle)
    for name, values in samples.items():
        percentiles = statistics.quantiles(values, n=100)
        print(name, len(values), "keys, p50/p95/p99 (μs)", *(round(percentiles[i], 1) for i in (49, 94, 98)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=ROOT / "target/release/libslime_ffi.dylib")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--output", type=Path, default=OUTPUT)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    engines = {"baseline": Slime(args.baseline)} if args.baseline else {}
    engines["current"] = Slime(args.library)
    cases = nasal_inputs()
    for name, engine in engines.items():
        hits = replay(engine, cases, args.output / f"nasal-{name}.tsv")
        print(name, hits, "of", len(cases), "end in kanji", flush=True)
    benchmark(engines, args.output / "keystrokes.tsv")
    if hits:
        raise SystemExit("Unexpected kanji for a short nasal input")


if __name__ == "__main__":
    main()
