"""Compare the first Space menu for short readings, including all homophones."""
import argparse
import csv
import hashlib
from pathlib import Path
import re

from compare import OUTPUT, ROOT, Slime
from sentences import GSD, GSD_SHA, VALIDATION, token_reading


def words(source, checksum):
    data = source.read_bytes()
    if hashlib.sha256(data).hexdigest() != checksum:
        raise ValueError("Unexpected GSD release")
    for line in data.decode().splitlines():
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        if not re.fullmatch("[ぁ-んァ-ヶ一-龥々ー]+", fields[1]):
            continue
        reading = token_reading(fields[1], fields[-1])
        if re.fullmatch("[ぁ-んー]{2,5}", reading):
            yield reading, fields[1]


def cases(validation):
    train = set(words(GSD, GSD_SHA))
    if not validation:
        return train
    other = set()
    for split, checksum in VALIDATION:
        other.update(words(GSD.with_name(f"ja_gsd-ud-{split}.conllu"), checksum))
    return other - train


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--library", type=Path, default=ROOT / "target/release/libslime_ffi.dylib")
    parser.add_argument("--baseline", type=Path, required=True)
    parser.add_argument("--output", type=Path, default=OUTPUT / "gsd-menu.tsv")
    parser.add_argument("--validation", action="store_true")
    args = parser.parse_args()
    pairs = cases(args.validation)
    keys = sorted({k for k, _ in pairs})
    if not keys:
        raise ValueError("Empty Space evaluation")
    engines = [Slime(lib) for lib in (args.baseline, args.library)]
    menus = [{k: e.replay(k, space_candidates=True) for k in keys} for e in engines]
    if any(not menu for output in menus for menu in output.values()):
        raise ValueError("A reading did not produce a candidate menu")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out, delimiter="\t")
        writer.writerow(["reading", "expected", "baseline", "current"])
        for k, w in sorted(pairs):
            writer.writerow([k, w, *("|".join(o[k]) for o in menus)])
    print("pairs", len(pairs), "menus", len(keys))
    print("total entries", *(sum(map(len, o.values())) for o in menus))
    old, new = menus
    print("shorter", sum(len(new[k]) < len(old[k]) for k in keys),
          "longer", sum(len(new[k]) > len(old[k]) for k in keys))
    # Shape only. This includes correct forms like お茶 and is not a quality gate.
    print("hiragana before kanji in first nine", *(
        sum(bool(re.match(r"^[ぁ-ん]+[一-龥]", word))
            for menu in output.values() for word in menu[:9])
        for output in menus
    ))
    lost = set()
    for n in (1, 3, 9, None):
        previous, current = ({(k, w) for k, w in pairs if w in o[k][:n]} for o in menus)
        print(n or "all", len(previous), len(current), "gains", len(current - previous),
              "losses", len(previous - current))
        lost.update(previous - current)
    if lost:
        raise SystemExit(f"{len(lost)} previously correct pairs lost a cutoff. See {args.output}")


if __name__ == "__main__":
    main()
