# ChimeraAU

**An Audio Unit plug-in of CHIMERA, the physical-modelling vocal synth, for Logic Pro.**

物理モデリングのボーカルシンセ [CHIMERA](https://github.com/jamesondh/chimera-vocal-synth)（Jameson Hodge 氏、MIT License）を、Logic Pro で使える Audio Unit プラグインにしたものです。CHIMERA 本家とは関係のない、非公式の移植です。

MIDI ノートを弾くと、歌詞の音節を1つずつ歌います。サンプルは使わず、物理モデリングで声を作ります。

## お願い

個人的に使うために開発したプラグインです。Issue・プルリクエスト・機能リクエストは受け付けていません。ご了承ください。

*This is a personal project. Issues and pull requests are not accepted.*

## 免責事項

このソフトウェアは現状のまま提供されるもので、動作や結果について一切保証しません。利用によって生じたいかなる損害についても、作者は責任を負いません。ライセンス上の無保証条項は LICENSE（AGPLv3）および LICENSES フォルダ内の各ライセンスを参照してください。

*This software is provided "as is", without warranty of any kind. The author is not liable for any damages arising from its use. See the LICENSE files for the full warranty disclaimer.*

## 特徴

- 歌詞エディタ：テキスト欄に歌詞を書いて「Update」で適用。歌詞は Logic プロジェクトと一緒に保存されます
- 歌っている音節のハイライト表示（歌詞欄＋Segments 欄）
- Segments 欄：適用中の歌詞を音節ごとに「 | 」で区切って1行表示。再生中の音節は常に左端に表示されます
- Syllables トグル：歌詞欄の中身も音節区切り表示に切り替えられます
- Voice 切り替え：Human / Songbird / Seal / Alligator / Elephant
- パラメータ4つ（Human のとき Body / Breathiness / Tension / Vibrato）
- ADSR エンベロープ（プラグイン側のゲイン段。Attack / Decay / Sustain / Release）
- 表示倍率 100% / 125% / 150% の切り替え（プロジェクトに保存）
- Apple Silicon / Intel 両対応（ユニバーサルバイナリ）

## 動作環境

- macOS（Apple Silicon / Intel）
- Logic Pro など Audio Unit が使えるホスト
- 歌詞は英語テキストか IPA のみ対応（日本語のかな歌詞には対応していません）

## 動作確認環境

- MacBook Air（Apple M1）— ビルド、auval 検証、音出し確認
- Mac mini（Apple M2）— インストールと動作確認
- Logic Pro 13.0

## インストール

Releases に .pkg がある場合は、それを開くだけで入ります（開発者署名ではないため、Gatekeeper の警告が出たら右クリック→「開く」か、システム設定 > プライバシーとセキュリティ で許可してください）。

ソースからビルドする手順は [BUILDING.md](BUILDING.md) を参照してください。

## 使い方

1. ソフトウェア音源トラックを作成し、インストゥルメントに「ChimeraAU」を選びます
2. 歌詞欄に歌詞を書き、「Update」ボタンを押します
3. ノートを弾くたびに次の音節へ進みます

起動時に `~/Music/ChimeraAU/lyrics.txt` があれば、初期の歌詞として読み込みます。

## ライセンス

このリポジトリの内容は、部品ごとにライセンスが異なります。詳細は [NOTICE.md](NOTICE.md) を参照してください。

- プラグイン本体（`plugin/`）：**GNU AGPLv3**（JUCE Framework を AGPL の条件で使用しているため）。全文は [LICENSE](LICENSE)
- CHIMERA エンジン（`crates/chimera/`）：MIT License, Copyright (c) 2026 Jameson Hodge
- FFI 層（`crates/chimera-ffi/`）：MIT License
- CMU Pronouncing Dictionary（`public/data/`）：Carnegie Mellon University のライセンス
- JUCE Framework：AGPLv3 / 商用ライセンスのデュアルライセンス（本プロジェクトは AGPLv3 の条件で使用）

このプラグインで作った楽曲の権利は、作った人のものです（ライセンスはソフト自体にのみかかります）。

## クレジット

- CHIMERA — Jameson Hodge — https://github.com/jamesondh/chimera-vocal-synth
- CMU Pronouncing Dictionary — Carnegie Mellon University
- JUCE Framework — https://github.com/juce-framework/JUCE
- 開発協力 — Muse（Meta の AI アシスタント）
