# macOSでの変換・補完の比較

プロジェクトのルートから実行する。Apple 日本語入力のローマ字入力を有効にして、編集中の文字を確定してから採取する。採取中は一時的なテスト用アプリが最前面になり、入力ソースを切り替える。テストのキーはそのアプリの入力コンテキストにだけ渡す。フォーカスが外れたら採取を中断する。

```sh
cargo build --release -p slime-ffi
python3 scripts/ime-comparison/compare.py --suite daily --capture-apple
python3 scripts/ime-comparison/compare.py --suite diagnostic --capture-apple
```

以降は変更ごとに次のコマンドで同じAppleの実測値と照合できる。入力列が変わると再採取が必要になる。OSや入力設定を変えた場合も再採取する。採取データと結果のTSVは `target/evaluation/ime-comparison/` に保存する。`--library` で比較するSlimeのdylibを指定できる。

```sh
cargo build --release -p slime-ffi
for suite in daily diagnostic completion headings; do
  python3 scripts/ime-comparison/compare.py --suite "$suite" || exit 1
done
```

- `daily` は既存の `live_daily_romaji.json` の59件を使う。許容表記は既存の正解リストに従う。「朝イチ」と「朝一」のような表記差も結果に影響する。
- `diagnostic` は章番号、同音語、日常語などの開発用40件を使う。Tab欄は指定した途中入力から1回のTabで得た文字列。Apple側は150ミリ秒待ってからTabを押し、本文に変化がなければ空欄にする。候補ウィンドウの中身は観測できない。Tabで本文が変わらない場合、Appleの補完正解率は算出できない。
- `completion` はSlimeの辞書から作った既存の単語テストで、文脈なし、読みが6文字以上のものを使う。末尾2文字を省き、補完候補の1位と上位3件に正解があるかを調べる。候補なしも分母に含める。辞書内の語を対象とした診断なので未知語への精度は測れない。
- `headings` は1〜99の章・節・条・話・回・部・巻・項をかな入力で再生する。「第1章」「第一章」の両方を許容し、入力直後またはSpace後に誤りがあれば失敗する。

LIVEは最後のキーの直後、Spaceはそこから1回Spaceを押した直後の表示を比較する。Slimeは毎回新しいエンジンでライブ変換、履歴補完、辞書パックを有効にし、学習と遅延再評価を使わない。Apple側はこのMacでの設定と学習状態が反映される。両者の候補順位全体や待機後の精度を比較する試験ではない。開発用の診断とは別に `scripts/evaluate-dev.sh` と報告用の `scripts/evaluate-ajimee.sh` で一般文の精度も確認する。

## 入力途中の「ん」とキー処理時間

```sh
cargo build --release -p slime-ffi
python3 scripts/ime-comparison/keystrokes.py --baseline /path/to/previous/libslime_ffi.dylib
```

`--baseline` を省くと現行版だけを測る。ローマ字表で1音を入力する綴りに `n` を加え、文頭と8種類の文脈で再生する。末尾が漢字になったケースは失敗とし、前後の表示をTSVに記録する。長い語と明示的なSpace変換は別のテストで確認する。

処理時間は `daily` と `diagnostic` の合計99文を1回ウォームアップしたあと、既定で4周測る。新旧の実行順は周ごとに入れ替える。`--passes 40` で各版64,880打鍵を測れる。周回数には正の偶数を指定する。

1打鍵ごとにFFI呼び出しから応答のJSON読み取りとバッファ解放までを計り、マイクロ秒単位で平均・中央値・95・99パーセンタイルと全サンプルを出力する。既定の `--clock wall` は経過時間を測る。`--clock thread` は呼び出し元のスレッドが使ったCPU時間を測り、待ち時間や別スレッドの処理を含まない。両方を測るときは `--output` で別々の保存先を指定する。どちらもアプリ側の描画と遅延再評価は含まない。

## 一般文の比較

`scripts/build-balanced-devset.sh` が取得する UD Japanese GSD r2.18 の train を使う。原文と語の連結が一致し、読みが取得できる5〜50文字の日本語文を対象に、末尾の句点を除いてローマ字に変換する。数字や英字を含む文は対象外。読みは表記と UniDic の発音から復元するため、異読や長音の誤りが残る。正解は原文との完全一致で、表記の好みも点数に影響する。

入力キーの重複を除いてハッシュ順に固定し、最初の400文を開発用の `dev`、続く2,000文を評価用の `general` にする。評価用はこの比較での調整から切り離す。既存の辞書やモデルの学習データとの重複は未検証。既存のテンプレート2,560文を使う `stress` は別に集計する。GSD のデータと Apple の出力は評価用キャッシュだけに置く。

```sh
bash scripts/build-balanced-devset.sh
cargo build --release -p slime-ffi
python3 scripts/ime-comparison/sentences.py general --capture-apple
```

Apple の採取中は一時アプリが前面に出てキーボードの入力先になる。長時間かかるため、Macを操作しない時間に実施する。別のアプリへ切り替えると中断し、完了済みの10文単位で次回の採取を再開する。設定やOSを変更したら前の `.partial` を退避し、改めて全件採取する。Apple側の学習状態と設定はそのまま使う。未確定文字が取得できない場合はその文を一度だけ再入力する。再試行後も確定済みの文字だけが返った場合は警告を出し、実際に表示された文字列を採点する。空欄なら中断する。

同じ入力列で保存済みの Apple 実測と再比較できる。各方式で旧版だけが正解した例があれば、件数を出した後で失敗する。

```sh
python3 scripts/ime-comparison/sentences.py general --baseline /path/to/previous/libslime_ffi.dylib
```

高精度版は `--model` と、対応するニューラル機能付きライブラリを指定する。1文ずつ新しいエンジンで処理し、モデルの準備が完了してから測る。測定はこのMac内で完結する。入力直後のLIVEとSpaceでの再評価は別々に報告する。測定と集計を分離する場合は両版に同じ設定を使う。

```sh
python3 scripts/ime-comparison/sentences.py general --measure-only --output target/before --library "$BEFORE" --model "$MODEL"
python3 scripts/ime-comparison/sentences.py general --measure-only --output target/after --library "$AFTER" --model "$MODEL"
python3 scripts/ime-comparison/sentences.py general --baseline-measurements target/before/general-slime.tsv --measurements target/after/general-slime.tsv
```

## 短い読みのSpace候補

```sh
python3 scripts/ime-comparison/menu.py --baseline /path/to/previous/libslime_ffi.dylib
python3 scripts/ime-comparison/menu.py --baseline /path/to/previous/libslime_ffi.dylib \
  --validation --output target/evaluation/ime-comparison/gsd-menu-validation.tsv
```

GSD train の日本語の語から、取得した読みが2〜5文字のものを抽出する。1つの読みにつき1回、新しいエンジンでかなを入力し、Spaceを押した直後の候補列を取得する。同音異義語を取りこぼさないよう、読みと表記の組ごとに第1候補、上位3件、上位9件、候補全体の正解を比較する。候補全体には、候補を一巡したときの追加検索は含めない。旧版で正解した組をいずれかの順位で落としたら失敗する。候補総数の減少だけでは品質改善と判定できない。`--validation` では dev と test のうち、train にない組を調べる。

## 補完と削除

```sh
python3 scripts/ime-comparison/completion.py --baseline /path/to/previous/libslime_ffi.dylib
python3 scripts/ime-comparison/deletion.py
```

`completion.py` は GSD train の名詞・固有名詞から、読みが6文字以上ある語を抽出し、同じ読みと表記の組を一度ずつ評価する。末尾2文字を省き、辞書外の単語や候補なしも分母に含める。元の辞書内テストとは別に、上位1件・3件の改善と悪化をそれぞれ数える。どちらかで旧版の正解を落としたら失敗する。候補が出た件数と、そのうち第1候補が正解した割合も表示する。候補を広げて的中率が下がっていないかを確認する。

単語を打ち終えた時の候補表示は `finished` で測る。GSD train の普通名詞からカタカナと長音符で書かれた3文字以上の語を取り出し、読みを最後まで入力する。最終キーで候補が出た読みを数え、旧版で出なかった読みで新たに表示されたら失敗する。表示の要否は文脈でも変わるため、結果のTSVと途中入力の的中率を併せて確認する。

```sh
python3 scripts/ime-comparison/completion.py --suite finished --romaji \
  --baseline-bundle "$PREVIOUS_APP" --bundle target/macos/Slime.app \
  --output target/finished.tsv
```

同じコマンドの `--suite` を `finished-all` に変えると、読みが2文字以上の普通名詞・固有名詞・副詞と、表記が辞書形に一致する動詞・形容詞を検証する。集計は読みごとに1件。漢字・ひらがな・カタカナ・混じり書きの内訳は同じ読みが複数の区分に入る場合がある。従来の `finished` は比較のため、カタカナ普通名詞だけを引き続き同じ条件で評価する。

例えば「スキャン」は単独の語でもあり「スキャンダル」の入力途中でもある。候補表示が減っても、正解が消えたら検出できるよう、`nouns` と `context` の `--romaji`、および `predictions.py` の1位・上位3件を変更前と比較する。各スイートのTSVは別名で保存する。

文中の補完では、直前の文節が助詞で終わる場合に、その文節（読み16文字以内）と続く名詞・固有名詞（読み5文字以上）を一緒に入力する。前半の変換も含めて完全一致で採点する。同じ入力に複数の正解がある場合も、読みと表記の組ごとに1件と数える。エンジンには入力したキーだけを渡し、正解の文節境界も表記も渡さない。

```sh
for suite in nouns context validation context-validation; do
  python3 scripts/ime-comparison/completion.py --baseline /path/to/previous/libslime_ffi.dylib \
    --suite "$suite" --romaji --output "target/evaluation/ime-comparison/$suite-romaji.tsv" || exit 1
done
```

`--romaji` で一般文と同じローマ字表を使う。省略するとかな入力になる。`--omit` は省く末尾の読みを1〜5文字で指定する。入力が短く候補が出ない場合も採点する。`validation` と `context-validation` は公式 dev と test から同じ条件で抽出し、それぞれ train と同じ読み・表記の組を除く。単語自体や入力途中の読みは重なる場合がある。Apple の Tab 候補順位は取得できないため、この試験は Slime の新旧比較に限る。

別コーパスでも確認する場合は [UD Japanese PUD r2.18](https://github.com/UniversalDependencies/UD_Japanese-PUD/tree/r2.18) を使う。`pud` は単語、`context-pud` は文中の補完を評価する。いずれも GSD の train、dev、test と同じ読み・表記の組を除く。

```sh
pud=target/evaluation/ud-japanese-pud/r2.18
mkdir -p "$pud"
curl -fsSL https://raw.githubusercontent.com/UniversalDependencies/UD_Japanese-PUD/r2.18/ja_pud-ud-test.conllu -o "$pud/ja_pud-ud-test.conllu"
for suite in pud context-pud; do
  python3 scripts/ime-comparison/completion.py --baseline /path/to/previous/libslime_ffi.dylib \
    --suite "$suite" --romaji --output "target/evaluation/ime-comparison/$suite-romaji.tsv" || exit 1
done
```

### 確定後の補完

`committed.py` は GSD の dev・test と PUD の test を使う。直前の文節を確定済みの文字列として渡し、次の名詞だけを末尾2文字の手前まで入力する。第1候補をTabで確定できること、候補を表示した割合、そのうち第1候補が正解した割合、全件での上位3件の正解数を確認する。単語を最後まで入力した時点での候補表示も別に数える。前回のTSVを渡すと、第1候補または上位3件の正解が消えた場合や入力完了時の候補表示が新たに発生した場合に失敗する。

```sh
python3 scripts/ime-comparison/committed.py --bundle "$PREVIOUS_APP" --output target/before.tsv
python3 scripts/ime-comparison/committed.py --bundle target/macos/Slime.app \
  --baseline-tsv target/before.tsv --output target/after.tsv
```

`deletion.py` は入力途中と入力後の表示から空になるまで Delete を繰り返し、毎回末尾の1文字だけが消え、意図しない確定がないことを確認する。結合文字の境界、削除後の追加入力、変換し直した結果の確定はRustテストで検証する。

### 目的語を確定した後の活用

`regression.py` は「記事を｜かく」「記事｜をかく」のように、助詞の前後で確定位置を変えて検査する。目的語と動詞の組み合わせ15通り、活用形8通り、確定位置2通りの計240件で、ライブ変換とSpaceの表記、入力完了時の候補表示を確認する。このうち「てください」「ている」を含む60件では、語尾の入力途中に出た第1候補をTabで確定する。これは特定の誤変換を再発させないためのテストで、一般文の正解率は別に測る。

## 動詞に続く疑問文と接続表現

`verb_endings.py` は同梱辞書から読みが3〜10文字でコストが4,500以下の動詞終止形を抽出する。同じ読みをまとめ、各動詞に「のかわからない」「のが」「ので」「のに」を続けて入力する。活用形の修正に使った58語とは別のテストで、自然文における出現頻度は反映しない。

```sh
python3 scripts/ime-comparison/verb_endings.py --bundle target/macos/Slime.app --output target/verb-endings.tsv
```

共通の途中入力を一度ずつ数え、メニューが出た時点の表示と候補を保存する。`conflicts` は確定前の動詞の表記を変える候補を含む回数、`finished` は動詞または語尾を打ち終えた時点での表示回数、`hits` は `nok` まで入力したときに第1候補が辞書の動詞表記と「のか」の組み合わせに一致した回数。これらは診断用で、同音異義語など意図に合った候補も含み得る。「のか」以降で疑問の助詞を失う候補が出た場合は失敗する。

## 入力途中の回帰チェック

同じ入力を使って旧版と新版を別々のフォルダに記録する。キー入力、期待値、件数が異なる結果は比較を中止する。旧版だけが正解した入力は `losses.json` で確認できる。1件でも正解を落とした場合や、変換済み文字の書き換え・かなへの巻き戻し・文節境界の変更・数字の混入のいずれかが総数で増えた場合に失敗する。

```sh
for suite in sentences words; do
  python3 scripts/evaluate-live-stability.py --suite "$suite" --evaluator "$BEFORE_EVALUATOR" --output target/previous
  python3 scripts/evaluate-live-stability.py --suite "$suite" --evaluator "$AFTER_EVALUATOR" --output target/current --baseline target/previous
done
```

## 追加の検証データ

`general` の回帰調査後は、別に取り置いた `validation` でも確認する。GSD の公式 dev と test に同じ抽出条件を適用し、既存の2,400文と同じ入力列および重複を除く。Appleの出力を使わない旧版との比較は次のように実行できる。

```sh
python3 scripts/ime-comparison/sentences.py validation --slime-only --baseline "$BEFORE" --library "$AFTER"
```

## インストール済みの高精度版と Apple 日本語入力の比較

一般文と補完の節にある GSD と PUD のファイルを準備する。Slime は指定したアプリのライブラリと GGUF を読み込み、各入力で高精度プロファイルの起動を確認する。失敗した場合は測定を中止する。個人の履歴を読み込まず毎回新しいエンジンで再生する。Apple 側はこの Mac の設定や学習状態が反映される。採取中はほかのアプリに切り替えない。生の出力には個人の候補が含まれ得るためローカルでのみ扱う。

```sh
app="$HOME/Library/Input Methods/Slime.app"
s=scripts/ime-comparison
python3 "$s/sentences.py" general --bundle "$app" --capture-apple
python3 "$s/predictions.py" --bundle "$app" --capture-apple --output target/before.jsonl
# 変更後は同一の Apple 測定結果を再利用
python3 "$s/sentences.py" general --bundle "$app"
python3 "$s/predictions.py" --bundle "$app" --previous target/before.jsonl --output target/after.jsonl
```

補完は GSD dev/test と PUD の文中名詞と単独名詞の計1,107件。読みの末尾2文字を除いたローマ字入力1,106通りを両者で共有する。Apple の採取は約20分。最後のキーから400ミリ秒待ち、Tab ごとに25ミリ秒待って本文に現れる文字列を最大3件記録する。初期値または同じ候補に戻ると打ち切る。通常変換が混ざる可能性があり、候補ウィンドウ内の全項目を取得する方法とは結果が異なる。Slime は表示候補の先頭3件を取り、Tab で第1候補が確定することも確認する。候補なしも分母に含め、完全一致で採点する。旧版の正解を1件でも失うと比較コマンドは失敗する。

### 補完の取りこぼしと定型表現の検証

```sh
out=target/evaluation/ime-comparison
python3 "$s/predictions.py" --bundle "$app" --previous target/before.jsonl \
  --output "$out/after.jsonl" --loss-report "$out/apple-losses.tsv"
python3 "$s/expressions.py" --baseline-bundle "$previous_app" --bundle "$app"
```

`--loss-report` は1位と上位3件のどちらかで、変更前または変更後に Apple だけが正解した全入力を出力する。判定はスイートごとに行い、同じ入力に複数の正解例がある場合も各例を残す。順位の 0 は候補外を示す。出力はほかの生データと同様にローカルで扱う。

- `no-menu` は候補なし、`lower-rank` は正解が2、3位にある例。
- `different-lead` は先行文節の表記がどの候補でも一致しない例。文中名詞では直前の助詞までを照合する。
- `missing-word` はそれ以外の候補外。辞書未収録に加え、順位や表示制御による除外も含む。
- `hit` は1位正解。`lost_top1` と `lost_top3` はそれぞれ Apple だけが正解した場合に真になる。

`first when shown` は候補を表示した入力に限った1位の的中率。`wrong first` は表示したが1位が一致しなかった件数。入力を終えた後の表示は `completion.py` の `--suite finished-all --romaji` で単語、`--suite finished-context --romaji` で文中名詞を測る。後者は GSD train・dev/test と PUD の文中名詞を、読みを省略せずに比較する。どちらも旧版で表示がなかった入力に新たな候補が出ると失敗する。

`expressions.py` は `$previous_app` と `$app` に旧版と新版のアプリを指定する。収録したことわざ・四字熟語などの読みを再生し、末尾2文字を除いた補完、全文のライブ変換と Space、全文入力後の候補表示、入力中に再度変化した表記を比較する。収録語の動作確認なので、一般文の評価には合算しない。

## 文中の名詞補完用データを組み込む

追加の頻度表と単語ベクトルはローカルで作る。データを指定しないビルドでは従来の補完を使う。データと同じフォルダに配布条件と出典を置く。macOS アプリを作るときはこれらも同梱する。生成物と元データはリポジトリには追加しない。

```sh
data="$PWD/target/completion-data"
mkdir -p "$data"
curl -fsSL https://sudachi.s3-ap-northeast-1.amazonaws.com/chive/chive-1.3-mc90.tar.gz -o "$data/chive.tar.gz"
curl -fsSL https://raw.githubusercontent.com/rspeer/wordfreq/master/NOTICE.md -o "$data/NOTICE.md"
curl -fsSL https://creativecommons.org/licenses/by-sa/4.0/legalcode.txt -o "$data/CC-BY-SA-4.0.txt"
uv run --no-project --python 3.12 --with wordfreq==3.1.1 --with numpy==2.5.5 python scripts/prepare-completions.py "$data"
export SLIME_COMPLETION_FREQUENCIES="$data/ja.tsv"
export SLIME_COMPLETION_VECTORS="$data/vectors.bin"
cargo test --workspace
# 高精度モデルとライセンスを指定してから、同じ環境でビルド
SLIME_NEURAL_PROFILE=high-accuracy bash scripts/build-macos.sh
```

[chiVe](https://github.com/WorksApplications/chiVe) は 1.3 mc90 の圧縮ファイルのハッシュを検証し、同梱辞書にもある語のベクトルを4ビットに量子化する。[wordfreq](https://github.com/rspeer/wordfreq/blob/master/NOTICE.md) の日本語頻度から作った索引データには CC BY-SA 4.0 が適用される。入力時の通信は不要。

## 高精度版の回帰テスト

```sh
app="$HOME/Library/Input Methods/Slime.app"
s=scripts/ime-comparison
python3 "$s/regression.py" --bundle "$app" --baseline-bundle "$PREVIOUS_APP"
python3 "$s/keystrokes.py" --bundle "$app" --baseline-bundle "$PREVIOUS_APP"
python3 "$s/deletion.py" --bundle "$app"
```

`PREVIOUS_APP` には更新前のアプリのコピーを指定する。新旧のアプリでそれぞれ同梱のモデルを有効にする。`regression.py` は「もんが」の2種類のローマ字入力とかな入力、口語、複合語を検査する。旧版を指定すると、一般文2,000件の全打鍵で未確定文字列を比較する。途中で勝手に確定した場合や、旧版と1打鍵でも表示が違う場合は失敗する。意図した改善で表示が変わる場合も `changed-preedits.tsv` を確認する。同じ表示であっても、旧版から存在していた表示の揺れは検出できない。

文中の補完は、残りの読みの長さを変えて旧版と比較できる。下のコマンドは Apple の入力ソースを使わない。各条件で旧版のみ正解した例があれば終了コードが非ゼロになる。

```sh
for n in 1 2 3; do
  for suite in context-validation context-pud; do
    python3 "$s/completion.py" --bundle "$app" --baseline-bundle "$PREVIOUS_APP" \
      --suite "$suite" --romaji --omit "$n" --output "target/$suite-$n.tsv" || exit 1
  done
done
```

### ライブ変換の待ち時間と途中の書き換え

```sh
s=scripts/ime-comparison
app="$HOME/Library/Input Methods/Slime.app"
out=target/evaluation/ime-comparison
python3 "$s/transitions.py" --baseline-bundle "$PREVIOUS_APP" --bundle "$app"
python3 "$s/live.py" --bundle "$app" --output "$out/general-live.tsv" \
  --apple-sample "$out/apple-pause.json" --capture-apple-sample
```

一般文2,000件の Apple 参照値は sentences.py で先に採取する。
`--capture-apple-sample` は Apple 日本語入力に切り替え、専用ウィンドウで先頭から20件おきに100件を入力する。各文で最後のキー直後と1秒後を採取する。再利用時はこのオプションだけを外す。採取しない場合は `--apple-sample` も省ける。保存済みの TSV だけで再集計するには `--summarize` を付ける。

Slime は高精度版の FFI にキーを連続で送り、末尾で一度だけ休止する。入力中のエンジンに Space は送らない。複製側で変換候補の検索と再評価を行う。同じ結果を2回届けても再描画されず、確定や候補選択が起きないことを検査する。TSV の settled は再評価後の文字列で、集計時には200msの待機と処理時間の和が1秒を超えた行を入力直後の表記に戻す。AppKit の通信、描画、他の入力欄の処理待ちは含まない。

transitions.py は休止を挟まず、各キーの表示を記録する。語尾の未確定英字を除き、漢字かカタカナを含む部分が変わったとき、最初に異なる位置までの表記を追跡する。変更前に戻った回数を reverted、さらに別の表記に変わった回数を changed_again とする。正しい複合語への更新も含むので、誤変換数とは区別する。どちらかの回数が増えるか最終完全一致数が減ると失敗する。

文ごとにデグレを検出するには `transitions.py` に `--strict` を付ける。以前は完全一致していた文が不一致になった場合、または1文内の `reverted` と `changed_again` の合計が増えた場合は、全体で改善していても失敗する。入力中の一時的な表示と最終結果の組み合わせは `regression.py` でも確認する。

### 「です」「ます」の後ろの誤変換

`python3 scripts/ime-comparison/polite.py --bundle "$app"` は、75種類の文頭と39種類の語尾を組み合わせ、2,925通りをローマ字で入力する。「です」「ます」までの表示に語尾を足した結果と、全体を打った直後の表示を比べる。例として「いい感じです」に「かね」を足しても「いい感じで好かね」にならないことを検査する。さらに、同じ文をかなと2種類のローマ字で入力し、高精度モデルの再評価で崩れないことを確認する。文頭の変換精度や一般文の正解率はこの組み合わせテストの対象外。

### 助詞・助動詞の途中で発生する誤変換

`python3 scripts/ime-comparison/endings.py --bundle "$app"` は、名詞・動詞・形容詞などに語尾を続けた2,862通りを入力し、語尾の2文字目以降でかなが完成するたびに末尾の表記を調べる。「食べたいけど」が最後に正しくなっても、途中で「食べた池」と表示されれば失敗とする。一つの入力で何度崩れても1件と数える。「と思う」は「とおも」までを検査し、「そうかし」「みたかし」では地名を許容する。

別に「そうかしら」「井の頭」「東京で花を買う」「思い出し」などを入力し、打鍵直後・高精度モデルの再評価後・Spaceの先頭候補を検査する。語尾の組み合わせは不具合を再現するために選んでいるため、一般文の精度は別途測定する。

### 一般文で Apple だけが正解したケースの調査

`python3 scripts/ime-comparison/live_losses.py --bundle "$app"` は保存した
`apple-sentences-general.json` の全キー列と順序を照合する。Slime は高精度版に
ローマ字を1打鍵ずつ送り、最後のキー直後の完全一致を比較する。Apple だけが正解した
全件を別セッションでもう一度入力し、Space の第1候補、正解順位（0 は候補外）、
文字列の差分の種類を `live-losses.tsv` に出力する。差分が複数箇所の文は
`multiple` にまとめる。これは表示の分類であり、原因を断定するものではない。
入力休止後の結果や補完は別に測定する。

### 高精度版のライブ変換モデルを作る

入力中の全文候補をローカルの文字列頻度で採点する。直前の表示は辞書検索や学習に
渡さない。入力休止後の再評価には従来どおり GGUF を使う。追加モデルがない場合は
従来の逐次変換を使う。通常のビルドでコーパスをダウンロードすることはない。

1. 一般文の評価に使う UD Japanese GSD r2.18 の train、dev、test と、
   `scripts/build-devset.sh` が展開する JWTD v2 の train を準備する。
2. `live-model/sources.txt` に列挙した Parquet ファイルを同じディレクトリに置く。
   データの利用条件は各配布元を確認する。モデルの同梱は任意で、生成物はリポジトリに含めない。
3. Python 3.11 以降と DuckDB（検証版 2.0.1）、Rust 2024 で以下を実行する。
   一時ファイルに約16 GiB、集計時に数 GiB のメモリを使うため、空き容量に余裕を持たせる。

```sh
s=scripts/ime-comparison
export SLIME_LIVE_MODEL="$PWD/target/evaluation/SlimeNeuralModel.live"
python3 "$s/build_live_model.py" "$PARQUET_DIR" "$SLIME_LIVE_MODEL"
export SLIME_NEURAL_PROFILE=high-accuracy
# SLIME_NEURAL_MODEL と SLIME_NEURAL_MODEL_LICENSE も従来どおり指定する
bash scripts/build-macos.sh
bash scripts/verify-macos-bundle.sh
```

集計前に一般文・開発用・検証用の正解文と完全一致する文と、正解文と36バイト
以上の連続部分を共有する文を除外する。1〜5文字の出現回数を集計し、長い系列の
低頻度項目を間引く。ファイルは8バイトの形式識別子と128 MiBの表からなる。
各バケットには上位8件の照合用タグと対数頻度だけを格納する。利用者の履歴は使わない。

### 高精度版で同音異義語の順位を学習する

上記の文字列頻度モデル（SLIMEL01）に、候補を比較する決定木を追加できる。
省略時は従来のファイルもそのまま読み込める。補完と同じ単語頻度と単語ベクトルを
学習・ビルドの両方で指定する。補完の採点には決定木を使用しない。

追加データは [CC-100 日本語版の第3ファイル](https://huggingface.co/datasets/izumi-lab/cc100-ja-filter-ja-normal/resolve/main/data/train-00002-of-00028-be9a4350d2457930.parquet)
を同じ PARQUET_DIR に置く。JWTD は文字列頻度の学習から除外した10行ごとの
文を使う。一般文・開発用・検証用の表記や読みと一致する例と、そのいずれかと
12文字以上の連続部分を共有する表記は除外する。学習には正解表記と辞書候補の
比較だけを使い、Apple の出力やユーザーの入力は使わない。

以下は Python 3.12、DuckDB 2.0.1、fugashi 1.5.2、unidic-lite 1.0.8、
CatBoost 1.2.10、NumPy で検証した手順。再学習するときは頻度モデルと別の出力名を指定する。

```sh
s=scripts/ime-comparison
export SLIME_COMPLETION_FREQUENCIES="$data/ja.tsv"
export SLIME_COMPLETION_VECTORS="$data/vectors.bin"
ranked="$PWD/target/evaluation/Ranked.live"
python3 "$s/train_live_ranker.py" "$PARQUET_DIR" "$SLIME_LIVE_MODEL" "$ranked"
export SLIME_LIVE_MODEL="$ranked"
bash scripts/build-macos.sh
bash scripts/verify-macos-bundle.sh
```

SLIMEL02 は8バイトの識別子と従来の頻度表に続けて、深さ6の対称木150本を
リトルエンディアンで格納する。各木は6組の特徴番号（u8）と閾値（f32）、
続いて64個の葉の値（f32）を持つ。追加分は42,900バイト。
ファイルサイズや特徴番号が不正なモデルは読み込まない。

### 失点と前回からの悪化を重複なく追跡する

```sh
python3 scripts/ime-comparison/live_losses.py --bundle "$BASE_APP" \
  --previous "$OLDER_APP" --candidate "$NEW_APP" --output "$out/recovery.tsv"
```

基準版が不正解で、Apple または旧版が正解した文を1行ずつ出力する。
両方に該当する文も1回だけ記録する。新たな失点や表示の変化は上記の
transitions.py で全件、補完は predictions.py で別に検証する。

### 手元の MDX 記事を使うライブ変換テスト

記事ディレクトリから日本語の連続部分を抽出し、かなを1文字ずつ高精度版に渡す。
辞書は学習用ツールと同じ fugashi と unidic-lite を使う。コード、URL、英数字は
区切りとして扱い、同じ表記は一度だけ再生する。読みの自動推定には誤りがあり、
表記揺れも含むので、一致率と打鍵中の揺れを分けて見る。

```sh
s=scripts/ime-comparison
out="$(mktemp -d)"
uv run --no-project --python 3.12 --with fugashi==1.5.2 --with unidic-lite==1.0.8 \
  python "$s/prose.py" --articles "$ARTICLES" --bundle "$BASE_APP" --output "$out/base.jsonl"
python3 "$s/prose.py" --previous "$out/base.jsonl" --bundle "$NEW_APP" \
  --output "$out/new.jsonl" --strict
```

比較時は初回と同じ読みを使う。以前一致した最終表記を失った場合や、
再変更・元の表記への戻りの合計が1区間でも増えた場合は失敗する。
出力には下書きを含む記事の抜粋・読み・途中表示が入るため、ローカルで保管する。
