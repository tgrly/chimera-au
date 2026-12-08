# ライセンスと出典について (NOTICE)

ChimeraAU は複数のオープンソースソフトウェアを組み合わせたものです。
部品ごとのライセンスは以下の通りです。

## このリポジトリのコード

### プラグイン本体 — `plugin/`
- ライセンス： **GNU Affero General Public License v3 (AGPLv3)**
- 全文： リポジトリ直下の `LICENSE`
- JUCE Framework を AGPL の条件で使用しているため、JUCE と組み合わさる
  プラグイン本体は AGPLv3 で公開します。

### FFI 層 — `crates/chimera-ffi/`
- ライセンス： **MIT License**
- Rust エンジンとプラグインをつなぐ C-ABI バインディング（このプロジェクトで作成）。

### CHIMERA エンジン — `crates/chimera/`
- ライセンス： **MIT License, Copyright (c) 2026 Jameson Hodge**
- 全文： `LICENSES/LICENSE-CHIMERA-MIT.txt`
- 出典： https://github.com/jamesondh/chimera-vocal-synth
- 本家 commit `30f0e93`（2026-12-06 時点の main）を基に、以下の変更を加えたコピーです。
  - FFI から使うため `expand_numbers` を `pub` に変更
  - （旧版で cherry-pick していた性能修正 `e780f7d` は本家 main に取り込み済みのため不要になりました）

## 同梱データ

### CMU Pronouncing Dictionary — `public/data/cmudict.txt.gz`
- ライセンス： `LICENSES/CMUDICT-LICENSE.txt`
  （Copyright (C) 1993-2015 Carnegie Mellon University、BSD スタイル）
- FFI 層が歌詞の読み変換に使い、バイナリに埋め込まれます。

### 中国語ピンイン辞書 — `public/data/mandarin.txt.gz`
- ライセンス： `LICENSES/MANDARIN-PINYIN-LICENSE.txt`
  （pinyin-data / phrase-pinyin-data、Copyright (c) 2016 mozillazg、MIT License。本家 CHIMERA の `tools/build-mandarin.ts` が生成したファイル）
- FFI 層が漢字歌詞の読み変換に使い、バイナリに埋め込まれます。

## 外部依存（リポジトリには含みません）

### JUCE Framework 8.0.4
- ライセンス： **GNU AGPLv3 / 商用ライセンスのデュアルライセンス**
  （本プロジェクトは AGPLv3 の条件で使用しています）
- 参考： `LICENSES/JUCE-LICENSE.md`
- 入手先： https://github.com/juce-framework/JUCE （タグ 8.0.4）
- ビルド時に別途クローンして `JUCE_PATH` で指定します（BUILDING.md 参照）。

### Rust クレート（crates.io）
- エンジンと FFI が使う依存クレート（serde、serde_json、libm、flate2 など）は
  それぞれのライセンス（多くは MIT / Apache-2.0 のデュアル）に従います。
  依存の固定は `Cargo.lock` を参照してください。
