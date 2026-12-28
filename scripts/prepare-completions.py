"""Prepare optional local prediction data. See scripts/ime-comparison/README.md."""
import argparse
import hashlib
import math
from pathlib import Path
import tarfile

import numpy as np
from wordfreq import get_frequency_dict

ROOT = Path(__file__).resolve().parents[1]
CHIVE_SHA = "885c7db3b8cd8ad1311ac32eafc874007f45010791b3c1f1e934a2aa0c7d22b0"


def frequencies(output):
    words = get_frequency_dict("ja", wordlist="large")
    with output.open("w", encoding="utf-8") as out:
        for surface, probability in sorted(words.items()):
            if len(surface) >= 2 and surface.isprintable() and probability >= 1e-8:
                print(surface, round(100 * (9 + math.log10(probability))), sep="\t", file=out)


def vocabulary():
    with (ROOT / "crates/slime-converter/data/mozc-basic.tsv").open(encoding="utf-8") as dictionary:
        for line in dictionary:
            _, word, _, _, cost = line.rstrip().split("\t")
            if 2 <= len(word) <= 8 and int(cost) <= 7900 and any(
                    "一" <= ch <= "龥" or "ァ" <= ch <= "ヺ" for ch in word):
                yield word.encode()


def pack(batch):
    matrix = np.fromstring(b" ".join(row for _, row in batch), dtype=np.float32, sep=" ").reshape(-1, 300)
    matrix /= np.linalg.norm(matrix, axis=1)[:, None] + 1e-7
    quantized = np.clip(np.round(matrix * 40), -7, 7).astype(np.int8) + 8
    packed = quantized[:, ::2] * 16 + quantized[:, 1::2]
    return [(word, vector.tobytes()) for (word, _), vector in zip(batch, packed, strict=True)]


def vectors(stream):
    if next(stream).split() != [b"410533", b"300"]:
        raise ValueError("unexpected chiVe dimensions")
    allowed = set(vocabulary())
    batch, rows = [], []
    for rank, line in enumerate(stream, start=1):
        if rank > 180_000:
            break
        word, _, vector = line.partition(b" ")
        if word in allowed:
            batch.append((word, vector))
            if len(batch) == 1024:
                rows.extend(pack(batch))
                batch.clear()
    if batch:
        rows.extend(pack(batch))
    for word, vector in sorted(rows):
        yield bytes([len(word)]) + word + vector


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    folder = args.directory
    source = folder / "chive.tar.gz"
    with source.open("rb") as archive:
        if hashlib.file_digest(archive, "sha256").hexdigest() != CHIVE_SHA:
            raise ValueError("Expected chiVe 1.3 mc90")
    frequencies(folder / "ja.tsv")
    with tarfile.open(source, "r|gz") as archive:
        for entry in archive:
            if not entry.isfile():
                continue
            if entry.name == "chive-1.3-mc90/chive-1.3-mc90.txt":
                with (folder / "vectors.bin").open("wb") as out:
                    out.writelines(vectors(archive.extractfile(entry)))
            if entry.name == "chive-1.3-mc90/LICENSE":
                (folder / "chiVe-LICENSE.txt").write_bytes(archive.extractfile(entry).read())


if __name__ == "__main__":
    main()
