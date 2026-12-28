"""Check that particles extend visible polite endings during continuous input."""
import argparse
from pathlib import Path

from compare import Slime
from live import Live
from regression import trace
from sentences import romaji


COPULA = """
いいかんじ これ どう だいじょうぶ ほんとう そう だめ げんき べんり いい なん
いいてんき ひつよう かのう このまま それでいい おげんき どこ いくら どちら
きょう もうすぐ ほんとうにいい そのとおり なに どんなかんじ さすが ありがたい
いいこと たのしい しつもん どれ いつ しんぱい いま むずかしい わたし だいじ
とてもべんり さむい すてき きれい
""".split()
VERBS = """
なり おもい でき やり あり いき わかり たべ おねがいし かんがえ おせわになり
い き まち いい しますのでおねがいし はじめ のみ はなし かい たすかり み いのり
おわり とどき すすみ はたらき かえり つかい うごき かんじ いそぎ きまり
""".split()
TAILS = """
か かね かねえ かねぇ かね？ かな かしら かも かよ から からね からな からよ
ね ねえ ねぇ よ よね よねえ な なあ けど けどね が がね ので のでね し しね の
のか わ とも ぞ か？ よ。 よね。 かね。 かね、
""".split()


def check(engine):
    failures = []
    total = 0
    for ending, stems in [("です", COPULA), ("ます", VERBS)]:
        for stem in stems:
            keys = romaji(stem + ending)
            for tail in TAILS:
                kana = tail.rstrip("？。、")
                updates = trace(engine, keys + romaji(kana) + tail[len(kana):])
                base = updates[len(keys) - 1]
                total += 1
                if not base.endswith(ending) or updates[-1] != base + tail:
                    failures.append((stem + ending + tail, base, updates[-1]))
    print(total, "particle combinations,", len(failures), "broken endings")
    if failures:
        raise SystemExit(failures[:10])

    probe = Live(engine)
    for keys in ("iikanjidesukane", "iikannjidesukane", "いいかんじですかね"):
        immediate, settled, _ = probe.replay(keys)
        if immediate != "いい感じですかね" or settled != immediate:
            raise AssertionError((keys, immediate, settled))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    check(Slime.installed(parser.parse_args().bundle))
