## Slime
<img src="assets/mascot.svg" alt="Slime" width="80">

A free Japanese IME for Mac users. Live conversion, completion, everything done in local.

## Install

Appleシリコン搭載のMac（macOS 13以降）に、[Homebrew](https://brew.sh/ja/) でインストールできます。

```sh
brew install --cask unvalley/tap/slime
```

1. Macからログアウトして、もう一度ログインします。
2. 「システム設定」→「キーボード」→「テキスト入力」の「編集」を開きます。
3. 「＋」→「日本語」から「ひらがな (Slime)」を追加し、入力メニューで選びます。

メニューバーの「Slime設定…」からユーザー辞書を移行できます。履歴の参照と学習を一時停止するには「プライベートモード」を選びます。

更新は `brew upgrade --cask unvalley/tap/slime` を実行し、ログインし直します。
削除は入力ソースから外してから `brew uninstall --cask unvalley/tap/slime` を実行します。

[標準辞書版をソースからビルドする手順](https://github.com/unvalley/homebrew-tap#slime-source) · [ロゴとアイコン](docs/brand/)

## ライセンス

本体は [MIT](LICENSE) です。[Mozc由来の辞書](crates/slime-converter/data/MOZC_DICTIONARY_LICENSE.txt)、[変換モデル](crates/slime-neural/data/ZENZ_V3_2_SMALL_LICENSE.txt)、[ライブ変換モデル](scripts/ime-comparison/live-model/NOTICE.txt)、[補完データ](scripts/ime-comparison/completion-notices.txt)、[追加辞書](docs/dictionary-packs.md)にはそれぞれの利用条件が適用されます。
