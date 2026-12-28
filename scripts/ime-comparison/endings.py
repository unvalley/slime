"""Replay grammatical continuations and check kana at intermediate keystrokes.

These are suffix checks, not a measure of whole-sentence accuracy. Keep noun
and verb readings that share prefixes as independent positive controls.
"""
import argparse
from pathlib import Path

from compare import Slime
from live import Live
from regression import trace
from sentences import romaji


NOMINAL = """
いいかんじ ほんとう そう だいじょうぶ げんき ひつよう べんり しんぱい だめ
かのう きれい すてき むり えがお しずか あんしん おすすめ じゆう だいじ
ざんねん あんぜん たいへん かんたん もんだい にんき じゅうぶん たいせつ
まちがい はじめて
""".split()
PLAIN = """
できる わかる いける たべる おもう つかえる おわる やる する ある いる みえる
なる かえる きまる あつまる はじまる かわる うごく できている あそぶ かく
まつ いそぐ いく みる よむ はなす かんがえる きく
いい よい おもしろい かわいい おいしい ひどい うれしい たのしい あつい すごい
すばらしい ほしい つらい むずかしい はやい やすい さむい やさしい ありがたい
たかい できた わかった おわった はじまった いった かった とどいた いえた
たべた きた みた やった くれた みつかった よかった うれしかった きめた はなした
かいた いなかった
""".split()
STEMS = "やり いき きき み たべ し はなし つかい おもい きめ はじめ よみ かえり かき あそび まち しらべ".split()


def cases():
    for heads, tails in [
        (NOMINAL + PLAIN, """
            でしょう でしょうか でしょうね でしょうかね だろうか かしら
            ってこと っていうこと ということ かもしれない かもしれません
        """),
        (NOMINAL, """
            だし だから だからね なんだ なんだけど なんだけどね なんでしょうか
            じゃないでしょうか ではない ではなく でなかった のような のように
            だったはずなのに のはずなのに なのに なので だとおもう だとおもいます
        """),
        (PLAIN, """
            はず はずだ はずなのに はずがない はずなんだけど からこそ
            んだけど んだけどね んでしょうか んでしょうかね んじゃない
            けれども のではないか とおもう とおもいます とはおもう
        """),
        (STEMS, "たいけど たいし たいんだけど たいから たいけれど たいので"),
    ]:
        for head in heads:
            for tail in tails.split():
                yield head, tail


def check(engine):
    # Exact place names are valid until ら disambiguates the question.
    cities = {"そうかし": "草加市", "みたかし": "三鷹市"}
    failures = []
    count = 0
    for head, tail in cases():
        count += 1
        updates = trace(engine, romaji(head + tail))
        # 思う is expected to convert. Check the ambiguous おも before う/い.
        kana = tail.split("おも")[0] + "おも" if "おも" in tail else tail
        for length in range(2, len(kana) + 1):
            prefix = kana[:length]
            if kana[length:].startswith(("ょ", "ゅ", "ゃ")) or prefix.endswith("っ"):
                continue
            shown = updates[len(romaji(head + prefix)) - 1]
            if not shown.endswith(prefix) and shown != cities.get(head + prefix):
                failures.append((head, tail, prefix, shown))
                break
    print(count, "continuations,", len(failures), "broken during input")
    if failures:
        raise AssertionError(failures[:15])


def check_conversions(engine):
    probe = Live(engine)
    for reading, expected in [
        ("いいかんじでしょうか", "いい感じでしょうか"),
        ("たべるはずがない", "食べるはずがない"),
        ("あるはずなのに", "あるはずなのに"),
        ("はなすから", "話すから"),
        ("そうかしら", "そうかしら"),
        ("いのかしら", "井の頭"),
        ("とうきょうではなをかう", "東京で花を買う"),
        ("ここでしょうかいする", "ここで紹介する"),
        ("がっこうですしをたべる", "学校で寿司を食べる"),
        ("おもいだし", "思い出し"),
        ("きおんのていか", "気温の低下"),
    ]:
        keys = romaji(reading)
        live, settled, _ = probe.replay(keys)
        space = engine.replay(keys)[1]
        if (live, settled, space) != (expected,) * 3:
            raise AssertionError((reading, live, settled, space))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    engine = Slime.installed(parser.parse_args().bundle)
    check(engine)
    check_conversions(engine)
