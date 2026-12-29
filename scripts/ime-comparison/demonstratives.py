"""Replay determiner + noun boundaries in both kana and romaji.

The grid measures exact suffixes, not sentence accuracy. Some readings
(e.g. どのみち) also have a perfectly good non-nominal interpretation.
"""
import argparse
from pathlib import Path

from compare import Slime
from live import Live
from regression import trace
from sentences import romaji


LEADS = ("", "あと", "まず", "ただ", "では", "つぎに", "それから", "そして")
DETERMINERS = ("この", "その", "あの", "どの")
NOUNS = """
ましん:マシン まいく:マイク まうす:マウス ますく:マスク まーく:マーク
まんしょん:マンション まんが:漫画 まど:窓 みせ:店 みず:水 みち:道 むら:村
ほん:本 はなし:話 しりょう:資料 ふぁいる:ファイル ぱそこん:パソコン
ぷりんたー:プリンター かめら:カメラ もんだい:問題 まっく:マック まくら:枕
まほう:魔法 まわり:周り まつり:祭り ぱん:パン みらい:未来 まんなか:真ん中
まにゅある:マニュアル せってい:設定 どうが:動画 きじ:記事 ぶんしょう:文章
けんきゅう:研究 まてりある:マテリアル
""".split()


def grid(engine):
    hits, menus = set(), set()
    for lead in LEADS:
        for marker in DETERMINERS:
            for pair in NOUNS:
                kana, noun = pair.split(":")
                reading = lead + marker + kana
                for keys in (reading, romaji(reading)):
                    frames = trace(engine, keys)
                    if frames[-1].endswith(marker + noun):
                        hits.add(keys)
                    if engine.replay(keys, candidates=True):
                        menus.add(keys)
    print(len(hits), "/", len(LEADS) * len(DETERMINERS) * len(NOUNS) * 2,
          "exact noun phrases,", len(menus), "menus after complete input")
    return hits, menus


def check_particles(engine):
    total = 0
    for lead in LEADS:
        for marker in DETERMINERS:
            for particle in ("", "で", "の", "は", "を", "が", "に", "も", "から"):
                kana = lead + marker + "ましん" + particle
                keys = [kana, romaji(kana)]
                if not particle:
                    keys.append(romaji(kana)[:-1])  # a single provisional n
                for sequence in keys:
                    frames = trace(engine, sequence)
                    if (not frames[-1].endswith(marker + "マシン" + particle)
                            or any("好ま" in text for text in frames)):
                        raise AssertionError((sequence, frames))
                    total += 1
    print(total, "machine noun boundaries and continuations passed")


def check(engine):
    idle = Live(engine)
    for keys in ("atokonomashin", "atokonomashinn", "あとこのましん"):
        frames = trace(engine, keys)
        if any("好ま" in text for text in frames):
            raise AssertionError((keys, frames))
        for text in (*idle.replay(keys)[:2], engine.replay(keys)[1]):
            if text != "あとこのマシン":
                raise AssertionError((keys, text))
    for reading, expected in [
        ("あとこのま", "あとこのま"),
        ("あとこのまし", "あとこのまし"),
        ("あとこのまま", "あとこのまま"),
        ("あとこのましんでさぎょ", "あとこのマシンでさぎょ"),
        ("あとこのましんでさぎょうする", "あとこのマシンで作業する"),
        ("あとこのましんでかくにんする", "あとこのマシンで確認する"),
        ("あとこのましんのせってい", "あとこのマシンの設定"),
        ("このままがこのましい", "このままが好ましい"),
        ("このましくない", "好ましくない"),
        ("このまない", "好まない"),
        ("このまれる", "好まれる"),
        ("わたしのこのみ", "私の好み"),
        ("このみがある", "好みがある"),
        ("たしかにあのたいおうで", "確かにあの対応で"),
        ("どのみちをとおる", "どの道を通る"),
    ]:
        for keys in (reading, romaji(reading)):
            immediate, settled, _ = idle.replay(keys)
            if immediate != expected or settled != expected:
                raise AssertionError((keys, immediate, settled, expected))
    for reading in ("このまいく", "このまんが", "このましんが", "つぎにこのましん"):
        if menu := engine.replay(romaji(reading), candidates=True):
            raise AssertionError((reading, menu))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--baseline-bundle", type=Path)
    args = parser.parse_args()
    current = Slime.installed(args.bundle)
    check(current)
    check_particles(current)
    hits, menus = grid(current)
    if args.baseline_bundle:
        old_hits, old_menus = grid(Slime.installed(args.baseline_bundle))
        print(len(hits - old_hits), "gained,", len(old_hits - hits), "lost,",
              len(old_menus - menus), "menus removed,", len(menus - old_menus), "added")
        if old_hits - hits or menus - old_menus:
            raise AssertionError((sorted(old_hits - hits), sorted(menus - old_menus)))
