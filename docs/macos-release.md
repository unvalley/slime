# macOS 配布手順

AppleシリコンのMacで、配布対象のコミットをクリーンな作業ツリーにチェックアウトする。
`Info.plist` のリリースバージョン、ビルド番号、対象コミットのCIを確認する。
Developer ID Application証明書と、Keychainに保存したnotarytoolのプロファイルを使う。

```sh
export SLIME_DISTRIBUTION=1
export SLIME_CODESIGN_IDENTITY='Developer ID Application: …'
export SLIME_NOTARY_PROFILE='…'
export SLIME_BILLING_ENVIRONMENT=community
export SLIME_NEURAL_MODEL="$(scripts/fetch-neural-model.sh)"
export SLIME_NEURAL_MODEL_LICENSE="$PWD/crates/slime-neural/data/ZENZ_V3_2_SMALL_LICENSE.txt"
export SLIME_NEURAL_PROFILE=high-accuracy
```

`community` は決済・ライセンス確認をコンパイル対象から外す。
[Polar版](billing.md)を作る場合だけ `production` を指定する。
[補完データとライブ変換モデル](../scripts/ime-comparison/README.md)を準備し、
`SLIME_COMPLETION_FREQUENCIES`、`SLIME_COMPLETION_VECTORS`、`SLIME_LIVE_MODEL` に絶対パスを指定する。

```sh
scripts/build-macos.sh
scripts/verify-macos-bundle.sh
scripts/notarize-macos.sh
```

公証ログは `target/macos/notary.*/` に残る。末尾にSHA-256とともに表示される
`Slime-<version>-arm64.zip` を展開し、署名と公証チケット、変換の動作を確認する。
GitHub Releasesの `v<version>` にはこのZIPだけを添付する。
公開URLから再取得し、SHA-256の一致を確認してから
[Tap](https://github.com/unvalley/homebrew-tap)の `Casks/slime.rb` を更新する。
公開済みのバージョンは差し替えない。
