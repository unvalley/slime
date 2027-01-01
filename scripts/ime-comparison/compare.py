"""Compare an isolated Slime engine with a local Apple Japanese IME capture."""

import argparse
import csv
import ctypes as c
import json
from pathlib import Path
import plistlib
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUTPUT = ROOT / "target/evaluation/ime-comparison"


class Buffer(c.Structure):
    _fields_ = [("data", c.c_void_p), ("length", c.c_size_t), ("capacity", c.c_size_t)]


class Slime:
    @classmethod
    def installed(cls, bundle):
        root = bundle.expanduser().resolve() / "Contents"
        info = plistlib.loads((root / "Info.plist").read_bytes())
        if (info.get("CFBundleIdentifier") != "com.unvalley.inputmethod.Slime" or
                info.get("SlimeNeuralProfile") != "high-accuracy"):
            raise ValueError("Expected a high-accuracy Slime bundle")
        print("Slime", info["CFBundleVersion"], info["SlimeNeuralProfile"], root)
        return cls(root / "Frameworks/libslime_ffi.dylib", root / "Resources/SlimeNeuralModel.gguf")

    def __init__(self, path, model=None):
        self.lib = lib = c.CDLL(str(path.resolve()))

        def bind(name, result, *arguments):
            method = getattr(lib, "slime_" + name)
            method.argtypes = arguments
            method.restype = result
            return method

        p, u, b = c.c_void_p, c.c_uint32, c.c_bool
        self._create = bind("create", p)
        self.destroy = bind("destroy", None, p)
        self.free = bind("buffer_destroy", None, Buffer)
        self.options = bind("set_options_v3", Buffer, p, b, b, b, u)
        self.process = bind("process", Buffer, p, u, u)
        self.set_left = bind("set_external_left_context", u, p, c.c_char_p, c.c_size_t)

        self.model = model
        if model:
            self.enable_model = bind("enable_neural_rescoring_with_profile", u, p, c.c_char_p, c.c_size_t, u)
            self.model_status = bind("neural_rescoring_status", u)

    def read(self, buf):
        try:
            response = json.loads(c.string_at(buf.data, buf.length))
            if response.get("error"):
                raise RuntimeError(response["error"])
            return response["actions"]
        finally:
            self.free(buf)

    def create(self):
        """Initialize the requested profile for every replay, including Delete and key timing."""
        handle = self._create()
        if not handle:
            raise RuntimeError("Could not initialize Slime")
        if not self.model:
            return handle
        try:
            path = str(self.model.resolve()).encode()
            if self.enable_model(handle, path, len(path), 1) != 0:
                raise RuntimeError("High-accuracy model unavailable")
            start = time.monotonic()
            while self.model_status() == 10 and time.monotonic() - start < 180:
                time.sleep(0.05)
            if self.model_status() != 0:
                raise RuntimeError("High-accuracy model failed to load")
            return handle
        except BaseException:
            self.destroy(handle)
            raise

    def replay(self, keys, tab=False, candidates=False, *, space_candidates=False, left=""):
        handle = self.create()
        try:
            self.read(self.options(handle, True, True, False, 7))
            if left:
                data = left.encode()
                if self.set_left(handle, data, len(data)) != 0:
                    raise RuntimeError("Could not set committed context")
            for key in keys:
                actions = self.read(self.process(handle, 0, ord(key)))
            if space_candidates:
                actions = self.read(self.process(handle, 1, 0))
            if candidates or space_candidates:
                menu = next((a["candidates"] for a in actions if a["type"] == "show_candidates"), [])
                if tab and menu:
                    accepted = self.read(self.process(handle, 8, 0))
                    if not any(a["type"] == "commit" and a["text"] == menu[0] for a in accepted):
                        raise RuntimeError(f"Tab did not accept the first candidate for {keys}")
                return menu
            live = next(a["text"] for a in actions if a["type"] == "update_preedit")
            after = self.read(self.process(handle, 8 if tab else 1, 0))
            kind = "commit" if tab else "update_preedit"
            return live, next((a["text"] for a in after if a["type"] == kind), "")
        finally:
            self.destroy(handle)


def add_engine_options(parser, *, baseline=False, required=False):
    source = parser.add_mutually_exclusive_group(required=required)
    if baseline:
        source.add_argument("--baseline-bundle", type=Path)
        source.add_argument("--baseline", type=Path)
    else:
        source.add_argument("--bundle", type=Path)
        source.add_argument("--library", type=Path, default=ROOT / "target/release/libslime_ffi.dylib")


def load_engine(args, *, baseline=False):
    bundle, library = ((args.baseline_bundle, args.baseline) if baseline
                       else (args.bundle, args.library))
    return Slime.installed(bundle) if bundle else Slime(library)


def capture(inputs, dest, *, predictions=False, live_pause=False):
    checkpoint = dest.with_suffix(".partial")
    rows = json.loads(checkpoint.read_text()) if checkpoint.exists() else []
    if [r[:2] for r in rows] != inputs[:len(rows)]:
        raise ValueError(f"Stale checkpoint: {checkpoint}")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        app = folder / "SlimeBench.app"
        binary = app / "Contents/MacOS/SlimeBench"
        binary.parent.mkdir(parents=True)
        (app / "Contents/Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier": "com.unvalley.SlimeComparison",
            "CFBundleExecutable": binary.name, "CFBundlePackageType": "APPL",
        }))
        subprocess.run(["swiftc", HERE / "AppleInput.swift", "-o", binary], check=True)
        register = folder / "register"
        subprocess.run(["cc", "-framework", "Carbon", ROOT / "platforms/macos/RegisterInputSource.c",
                        "-o", register], check=True)

        def current():
            lines = subprocess.check_output([register, "--current"], text=True).splitlines()
            return next(line.split(": ", 1)[1] for line in lines if "source id: " in line)

        raw = folder / "input.json"
        raw.write_text(json.dumps(inputs[len(rows):]))
        output = folder / "apple.json"
        prior = current()
        try:
            subprocess.run(["open", "-n", "-W", "--stderr", folder / "error.log", app,
                            "--args", raw, output, prior, *(["--predictions"] if predictions else []),
                            *(["--live-pause"] if live_pause else [])], check=True)
        finally:
            if current() == "com.apple.inputmethod.Kotoeri.RomajiTyping.Japanese" and current() != prior:
                subprocess.run([register, app, "com.unvalley.SlimeComparison", "--select-id", prior], check=True)
        if not output.exists():
            raise RuntimeError((folder / "error.log").read_text())
        for line in (folder / "error.log").read_text().splitlines():
            if line.startswith("No marked text"):
                print(f"{line} (batch starts after {len(rows)} cases)")
        rows.extend(json.loads(output.read_text()))
        staged = checkpoint.with_suffix(".partial.tmp")
        staged.write_text(json.dumps(rows, ensure_ascii=False))
        staged.replace(checkpoint)
        if [r[:2] for r in rows] != inputs:
            raise RuntimeError(f"Stopped after {len(rows)} rows. " + (folder / "error.log").read_text())
        checkpoint.replace(dest)


def completion_test(engine, path):
    # Reuse the existing dictionary diagnostic, without adding generated
    # contexts. Cache prefixes that are shared by several possible targets.
    import runpy
    inputs = runpy.run_path(str(ROOT / "scripts/evaluate-live-stability.py"))["words"]()
    cache = {}
    rows = []
    for item in inputs:
        reading = item["input"]
        if not item["index"].endswith("-0") or len(reading) < 6:
            continue
        prefix, expected = reading[:-2], item["expected_output"][0]
        if prefix not in cache:
            cache[prefix] = engine.replay(prefix, candidates=True)
        candidates = cache[prefix][:3]
        rows.append([reading, prefix, expected, *candidates])
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", newline="", encoding="utf-8") as output:
        writer = csv.writer(output, delimiter="\t")
        writer.writerow(["reading", "prefix", "expected", "top1", "top2", "top3"])
        writer.writerows(rows)
    print("items", len(rows), "suggested", sum(len(r) > 3 for r in rows),
          "top1", sum(r[2] in r[3:4] for r in rows), "top3", sum(r[2] in r[3:] for r in rows))


def headings_test(engine, path):
    digits = "〇一二三四五六七八九"
    kana = ["", "いち", "に", "さん", "よん", "ご", "ろく", "なな", "はち", "きゅう"]
    counters = ["しょう", "せつ", "じょう", "わ", "かい", "ぶ", "かん", "こう"]
    path.parent.mkdir(parents=True, exist_ok=True)
    live_hits = space_hits = total = 0
    with path.open("w", newline="", encoding="utf-8") as output:
        writer = csv.writer(output, delimiter="\t")
        writer.writerow(["reading", "expected", "Slime LIVE", "Slime Space"])
        for n in range(1, 100):
            tens, units = divmod(n, 10)
            stem = (kana[tens] if tens > 1 else "") + ("じゅう" if tens else "") + kana[units]
            kanji = (digits[tens] if tens > 1 else "") + ("十" if tens else "") + (digits[units] if units else "")
            for suffix, counter in zip(counters, "章節条話回部巻項"):
                contract = (units in (0, 1, 8) and counter in "章節回巻項") or (units == 6 and counter in "回巻項")
                reading = "だい" + (stem[:-1] + "っ" if contract else stem) + suffix
                expected = [f"第{n}{counter}", f"第{kanji}{counter}"]
                live, space = engine.replay(reading)
                writer.writerow([reading, "|".join(expected), live, space])
                live_hits += live in expected
                space_hits += space in expected
                total += 1
    print("items", total, "LIVE", live_hits, "Space", space_hits)
    if live_hits != total or space_hits != total:
        raise SystemExit(f"Unexpected numbered heading. See {path}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    add_engine_options(parser)
    parser.add_argument("--suite", choices=("diagnostic", "daily", "completion", "headings"), default="diagnostic")
    parser.add_argument("--apple", type=Path)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--capture-apple", action="store_true", help="Focus a temporary input client to capture Apple LIVE, Space and Tab")
    args = parser.parse_args()
    args.apple = args.apple or OUTPUT / f"apple-{args.suite}.json"
    args.report = args.report or OUTPUT / f"{args.suite}.tsv"
    if args.suite == "headings":
        return headings_test(load_engine(args), args.report)
    if args.suite == "completion":
        return completion_test(load_engine(args), args.report)
    cases = []
    if args.suite == "daily":
        path = ROOT / "crates/slime-tools/testdata/live_daily_romaji.json"
        cases = [("daily", item["input"], "", "|".join(item["expected_output"]))
                 for item in json.loads(path.read_text())]
    else:
        for line in (HERE / "cases.tsv").read_text().splitlines():
            if line.startswith("#"):
                continue
            group, keys, prefix, expected = line.split("\t")
            prefix = "" if prefix == "-" else prefix
            if not keys.startswith(prefix):
                raise ValueError(keys)
            cases.append((group, keys, prefix, expected))
    inputs = [[k, p] for _, k, p, _ in cases]
    if args.capture_apple:
        args.apple.parent.mkdir(parents=True, exist_ok=True)
        capture(inputs, args.apple.resolve())
    if not args.apple.is_file():
        parser.error("Missing Apple capture. Run on macOS with --capture-apple or supply --apple")
    apple = json.loads(args.apple.read_text())
    if [row[:2] for row in apple] != inputs:
        raise RuntimeError("Apple capture and cases differ. Repeat with --capture-apple")
    engine = load_engine(args)
    rows = []
    for (group, keys, prefix, expected), (_, _, live, space, tab) in zip(cases, apple):
        slime_live, slime_space = engine.replay(keys)
        slime_tab = engine.replay(prefix, tab=True)[1] if prefix else ""
        rows.append([group, keys, prefix, expected, live, space, tab, slime_live, slime_space, slime_tab])
    args.report.parent.mkdir(parents=True, exist_ok=True)
    with args.report.open("w", newline="", encoding="utf-8") as output:
        writer = csv.writer(output, delimiter="\t")
        writer.writerow(["group", "keys", "prefix", "expected", "Apple LIVE", "Apple Space",
                         "Apple Tab", "Slime LIVE", "Slime Space", "Slime Tab"])
        writer.writerows(rows)
    for mode, col in (("LIVE", 4), ("Space", 5), ("Tab", 6)):
        eligible = [r for r in rows if mode != "Tab" or r[2]]
        if not eligible:
            continue
        for name, index in (("Apple", col), ("Slime", col + 3)):
            if mode == "Tab" and name == "Apple" and not any(r[index] for r in eligible):
                print("Apple Tab: no visible change, candidate accuracy unavailable")
                continue
            hits = [r for r in eligible if r[index] in r[3].split("|")]
            saved = sum(len(r[1]) - len(r[2]) - 1 for r in hits) if mode == "Tab" else 0
            print(name, mode, f"{len(hits)}/{len(eligible)}", f"saved keys {saved}" if mode == "Tab" else "")


if __name__ == "__main__":
    main()
