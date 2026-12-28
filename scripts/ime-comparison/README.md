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

処理時間は `daily` と `diagnostic` の合計99文を1回ウォームアップしたあと、4回ずつ交互に計測する。1キーごとにFFI呼び出しから応答のJSON読み取りとバッファ解放までを計り、マイクロ秒単位で中央値・95・99パーセンタイルと全サンプルを出力する。アプリ側の描画と遅延再評価は含まない。
