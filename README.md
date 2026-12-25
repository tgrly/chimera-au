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
- 多言語の歌詞（1.6.0〜）：日本語のかな歌詞は1モーラ＝1音節で歌います。中国語は漢字（辞書を内蔵）でもピンインでも、ロシア語・韓国語もそのまま入力できます
- 歌詞の言語セレクタ（1.7.0〜）：ラテン文字の歌詞を英語／トルコ語／フィンランド語／スペイン語（1.8.0〜）のどれで読むかを Voice の横の「Lang」で切り替えます（かな等の文字種判別はそのまま。選択はプロジェクトに保存）
- 歌っている音節のハイライト表示（歌詞欄＋Segments 欄）
- Position Map：再生位置と音節の対応を記録し、途中から再生してもその位置の音節を歌います（詳しくは下の「Position Map」節）
- Segments 欄：適用中の歌詞を音節ごとに「 | 」で区切って1行表示。再生中の音節は常に左端に表示されます
- Syllables トグル：歌詞欄の中身も音節区切り表示に切り替えられます
- Voice 切り替え：Human / Songbird / Seal / Alligator / Elephant
- パラメータ4つ（Human のとき Body / Breathiness / Tension / Vibrato）
- ADSR エンベロープ（プラグイン側のゲイン段。Attack / Decay / Sustain / Release）
- 表示倍率 100% / 125% / 150% の切り替え（プロジェクトに保存）
- Apple Silicon / Intel 両対応（ユニバーサルバイナリ）

## 動作環境

- macOS（Apple Silicon / Intel）
- Audio Unit が使えるホスト。ただし**動作確認は Logic Pro 13.0 のみ**で行っており、他のホストでの動作は未確認です（特に Position Map はホストが渡す再生位置情報に依存します）
- 歌詞は英語テキストか IPA に対応。1.6.0 からは日本語のかな、中国語（漢字・ピンイン）、ロシア語（キリル文字）、韓国語（ハングル）の歌詞も、文字種で自動判別して歌います（本家エンジンの更新を取り込んだもの）。1.7.0 からはラテン文字の歌詞の読みを英語／トルコ語／フィンランド語から、1.8.0 からはスペイン語も選べます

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

## Position Map（再生位置と音節の対応）

ChimeraAU は通常、ノートが来るたびに歌詞を先頭から順に歌っていきます。そのため、曲の途中から再生すると、再生位置とは関係なく「前回止めた所の続き」や「先頭」から歌い始めてしまいます。ミックス作業のように途中再生が多い使い方では、これが不便です。

Position Map はこれを解決する機能です。

### 仕組み

- 再生中、プラグインはホストから再生位置（拍の位置）を受け取ります。ノートが鳴るたびに「この位置ではこの音節を歌った」という対応を、内部の対応表に記録していきます。
- 次回からは、記録済みの位置のノートは、再生をどこから始めても記録された音節を歌います。ループ再生でも、同じ位置では同じ音節を歌います。
- 対応表は Logic プロジェクトと一緒に保存されるので、プロジェクトを開き直しても残ります。
- 歌詞のハイライト表示と Segments 欄の追従は、Position Map で発声する場合もそのまま動きます。

### 使い方

1. 最初に、曲の先頭から通して1回再生してください。再生した範囲について対応表が作られます（途中まで再生した場合は、その範囲だけが記録されます）。
2. 以後は、どの位置から再生しても、その位置の音節を歌います。
3. 対応が固まったら「Freeze」ボタンを押すと、記録が止まり、対応表を引くだけの固定モードになります。意図しない上書きや追加を防げます。
4. ステータス欄に「Map: ◯」と記録済みのノート位置の数が表示されます（Freeze 中は「Map: ◯ frozen」）。

### 注意と仕様

- 記録と参照は、ホストの再生中のみ行われます。停止中に鍵盤で試し弾きしたときは、従来通り順番に歌います。
- 歌詞を「Update」で変更すると、対応表は消去されます（歌詞と対応が合わなくなるため）。新しい歌詞で再生し直して作り直してください。
- MIDI ノートを移動・追加・削除した場合は、その位置の対応がずれます。「Clear」ボタンで対応表を消去してから再生し直すか、Freeze を外して再生し直してください（未記録の位置は、その場で新しく記録されます）。
- 同じ位置に複数のノートがある場合（和音など）は、出現順に連続した音節を割り当てます。
- 対応は拍の位置で記録するため、曲中でテンポが変わっても位置と音節の対応は保たれます。
- 対象は歌詞を使う Human の声のみです（生き物の声は歌詞を使いません）。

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
