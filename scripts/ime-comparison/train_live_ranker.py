"""Append a compact pairwise spelling ranker to an existing SLIMEL01 model."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
from tempfile import TemporaryDirectory

from build_live_model import check
from sentences import ROOT, cases

PARQUET = "train-00002-of-00028-be9a4350d2457930.parquet"
KANA = str.maketrans({i: i - 96 for i in range(ord("ァ"), ord("ヶ") + 1)})
TREES = 150
DEPTH = 6


def prepare(pairs, parquet):
    import duckdb
    import fugashi

    train = ROOT / "target/evaluation/jwtd/2.0/jwtd_v2.0/train.jsonl"
    check(train, "f13d8b317e2456408f0522e9f0115050941a403afca2b06751d5868c203abdc1")
    check(parquet, "c4b4102da34afc1463380f511f6984021e7e0a40346b1ee6c19139553a42f9ca")
    tagger = fugashi.Tagger()
    reserved = {v for name in ("general", "dev", "validation")
                for _, r, w in cases(name) for v in (r, w)}
    banned = {v[i:i+12] for v in reserved for i in range(len(v) - 11)}

    def add(text, seen, stream):
        if (not re.fullmatch("[ぁ-んァ-ヶ一-龥、々ー]{6,46}", text) or text in seen
                or any(text[i:i+12] in banned for i in range(len(text) - 11))):
            return False
        reading = "".join(t.surface if re.fullmatch("[ぁ-んァ-ヶー、]+", t.surface)
                          else (t.feature.kana or "?") for t in tagger(text)).translate(KANA)
        if reading in seen or reading == text or not re.fullmatch("[ぁ-んー、]{9,70}", reading):
            return False
        seen.update((text, reading))
        print(reading, text, sep="\t", file=stream)
        return True

    with pairs.open("w") as stream:
        # The frequency table deliberately excludes every tenth JWTD row.
        seen = reserved.copy()
        with train.open() as source:
            for i, line in enumerate(source):
                if i % 10 == 0:
                    add(json.loads(line)["post_text"].rstrip("。"), seen, stream)
        seen = reserved.copy()
        with duckdb.connect(config={"threads": "2", "memory_limit": "400MB"}) as db:
            db.execute("select text from read_parquet(?)", [str(parquet)])
            n = 0
            while rows := db.fetchmany(256):
                for (line,) in rows:
                    for text in re.split("[。！？!\n]", line):
                        n += add(text.strip(), seen, stream)
                        if n >= 60_000:
                            return
            raise ValueError("Missing web training pairs")


def export(model):
    if model["scale_and_bias"] != [1, [0]] or len(model["oblivious_trees"]) != TREES:
        raise ValueError("Unexpected model scale or tree count")
    data = bytearray()
    for tree in model["oblivious_trees"]:
        if len(tree["splits"]) != DEPTH:
            raise ValueError("Unexpected tree depth")
        for split in tree["splits"]:
            if split["split_type"] != "FloatFeature" or not 0 <= split["float_feature_index"] < 64:
                raise ValueError("Unexpected split")
            data.extend(struct.pack("<Bf", split["float_feature_index"], split["border"]))
        data.extend(struct.pack("<64f", *tree["leaf_values"]))
    return data


def train_model(work, base, parquet, output):
    from catboost import CatBoostClassifier
    import numpy as np

    if not all(os.environ.get("SLIME_COMPLETION_" + name) for name in ("FREQUENCIES", "VECTORS")):
        raise ValueError("Set both completion frequencies and vectors")
    with base.open("rb") as stream:
        if stream.read(8) != b"SLIMEL01" or base.stat().st_size != 134217736:
            raise ValueError("Expected SLIMEL01 frequency model")
    pairs = work / "pairs"
    prepare(pairs, parquet)
    features = work / "features"
    with pairs.open("rb") as src, features.open("wb") as out:
        subprocess.run(["cargo", "run", "--release", "-p", "slime-core", "--features",
                        "ranker-training", "--example", "sentence_pairs", "--", base.resolve()],
                       cwd=ROOT, stdin=src, stdout=out, check=True)
    rows = np.fromfile(features, dtype="<f4").reshape(-1, 65)
    model = CatBoostClassifier(depth=DEPTH, iterations=TREES, learning_rate=.1, thread_count=4,
                               verbose=False, allow_writing_files=False)
    model.fit(rows[:, 1:], rows[:, 0].astype("i"))
    model.save_model(str(work / "model.json"), format="json")
    trees = export(json.loads((work / "model.json").read_text()))
    with (work / "ranked").open("wb") as dst, base.open("rb") as src:
        dst.write(b"SLIMEL02")
        src.seek(8)
        shutil.copyfileobj(src, dst)
        dst.write(trees)
    (work / "ranked").replace(output)
    print(len(rows), "comparisons,", len(trees), "bytes in ranker")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("downloads", type=Path)
    parser.add_argument("base", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.resolve() == args.base.resolve():
        parser.error("Use a separate output file")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=args.output.parent) as directory:
        train_model(Path(directory), args.base, args.downloads / PARQUET, args.output)
