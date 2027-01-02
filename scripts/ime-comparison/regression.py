"""Check short colloquial conversions and compare each marked-text update on macOS."""
import argparse
import csv
from pathlib import Path

from compare import OUTPUT, Slime
from sentences import cases, romaji


def check_phrases(engine):
    count = 0
    for keys in ("monnga", "monga", "もんが"):
        live, space = engine.replay(keys)
        menu = engine.replay(keys, space_candidates=True)
        if live != "もんが" or space != "門が" or "者が" in menu:
            raise AssertionError((keys, live, space, menu))
        count += 1
    phrases = [(head + tail, head + tail)
               for head in ("こんな", "そんな", "どんな", "あんな", "こういう", "そういう", "どういう")
               for tail in ("もん", "もんだ", "もんが", "もんは")]
    phrases += [(s, s) for s in ("そうじゃん", "だよね", "してる", "してたよ", "どうすんの", "こうするの")]
    phrases += [("しつもんが", "質問が"), ("せんもんが", "専門が"), ("もんだいが", "問題が")]
    for reading, expected in phrases:
        live, space = engine.replay(romaji(reading))
        if space != expected or "者が" in live:
            raise AssertionError((reading, live, space, expected))
        count += 1
    print(count, "short conversions passed")


def trace(engine, keys):
    handle = engine.create()
    try:
        engine.read(engine.options(handle, True, True, False, 7))
        updates = []
        for key in keys:
            actions = engine.read(engine.process(handle, 0, ord(key)))
            if any(a["type"] == "commit" for a in actions):
                raise AssertionError(f"Unexpected commit for {keys}")
            updates.append(next(a["text"] for a in actions if a["type"] == "update_preedit"))
        return updates
    finally:
        engine.destroy(handle)


def check_live_context(engine):
    # Check the transient frame as well as the final string. A correct
    # final conversion alone can hide a distracting intermediate rewrite.
    checks = [
        ("kakin", "n", "かきん", "課金"),
        ("kakin", "otennpura", "かきん", "牡蠣の天ぷら"),
        ("ryourin", "i", "料理n", "料理に"),
        ("ryourin", "n", "料理n", "両輪"),
        ("kagawake", "nn", "香川け", "香川県"),
        ("kousate", "nn", "交差て", "交差点"),
        ("subetenotyosakukennhahokkaido", "u",
         "すべての著作権は北海ど", "すべての著作権は北海道"),
        ("nikoraikyoukaimoyaharityuuseika", "ra",
         "ニコライ教会もやはり中世か", "ニコライ教会もやはり中世から"),
    ]
    for prefix, suffix, partial, final in checks:
        values = trace(engine, prefix + suffix)
        observed = values[len(prefix) - 1], values[-1]
        if observed != (partial, final):
            raise AssertionError((prefix, suffix, observed, partial, final))
    endings = [
        ("yaharityuuseikara", "やはり中世から"),
        ("yaharityuuseimade", "やはり中世まで"),
        ("yaharityuuseiyori", "やはり中世より"),
        ("eigyousyokuwotyuushinn", "営業職を中心"),
        ("sonotenndeha,syouziki", "その点では、正直"),
        ("atokonomashinn", "あとこのマシン"),
        ("tennposyozaichinidoraemonn", "店舗所在地にドラえもん"),
    ]
    for keys, expected in endings:
        observed = trace(engine, keys)[-1]
        if observed != expected:
            raise AssertionError((keys, observed, expected))
    print(len(checks) + len(endings), "live context checks passed")


def check_homophones(engine):
    phrases = [
        ("ほかん", "補完"), ("にゅうりょくのほかん", "入力の補完"),
        ("こーどのほかん", "コードの補完"), ("たんごのほかん", "単語の補完"),
        ("へんかんとほかん", "変換と補完"), ("へんかんやほかん", "変換や補完"),
        ("ほかんのせいどをかいぜん", "補完の精度を改善"),
        ("ほかんのきのう", "補完の機能"), ("ほかんのこうほ", "補完の候補"),
        ("ほかんのてきちゅうりつ", "補完の的中率"),
        ("ほかんとにゅうりょくしたい", "補完と入力したい"),
        ("せんけいほかん", "線形補間"), ("ふれーむほかん", "フレーム補間"),
        ("しょるいをほかん", "書類を保管"), ("しりょうのほかん", "資料の保管"),
        ("くるまのほかんばしょ", "車の保管場所"), ("ほかんきかん", "保管期間"),
        ("ほかんこ", "保管庫"), ("ほかんする", "保管する"),
    ]
    for reading, expected in phrases:
        for keys in (reading, romaji(reading)):
            observed = engine.replay(keys)
            if observed != (expected, expected):
                raise AssertionError((keys, expected, observed))
            if "補完" in expected:
                values = trace(engine, keys)
                menu = engine.replay(keys, candidates=True)
                if any("保管" in s or "他ん" in s for s in values + menu):
                    raise AssertionError((keys, values, menu))
    for reading in ("ほかんのこうほ", "ほかんのせいど", "ほかんのきのう"):
        menu = engine.replay(romaji(reading), candidates=True)
        if menu:
            raise AssertionError((reading, menu))
    # In 他の and 他に the provisional n belongs to the next syllable.
    for keys in ("shirasewohokano", "shirasewohokani"):
        values = trace(engine, keys)
        if not values[-1].startswith("知らせを") or "保管" in values[-1] or "補完" in values[-1]:
            raise AssertionError((keys, values))
    print(2 * len(phrases), "contextual homophone conversions passed")


def check_committed_context(engine):
    # The marked range starts after the committed object or particle.
    checks = [
        ("写真を", "noset", "nosetai", "載せたい"),
        ("車に", "noseta", "nosetai", "乗せたい"),
        ("本を", "kait", "kaitai", "買いたい"),
        ("犬を", "kait", "kaitai", "飼いたい"),
        ("コードを", "kakita", "kakitai", "書きたい"),
        ("絵を", "kakita", "kakitai", "描きたい"),
        ("変換の", "seid", "seido", "精度"),
        ("入力の", "hoka", "hokan", "補完"),
    ]
    for left, partial, keys, expected in checks:
        menu = engine.replay(partial, left=left, candidates=True, tab=True)
        observed = engine.replay(keys, left=left)
        if menu[:1] != [expected] or observed != (expected, expected):
            raise AssertionError((left, keys, expected, menu, observed))
    senses = [
        ("", "hanneisuru", "反映する"),
        ("変更を", "hanneisuru", "反映する"),
        ("本番に", "hannei", "反映"),
        ("国の", "hannei", "繁栄"),
        ("経済が", "hanneisuru", "繁栄する"),
        ("平和と", "hannei", "繁栄"),
    ]
    for left, keys, expected in senses:
        actual = engine.replay(keys, left=left)
        if actual != (expected, expected):
            raise AssertionError((left, keys, expected, actual))
    for left, keys, expected in [
        ("", "sashiminomoria", "刺身の盛り合わせ"),
        ("", "yuujinnnosyou", "友人の紹介"),
        ("絵本の", "yomiki", "読み聞かせ"),
    ]:
        menu = engine.replay(keys, left=left, candidates=True, tab=True)
        if menu[:1] != [expected]:
            raise AssertionError((left, keys, expected, menu))
    for keys, expected in [("kigakikanai", "気が利かない"), ("yuuzuugakikanai", "融通が利かない")]:
        frames = trace(engine, keys)
        if frames[-1] != expected or any("期間" in frame for frame in frames):
            raise AssertionError((keys, frames))
    print(len(checks) + len(senses) + 5, "context checks passed")


def check_inflections(engine):
    # Move the commit boundary across を without changing the sentence.
    classes = {
        "く": ("く", "いた", "いて", "いている", "いてください", "かない", "ける", "けない"),
        "る": ("る", "った", "って", "っている", "ってください", "らない", "れる", "れない"),
        "う": ("う", "った", "って", "っている", "ってください", "わない", "える", "えない"),
        "す": ("す", "した", "して", "している", "してください", "さない", "せる", "せない"),
    }
    count = 0
    for noun, verb, word in [
        ("記事", "かく", "書"), ("絵", "かく", "描"), ("ギター", "ひく", "弾"),
        ("辞書", "ひく", "引"), ("話", "きく", "聞"), ("音楽", "きく", "聴"),
        ("靴", "はく", "履"), ("問題", "とく", "解"), ("写真", "とる", "撮"),
        ("メモ", "とる", "取"), ("猫", "かう", "飼"), ("野菜", "かう", "買"),
        ("風邪", "なおす", "治"), ("文章", "なおす", "直"), ("道具", "つかう", "使"),
    ]:
        for ending in classes[verb[-1]]:
            for left, particle in [(noun, "を"), (noun + "を", "")]:
                keys = romaji(particle + verb[:-1] + ending)
                expected = particle + word + ending
                observed = engine.replay(keys, left=left)
                menu = engine.replay(keys, left=left, candidates=True)
                if observed != (expected, expected) or menu:
                    raise AssertionError((left, keys, expected, observed, menu))
                if ending.endswith(("てください", "ている")):
                    prefix = keys[:-3] if ending.endswith("てください") else keys[:-1]
                    menu = engine.replay(prefix, left=left, candidates=True, tab=True)
                    if menu[:1] != [expected]:
                        raise AssertionError((left, prefix, expected, menu))
                count += 1
    print(count, "committed verb inflections passed")


def check_loanwords(engine):
    for left, keys, expected in [
        ("フランスは", "kameru", "カメルーン"),
        ("競争するための", "hyu-mano", "ヒューマノイド"),
    ]:
        menu = engine.replay(keys, left=left, tab=True, candidates=True)
        if menu[:1] != [expected]:
            raise AssertionError((left, keys, menu))
    for start, lead, end, result in [
        ("sonodezain", "その", "wo", "を"),
        ("imadezain", "今", "wo", "を"),
        ("purojekutonodezain", "プロジェクトの", "wo", "を"),
        ("konodezain", "この", "wokyouyuusuru", "を共有する"),
        ("mazudezain", "まず", "wokaku", "を書く"),
        ("atarashiidezain", "新しい", "wotsukuru", "を作る"),
    ]:
        full = start + "dokku" + end
        frames = trace(engine, full)[len(start):len(start) + 5]
        if frames != [lead + "デザイン" + t for t in ("d", "ド", "ドk", "ドッk", "ドック")]:
            raise AssertionError((full, frames))
        target = lead + "デザインドック"
        menu = engine.replay(start + "dokk", tab=True, candidates=True)
        if menu[:1] != [target] or engine.replay(start + "d", candidates=True):
            raise AssertionError((start, menu))
        observed = engine.replay(full)
        if observed != (target + result, target + result):
            raise AssertionError((full, observed))


def check_potential_verbs(engine):
    verbs = [
        ("さわれる", "触れる"), ("たたける", "叩ける"), ("はおれる", "羽織れる"),
        ("めざせる", "目指せる"), ("もぐれる", "潜れる"), ("つのれる", "募れる"),
        ("よみとける", "読み解ける"), ("つかいまわせる", "使い回せる"),
    ]
    for reading, verb in verbs:
        keys = romaji(reading)
        for suffix in ("", "のか", "か", "のですか"):
            full = keys + romaji(suffix)
            expected = verb + suffix
            observed = engine.replay(full)
            menu = engine.replay(full, candidates=True)
            if observed != (expected, expected) or menu:
                raise AssertionError((full, expected, observed, menu))
        for tail in ("no", "nok"):
            menu = engine.replay(keys + tail, tab=True, candidates=True)
            if menu[:1] != [verb + "のか"]:
                raise AssertionError((keys + tail, menu))
    full = "sawarerunokawakaranai"
    for i, update in enumerate(trace(engine, full), start=1):
        if i >= len("sawareru") and not update.startswith("触れる"):
            raise AssertionError((full[:i], update))
        if i >= len("sawarerunoka"):
            menu = engine.replay(full[:i], candidates=True)
            if any(not word.startswith("触れるのか") for word in menu):
                raise AssertionError((full[:i], menu))
    print(len(verbs), "potential verb checks passed")


def check_phonetic_tails(engine):
    # Score the high-accuracy path at each key. Checking Space alone misses
    # a stale katakana prefix, including after an explicit second n.
    checks = [
        ("さらにてっていてきに", "さらに徹底的に", "かいぜん", "改善"),
        ("てっていてきに", "徹底的に", "けんとう", "検討"),
        ("てっていてきに", "徹底的に", "はんだん", "判断"),
        ("ここからさらに", "ここからさらに", "かいぜん", "改善"),
        ("こんごさらに", "今後さらに", "かいぜん", "改善"),
        ("もんだいてんを", "問題点を", "かいぜん", "改善"),
        ("げんじょうを", "現状を", "かいぜん", "改善"),
        ("こんかいの", "今回の", "せいしゃいん", "正社員"),
    ]
    for kana, word in [("しゃしん", "写真"), ("てじゅん", "手順"), ("ていあん", "提案"),
                       ("かいとう", "回答"), ("しょるい", "書類"), ("しんせい", "申請")]:
        checks.append(("あたらしくなった", "新しくなった", kana, word))
    for left, lead, kana, word in checks:
        for keys in (left + kana, romaji(left + kana)):
            values = trace(engine, keys)
            if values[-1] != lead + word:
                raise AssertionError((keys, values[-5:]))
    for keys in ("saranitetteitekinikaizen", "saranitetteitekinikaizenn",
                 "saranitetteitekinikaizennsuru", "saranitetteitekinikaizenshitehoshii"):
        values = trace(engine, keys)
        if any("カイゼ" in s for s in values) or not values[-1].startswith("さらに徹底的に改善"):
            raise AssertionError((keys, values[-12:]))
    controls = [
        ("こだいえじぷとのひじゅつ", "古代エジプトの秘術", ("の日", "ヒジュ")),
        ("たけなかしげみつのこ", "竹中重光の子", ()),
        ("きのつよそうなおんなのこ", "気の強そうな女の子", ()),
        ("このりもこんはこんぱくと", "このリモコンはコンパクト", ("魂魄",)),
        ("しゃかいほしょうせいどのかいぜん", "社会保障制度の改善", ("カイゼ", "精度")),
        ("かいぜる", "カイゼル", ("改善",)),
        ("かいぜりん", "カイゼリン", ("改善",)),
    ]
    for reading, expected, rejected in controls:
        values = trace(engine, romaji(reading))
        if values[-1] != expected or any(word in value for value in values for word in rejected):
            raise AssertionError((reading, values[-12:]))
    print(2 * len(checks) + 4 + len(controls), "phonetic tail checks passed")


def check_live_tail_continuity(engine):
    # A late correction at Space is not enough. Check partial displays as
    # well as the completed word, including the keys after it.
    checks = [
        ("かいぎのあと", "会議の後", ("ノア",)),
        ("まずはしあいのはいりかた", "まずは試合の入り方", ()),
        ("こうぶつはぶたのかくにとみかん", "好物は豚の角煮とみかん", ("トミカん",)),
        ("うでまえはおにいちゃんよりうえ", "腕前はお兄ちゃんより上", ()),
        ("しごとのあと", "仕事の後", ("ノア",)),
        ("しぼうこうにいっぽいっぽ", "志望校に一歩一歩", ("にいっぽい",)),
        ("いっぱい", "いっぱい", ("一派い",)),
        ("じてんしゃでてんとう", "自転車で転倒", ("テント",)),
        ("らんぷがてんとう", "ランプが点灯", ("テント",)),
        ("てんとうではんばい", "店頭で販売", ("テントう",)),
        ("てんとうでこうにゅう", "店頭で購入", ("高にゅう",)),
        ("しょうひんをてんとうに", "商品を店頭に", ("テントう",)),
        ("ゆうしょうこうほのひっとうかく", "優勝候補の筆頭格", ("ヒットう",)),
        ("つぎのがめんにすすむ", "次の画面に進む", ("がめんに",)),
        ("こうほのせいどをあげる", "候補の精度を上げる", ("制度",)),
        ("へんかんこうほのせいど", "変換候補の精度", ("制度",)),
        ("せんきょのせいど", "選挙の制度", ("精度",)),
        ("かれのな", "彼の名", ()),
        ("わたしのて", "私の手", ()),
        ("こんかいのてんと", "今回のテント", ()),
        ("ふゆのにっと", "冬のニット", ()),
    ]
    for reading, expected, rejected in checks:
        for keys in (reading, romaji(reading)):
            values = trace(engine, keys)
            if values[-1] != expected or any(word in value for value in values for word in rejected):
                raise AssertionError((keys, values[-12:]))
    print(2 * len(checks), "live tail continuity checks passed")


def check_word_pairs(engine):
    pairs = [
        ("せいどをあげる", "精度を上げる"), ("せいどをたかめる", "精度を高める"),
        ("せいどがひくい", "精度が低い"), ("せいどがたかい", "精度が高い"),
        ("せいどのこうじょう", "精度の向上"), ("せいどのかいぜん", "精度の改善"),
        ("せいどのかいぜんを", "精度の改善を"), ("せいどをあげるため", "精度を上げるため"),
        ("かんじのよみかたを", "漢字の読み方を"),
        ("せいどのかいせい", "制度の改正"), ("せいどのかいかく", "制度の改革"),
        ("かんじにへんかん", "漢字に変換"), ("かんじへんかん", "漢字変換"),
        ("かんじでにゅうりょく", "漢字で入力"), ("かんじのよみかた", "漢字の読み方"),
        ("かんじのせきにん", "幹事の責任"), ("いいかんじにへんかん", "いい感じに変換"),
        ("こうじょうではたらく", "工場で働く"), ("ひんしつのこうじょう", "品質の向上"),
    ]
    for reading, expected in pairs:
        for keys in (reading, romaji(reading)):
            observed = engine.replay(keys)
            if observed != (expected, expected):
                raise AssertionError((keys, expected, observed))
    for reading in ("せいどのこうじょう", "かんじにへんかん", "こーどのへんかん",
                    "さらにてっていてきにかいぜん"):
        menu = engine.replay(romaji(reading), candidates=True)
        if menu:
            raise AssertionError((reading, menu))
    print(2 * len(pairs), "word pair checks passed")


def check_time_expressions(engine):
    hours = "れい いち に さん よ ご ろく しち はち く じゅう じゅういち じゅうに".split()
    expressions = [
        ("きゅうか", "休暇"), ("きゅうけい", "休憩"), ("きゅうしん", "休診"),
        ("きゅうぎょう", "休業"), ("きゅうかん", "休館"), ("きゅうこう", "休校"),
    ]
    for number, hour in enumerate(hours):
        expressions.extend([(hour + "じ", f"{number}時"), (hour + "じはん", f"{number}時半")])
    count = 0
    for prefix, lead in (("", ""), ("あしたの", "明日の")):
        for period, label in (("ごぜん", "午前"), ("ごご", "午後")):
            for reading, word in expressions:
                keys = romaji(prefix + period + reading)
                expected = lead + label + word
                observed = engine.replay(keys)
                if observed != (expected, expected):
                    raise AssertionError((keys, expected, observed))
                count += 1
    print(count, "time expressions passed")


def check_compound_menus(engine):
    # Accepting a prediction must keep the earlier clause intact. A live
    # homophone by itself is insufficient evidence for rewriting that lead.
    for reading, expected in (
        ("ぐんまけんふじおかししゅっ", "群馬県藤岡市出身"),
        ("ぶるじょあのさいこうのもらるはぷろれた", "ブルジョアの最高のモラルはプロレタリア"),
        ("すらいどぜんめんにぐらふぃ", "スライド全面にグラフィック"),
        ("ようせいしょをていしゅ", "要請書を提出"),
        ("どくじのものが", "独自の物語"),
    ):
        menu = engine.replay(romaji(reading), candidates=True, tab=True)
        if menu[:1] != [expected]:
            raise AssertionError((reading, menu))
    for reading in ("ちばけんしゅっしん", "ただしもーしょんがおおきい", "さいふにやさしい",
                    "いまのにほんのしゃかいにはかるちゃーがまったくない", "れしぴ", "こーど"):
        menu = engine.replay(romaji(reading), candidates=True)
        if menu:
            raise AssertionError((reading, menu))
    print("Compound and completed-phrase menus passed")


def check_completion_boundaries(engine):
    for kana in ("ありえな", "ありえない", "これじゃない", "あしがおもい",
                 "とてもおもい", "ごごきゅうかをしんせい"):
        for keys in (kana, romaji(kana)):
            menu = engine.replay(keys, candidates=True)
            if menu:
                raise AssertionError((keys, menu))
    for prefix, expected in (("ごご", "午後"), ("ごぜん", "午前")):
        for partial in ("きゅ", "きゅう"):
            for keys in (prefix + partial, romaji(prefix + partial)):
                menu = engine.replay(keys, candidates=True, tab=True)
                if menu[:1] != [expected + "休暇"]:
                    raise AssertionError((keys, menu))
        for keys in (prefix + "きゅうか", romaji(prefix + "きゅうか")):
            live, space = engine.replay(keys)
            if (live, space) != (expected + "休暇",) * 2 or engine.replay(keys, candidates=True):
                raise AssertionError((keys, live, space))
    for keys, expected in (("gogoichini", "5512"), ("gogokyuuenn", "559円")):
        if engine.replay(keys)[1] != expected:
            raise AssertionError((keys, expected))
    print("Predicate, time and number completion checks passed")


def compare_updates(previous, current, inputs, report):
    report.parent.mkdir(parents=True, exist_ok=True)
    total = changed = 0
    with report.open("w", encoding="utf-8", newline="") as output:
        writer = csv.writer(output, delimiter="\t")
        writer.writerow(["keys", "position", "previous", "current"])
        for keys, _, _ in inputs:
            old = trace(previous, keys)
            new = trace(current, keys)
            total += len(keys)
            for i, (before, after) in enumerate(zip(old, new, strict=True), start=1):
                if before != after:
                    writer.writerow([keys, i, before, after])
                    changed += 1
    print(len(inputs), "sentences,", total, "keystrokes,", changed, "changed displays")
    if changed:
        raise SystemExit(f"Review marked-text changes in {report}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bundle", type=Path, default=Path.home() / "Library/Input Methods/Slime.app")
    parser.add_argument("--baseline-bundle", type=Path, help="Also compare every keystroke on the general suite")
    parser.add_argument("--report", type=Path, default=OUTPUT / "changed-preedits.tsv")
    args = parser.parse_args()
    current = Slime.installed(args.bundle)
    check_phrases(current)
    check_live_context(current)
    check_homophones(current)
    check_committed_context(current)
    check_inflections(current)
    check_loanwords(current)
    check_potential_verbs(current)
    check_phonetic_tails(current)
    check_live_tail_continuity(current)
    check_word_pairs(current)
    check_completion_boundaries(current)
    check_compound_menus(current)
    check_time_expressions(current)
    if args.baseline_bundle:
        compare_updates(Slime.installed(args.baseline_bundle), current, cases("general"), args.report)


if __name__ == "__main__":
    main()
