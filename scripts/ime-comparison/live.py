"""Measure the high-accuracy idle path without sending Space or learning text."""
import argparse
import csv
import ctypes as c
import json
from pathlib import Path
import statistics
import time

from compare import Buffer, OUTPUT, Slime, capture
from sentences import cases


class Live:
    def __init__(self, engine):
        self.engine = engine
        lib = engine.lib

        def bind(name, result, *args):
            fn = getattr(lib, "slime_live_" + name)
            fn.argtypes, fn.restype = args, result
            return fn

        self.prepare = bind("prepare", c.c_void_p, c.c_void_p)
        self.run = bind("run", c.c_bool, c.c_void_p)
        self.apply = bind("apply", Buffer, c.c_void_p, c.c_void_p)
        self.destroy = bind("destroy", None, c.c_void_p)

    def replay(self, keys):
        e = self.engine
        handle = e.create()
        try:
            e.read(e.options(handle, True, True, False, 7))
            for key in keys:
                actions = e.read(e.process(handle, 0, ord(key)))
            immediate = next(a["text"] for a in actions if a["type"] == "update_preedit")
            start = time.monotonic()
            job = self.prepare(handle)
            if not job:
                return immediate, immediate, 0
            try:
                if not self.run(job):
                    raise RuntimeError("LIVE worker failed")
                updates = e.read(self.apply(handle, job))
                elapsed = (time.monotonic() - start) * 1000
                if len(updates) > 1 or any(a["type"] != "update_preedit" for a in updates):
                    raise AssertionError(updates)
                final = updates[0]["text"] if updates else immediate
                if e.read(self.apply(handle, job)):
                    raise AssertionError("Duplicate delivery changed the composition")
                return immediate, final, round(elapsed, 2)
            finally:
                self.destroy(job)
        finally:
            e.destroy(handle)


def summarize(path, sample):
    with path.open(encoding="utf-8", newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    times = [float(r["elapsed_ms"]) for r in rows if float(r["elapsed_ms"])]
    if len(times) >= 2:
        p = statistics.quantiles(times, n=100)
        print(len(times), "jobs, p50/p95 ms", round(p[49], 1), round(p[94], 1))

    def report(items, reference):
        scores = [0] * 7
        for r, apple in zip(items, reference, strict=True):
            # Allow 200 ms idle plus at most 800 ms for the worker.
            late = float(r["elapsed_ms"]) > 800
            expected = r["expected"]
            before = r["immediate"] == expected
            final = r["immediate"] if late else r["settled"]
            hit = final == expected
            for i, value in enumerate((apple == expected, before, hit,
                                       hit and not before, before and not hit,
                                       late, final != r["immediate"])):
                scores[i] += value
        print(len(items), "Apple / immediate / 1s / gained / lost / late / changed", *scores)

    print("Apple reference captured immediately")
    report(rows, (r["apple"] for r in rows))
    if sample:
        observed = json.loads(sample.read_text())
        subset = rows[::20]
        if [r[:2] for r in observed] != [[r["keys"], ""] for r in subset]:
            raise ValueError("Mismatched Apple pause sample")
        print("Apple 1s sample, changed", sum(a[2] != a[3] for a in observed))
        report(subset, (r[3] for r in observed))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--output", type=Path, default=OUTPUT / "general-live.tsv")
    parser.add_argument("--apple-sample", type=Path, help="Apple 1s capture of every twentieth case")
    parser.add_argument("--capture-apple-sample", action="store_true")
    parser.add_argument("--summarize", action="store_true", help="read existing TSV only")
    args = parser.parse_args()
    if args.summarize:
        summarize(args.output, args.apple_sample)
        return
    inputs = cases("general")
    apple = json.loads((OUTPUT / "apple-sentences-general.json").read_text())
    if [r[:2] for r in apple] != [[k, ""] for k, _, _ in inputs]:
        raise ValueError("Missing or stale Apple reference")
    if args.capture_apple_sample:
        if not args.apple_sample:
            parser.error("--capture-apple-sample requires --apple-sample")
        capture([[k, ""] for k, _, _ in inputs[::20]], args.apple_sample, live_pause=True)
    probe = Live(Slime.installed(args.bundle))
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, delimiter="\t")
        w.writerow(["keys", "reading", "expected", "apple", "immediate", "settled", "elapsed_ms"])
        for (keys, reading, expected), row in zip(inputs, apple, strict=True):
            w.writerow([keys, reading, expected, row[2], *probe.replay(keys)])
            f.flush()
    summarize(args.output, args.apple_sample)


if __name__ == "__main__":
    main()
