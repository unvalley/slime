"""Build the optional local character model from pinned public Japanese corpora."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory

from sentences import ROOT, cases

SOURCE = Path(__file__).parent / "live-model"


def check(path, expected):
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != expected:
            raise ValueError(f"Unexpected input: {path}")


def prepare(work, downloads):
    import duckdb

    blocked = {w for name in ("general", "dev", "validation") for _, _, w in cases(name)}
    (work / "exclude").write_text("\n".join(sorted(blocked)) + "\n")
    train = ROOT / "target/evaluation/jwtd/2.0/jwtd_v2.0/train.jsonl"
    check(train, "f13d8b317e2456408f0522e9f0115050941a403afca2b06751d5868c203abdc1")
    with train.open() as rows, (work / "train").open("w") as out:
        for index, line in enumerate(rows):
            if index % 10 == 0:
                continue
            text = json.loads(line)["post_text"].rstrip("。")
            if text and text not in blocked:
                blocked.add(text)
                print(text, file=out)
    with duckdb.connect(config={"threads": "2", "memory_limit": "400MB"}) as db:
        for index, line in enumerate((SOURCE / "sources.txt").read_text().splitlines()):
            digest, url = line.split()
            path = downloads / Path(url).name
            check(path, digest)
            db.read_parquet(str(path)).project(
                "replace(replace(replace(text,chr(10),'。'),chr(13),'。'),chr(9),'。') AS text"
            ).write_csv(str(work / str(index)), header=False, sep="\t", quotechar="")


def build(work, output):
    for tool in ("count", "pack"):
        subprocess.run(["rustc", "--edition", "2024", "-O", SOURCE / f"{tool}.rs",
                        "-o", work / tool], check=True)
    parts = []

    def count(*inputs, skip=0):
        path = work / f"part-{len(parts)}"
        subprocess.run([work / "count", work / "exclude", path, str(skip), *inputs],
                       cwd=work, check=True)
        parts.append(path)

    count("40000000:train", "350000000:0")
    for group in ((1, 2), (3, 4), (5, 6, 7)):
        count(*(f"300000000:{i}" for i in group))
    for index in (8, 9):
        count(f"365000000:{index}")
        count(f"1000000000:{index}", skip=365000000)
    subprocess.run([work / "pack", output, *parts], check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("downloads", type=Path, help="Parquet files listed in live-model/sources.txt")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=args.output.parent) as folder:
        directory = Path(folder).resolve()
        prepare(directory, args.downloads)
        build(directory, args.output)
