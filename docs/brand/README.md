# Slimeのロゴとアイコン

<img src="app-icon.png" width="224" alt="ライム色のスライムを描いたmacOSのアプリアイコン">

頭の上で跳ねるふたつのしずくは、日本語の濁点「゛」です。ロゴの末尾には、次のひと文字を待つ入力カーソルを添えました。

<img src="../../assets/mark.svg" width="16" alt="">　<img src="../../assets/mark.svg" width="32" alt="">　<img src="../../assets/mark.svg" width="64" alt="入力メニューとファビコンのマーク">

入力メニューとブラウザのタブでは、小さくても目と濁点を見分けられるように、ライムと炭色の2色で描いています。

[ライト版](slime.png) · [ダーク版](slime-dark.png) · [マスコットの原画](../../assets/mascot.svg) · [マークのSVG](../../assets/mark.svg)

## 画像の更新

リポジトリのルートで `assets/render.sh` を実行すると、README用の画像を再生成できます。生成にはlibrsvgの `rsvg-convert` を使います。

アプリアイコンのプレビューは、macOSで `scripts/build-macos.sh` を実行したあと、次のコマンドで更新できます。

```sh
cp target/macos/Slime.iconset/icon_512x512.png docs/brand/app-icon.png
```
