#!/usr/bin/env python3
"""Replay complete sentences and word prefixes with the production LIVE evaluator."""

import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
import csv
import itertools
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
DATA = ROOT / "crates/slime-converter/data"
SOURCES = ("mozc-basic.tsv", "slime-compounds.tsv")
CONTEXTS = (("", ""), ("その", "その"), ("しらべる", "調べる"), ("きょうの", "今日の"))

# Explicit key sequences exercise pending consonants, n/ny and gemination.
STARTS = """
今日中に きょうじゅうに kyoujuuni
明日までに あしたまでに ashitamadeni
もう一度 もういちど mouichido
先に さきに sakini
念のため ねんのため nennnotame
今から いまから imakara
会議の前に かいぎのまえに kaiginomaeni
時間があるときに じかんがあるときに jikanngaarutokini
まずは まずは mazuha
あとで あとで atode
""".splitlines()[1:]
OBJECTS = """
購入履歴 こうにゅうりれき kounyuurireki
標準価格 ひょうじゅんかかく hyoujunnkakaku
商品の特徴 しょうひんのとくちょう shouhinnnotokuchou
代表者の名前 だいひょうしゃのなまえ daihyoushanonamae
入金状況 にゅうきんじょうきょう nyuukinnjoukyou
必要な書類 ひつようなしょるい hitsuyounashorui
検索結果 けんさくけっか kennsakukekka
連絡先 れんらくさき rennrakusaki
購入方法 こうにゅうほうほう kounyuuhouhou
交通費 こうつうひ koutsuuhi
利用条件 りようじょうけん riyoujoukenn
予約内容 よやくないよう yoyakunaiyou
会議の資料 かいぎのしりょう kaiginoshiryou
設定の変更 せっていのへんこう setteinohennkou
契約内容 けいやくないよう keiyakunaiyou
勤務時間 きんむじかん kinnmujikann
配送先 はいそうさき haisousaki
振込先 ふりこみさき furikomisaki
担当者の予定 たんとうしゃのよてい tanntoushanoyotei
今後の方針 こんごのほうしん konngonohoushinn
作業の進捗 さぎょうのしんちょく sagyounoshinnchoku
今月の売上 こんげつのうりあげ konngetsunouriage
申請方法 しんせいほうほう shinnseihouhou
新しい機能 あたらしいきのう atarashiikinou
参加人数 さんかにんずう sannkaninnzuu
先週の記録 せんしゅうのきろく sennshuunokiroku
日本語の入力方法 にほんごのにゅうりょくほうほう nihonngononyuuryokuhouhou
プロジェクトの目標 ぷろじぇくとのもくひょう purojekutonomokuhyou
パソコンの設定 ぱそこんのせってい pasokonnnosettei
ファイルの保存先 ふぁいるのほぞんさき fairunohozonnsaki
アプリの使い方 あぷりのつかいかた apurinotsukaikata
ログイン履歴 ろぐいんりれき roguinnrireki
""".splitlines()[1:]
ENDS = """
を確認します をかくにんします wokakuninnshimasu
を調べてください をしらべてください woshirabetekudasai
を教えてください をおしえてください wooshietekudasai
を共有したい をきょうゆうしたい wokyouyuushitai
を確認しておきます をかくにんしておきます wokakuninnshiteokimasu
を確かめる必要がある をたしかめるひつようがある wotashikameruhitsuyougaaru
をまとめておきます をまとめておきます womatometeokimasu
について相談したい についてそうだんしたい nitsuitesoudannshitai
""".splitlines()[1:]


def sentences():
    for index, parts in enumerate(itertools.product(STARTS, OBJECTS, ENDS)):
        expected, kana, keys = ("".join(p) for p in zip(*(p.split() for p in parts)))
        for mode, reading in (("kana", kana), ("romaji", keys)):
            yield dict(index=f"{mode}-{index}", input=reading, expected_output=[expected])


def entries():
    for name in SOURCES:
        with (DATA / name).open(encoding="utf-8") as source:
            for line in source:
                row = line.rstrip().split("\t")
                if len(row) == 5:
                    yield row


def words():
    preferred = {}
    for kana, word, pos, _, cost in entries():
        if pos not in {"1841", "1851", "1931", "1920", "1922", "1924"}:
            continue
        if not re.fullmatch("[ぁ-ゖー]{3,8}", kana) or "ひつよう" in kana:
            continue
        if not re.fullmatch("[一-龥々]{2,5}|[ァ-ヺー]{3,8}", word) or int(cost) > 8500:
            continue
        candidate = (int(cost), word, pos)
        if kana not in preferred or candidate < preferred[kana]:
            preferred[kana] = candidate
    groups = defaultdict(list)
    for kana, (cost, word, pos) in preferred.items():
        if pos.startswith("192"):
            group = "name"
        elif word[0] < "一":
            group = "katakana"
        else:
            group = "compound" if len(word) >= 3 else "pair"
        groups[group].append((cost, kana, word))
    for group, count in (("pair", 2500), ("compound", 1200), ("katakana", 800), ("name", 500)):
        for i, (_, kana, word) in enumerate(sorted(groups[group])[:count]):
            for j, (lead, context) in enumerate(CONTEXTS):
                yield dict(index=f"{group}-{i}-{j}", input=lead + kana, expected_output=[context + word])


def suspicious_words(items, failures):
    # Single dictionary alternatives are legitimate until another key arrives.
    prefixes = set()
    for item in items:
        lead, _ = CONTEXTS[int(item["index"][-1])]
        word = item["input"][len(lead):]
        prefixes.update(word[:i] for i in range(1, len(word)))
    known = {(k, w) for k, w, *_ in entries() if k in prefixes}
    for case in failures:
        lead, context = CONTEXTS[int(case["index"][-1])]
        expected = case["expected_output"][0][len(context):]
        for step in case["transitions"]:
            kana = step["input_prefix"][len(lead):-1]
            old = step["previous_preedit"]
            if not kana or not old.startswith(context) or step["preedit"].startswith(old):
                continue
            word = old[len(context):]
            if expected.startswith(word) or (kana, word) in known:
                continue
            if re.fullmatch("[一-龥々]+", word):
                kind = "kanji"
            elif re.search("[ァ-ヺ]", word) and re.search("[一-龥ぁ-ゖ]", word) and not re.search("[0-9]", word):
                kind = "mixed"
            else:
                continue
            yield kind, case["index"], kana, word, expected


def replay(evaluator, directory, shard, items):
    path = directory / f"input-{shard}.json"
    path.write_text(json.dumps(items, ensure_ascii=False), encoding="utf-8")
    output = subprocess.check_output([
        evaluator, "--input", path, "--failures", str(len(items)), "--json",
    ])
    report = json.loads(output)
    if report["items"] != len(items):
        raise RuntimeError("Evaluator did not replay the complete shard")
    (directory / f"results-{shard}.json").write_bytes(output)
    return report


# These are assertions for the generated sentences only, never conversion
# rules. A transient converted string is either rewritten (the evaluator
# records the previous surface) or persists through the final surface.
FORBIDDEN = re.compile(
    "確かめる日|日強|票樹|入気|高ニュ|トク著|大ヒョ|代表シャン|担当シャン|一度ニュ"
)


def sentence_violations(failures):
    for case in failures:
        seen = set()
        for step in case["transitions"]:
            surface = step["previous_preedit"]
            for match in FORBIDDEN.findall(surface):
                if match not in seen:
                    seen.add(match)
                    yield case["index"], match, step["input_prefix"][:-1], surface
        for match in set(FORBIDDEN.findall(case["final_preedit"])) - seen:
            yield case["index"], match, case["input"], case["final_preedit"]


def incorrect(failures):
    return {case["index"]: case["final_preedit"] for case in failures
            if case["final_preedit"] not in case["expected_output"]}


def compare_baseline(directory, items, misses, metrics):
    """Gains on other inputs must never cancel out a lost correct answer."""
    expected = {item["index"]: item for item in items}
    before = {}
    count = 0
    for path in directory.glob("input-*.json"):
        shard = json.loads(path.read_bytes())
        result = json.loads(path.with_name(path.name.replace("input-", "results-")).read_bytes())
        if result["items"] != len(shard):
            raise ValueError(f"Incomplete baseline shard: {path}")
        for item in shard:
            if expected.pop(item["index"], None) != item:
                raise ValueError(f"Different or duplicate baseline input: {item['index']}")
        before.update(incorrect(result["failures"]))
        count += len(shard)
    old = json.loads((directory / "metrics.json").read_bytes())
    if expected or count != old["items"] or count - len(before) != old["matched"]:
        raise ValueError(f"Baseline is incomplete or has a different corpus: {directory}")
    lost = sorted(misses.keys() - before.keys())
    metrics["gains"] = len(before.keys() - misses.keys())
    metrics["losses"] = len(lost)
    metrics["stability_regressions"] = [
        key for key in ("rewritten_kanji_katakana", "kana_reversion_events",
                        "sealable_rewrite_events", "numeric_injection_steps")
        if metrics[key] > old[key]
    ]
    return lost


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--evaluator", type=Path, default=ROOT / "target/release/slime-live-transition-evaluate")
    parser.add_argument("--output", type=Path, default=ROOT / "target/evaluation/live-stability")
    parser.add_argument("--suite", choices=("words", "sentences"), default="sentences")
    parser.add_argument("--baseline", type=Path, help="Earlier output directory for the same corpus")
    parser.add_argument("--jobs", type=int, choices=range(1, 17), default=4)
    args = parser.parse_args()
    directory = args.output / args.suite
    if args.baseline and (args.baseline / args.suite).resolve() == directory.resolve():
        parser.error("Use separate output and baseline directories")
    directory.mkdir(parents=True, exist_ok=True)
    items = list(words() if args.suite == "words" else sentences())
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        futures = [
            pool.submit(replay, args.evaluator, directory, i, items[i::args.jobs])
            for i in range(args.jobs)
        ]
        reports = [f.result() for f in futures]
    failures = [case for report in reports for case in report["failures"]]
    metrics = {key: sum(r[key] for r in reports) for key in (
        "items", "steps", "rewritten_kanji_katakana", "kana_reversion_events",
        "sealable_rewrite_events", "numeric_injection_steps",
    )}
    misses = incorrect(failures)
    metrics["matched"] = len(items) - len(misses)
    if args.baseline:
        lost = compare_baseline(args.baseline / args.suite, items, misses, metrics)
        (directory / "losses.json").write_text(
            json.dumps({index: misses[index] for index in lost}, ensure_ascii=False, indent=2) + "\n",
            encoding="utf-8",
        )
    if args.suite == "words":
        rows = sorted(suspicious_words(items, failures))
        with (directory / "review.tsv").open("w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t")
            writer.writerow(["kind", "index", "reading", "preview", "target"])
            writer.writerows(rows)
        metrics.update(Counter(row[0] for row in rows))
    else:
        violations = sorted(sentence_violations(failures))
        metrics["forbidden_previews"] = len(violations)
        with (directory / "violations.tsv").open("w", encoding="utf-8", newline="") as output:
            writer = csv.writer(output, delimiter="\t")
            writer.writerow(["index", "fragment", "input", "preview"])
            writer.writerows(violations)
    print(json.dumps(metrics, ensure_ascii=False, indent=2))
    (directory / "metrics.json").write_text(json.dumps(metrics, indent=2) + "\n", encoding="utf-8")

    if args.baseline and (metrics["losses"] or metrics["stability_regressions"]):
        raise SystemExit(f"Paired regression found. See {directory}")

    # Keep coverage and stability floors even without a local baseline.
    if args.suite == "sentences":
        if metrics["forbidden_previews"]:
            raise SystemExit(f"Transient misconversion found. See {directory / 'violations.tsv'}")
        if metrics["items"] != 5120 or metrics["matched"] < 3888 or metrics["rewritten_kanji_katakana"] >= 21543:
            raise SystemExit("Sentence coverage, final matches or display stability regressed")
    elif metrics["items"] != 20000 or metrics["matched"] < 18421 or metrics.get("kanji", 0) >= 648:
        raise SystemExit("Word coverage, final matches or compound stability regressed")


if __name__ == "__main__":
    main()
