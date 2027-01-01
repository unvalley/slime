# Slime

Mac向けの日本語IMEです。ライブ変換、入力補完、履歴の学習はすべてMac上で処理します。

## インストール

macOS 13以降で、[Homebrew](https://brew.sh/ja/) とXcodeを使って標準辞書版をビルドします。

```sh
brew tap unvalley/tap
brew install --formula unvalley/tap/slime-source
mkdir -p "$HOME/Library/Input Methods"
ln -s "$(brew --prefix unvalley/tap/slime-source)/libexec/Slime.app" "$HOME/Library/Input Methods/"
```

1. Macからログアウトして、もう一度ログインします。
2. 「システム設定」→「キーボード」→「テキスト入力」の「編集」を開きます。
3. 「＋」→「日本語」から「ひらがな (Slime)」を追加し、入力メニューで選びます。

メニューバーの「Slime設定…」からユーザー辞書を移行できます。履歴の参照と学習を一時停止するには「プライベートモード」を選びます。

## ライセンス

本体は [MIT](LICENSE) です。[Mozc由来の辞書](crates/slime-converter/data/MOZC_DICTIONARY_LICENSE.txt)と[追加辞書](docs/dictionary-packs.md)にはそれぞれの利用条件が適用されます。
