# ChimeraAU のビルド手順（macOS）

前提ツール: Xcode（または Command Line Tools + auval）、rustup、CMake 3.22 以上、JUCE 8.0.4

リポジトリの構成:

- `crates/chimera/` — CHIMERA エンジン（Rust）
- `crates/chimera-ffi/` — エンジンの C-ABI バインディング（Rust、静的ライブラリ）
- `plugin/` — JUCE 製 AU プラグイン本体（C++）
- `public/data/` — CMU 発音辞書（FFI がビルド時に埋め込みます）

## 1. JUCE 8.0.4 を用意する

```sh
git clone --branch 8.0.4 --depth 1 https://github.com/juce-framework/JUCE ~/JUCE
```

## 2. FFI 静的ライブラリ（ユニバーサル）

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
cd <このリポジトリ>
cargo build --release -p chimera-ffi --target aarch64-apple-darwin
cargo build --release -p chimera-ffi --target x86_64-apple-darwin
lipo -create \
  target/aarch64-apple-darwin/release/libchimera_ffi.a \
  target/x86_64-apple-darwin/release/libchimera_ffi.a \
  -output target/libchimera_ffi_universal.a
```

## 3. プラグイン本体

```sh
cmake -S plugin -B build-universal -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_OSX_ARCHITECTURES="arm64;x86_64" \
  -DJUCE_PATH=$HOME/JUCE \
  -DCHIMERA_DIR=<このリポジトリのパス> \
  -DCHIMERA_FFI_LIB=<このリポジトリのパス>/target/libchimera_ffi_universal.a
cmake --build build-universal -j4
```

成果物は `build-universal/ChimeraAU_artefacts/Release/AU/ChimeraAU.component` です。

手元のアーキテクチャだけで良い開発用ビルドなら、`cargo build --release -p chimera-ffi`
（ホスト用）の後に `-DCMAKE_OSX_ARCHITECTURES="arm64"`（Apple Silicon の場合）で構成し、
`CHIMERA_FFI_LIB` の既定値（`<CHIMERA_DIR>/target/release/libchimera_ffi.a`）が使えます。

## 4. インストールと検証

```sh
cp -R build-universal/ChimeraAU_artefacts/Release/AU/ChimeraAU.component \
  ~/Library/Audio/Plug-Ins/Components/
auval -v aumu Chm1 Chmr
```

`AU VALIDATION SUCCEEDED` と出れば成功です。Logic Pro を起動して
インストゥルメントに「ChimeraAU」が出ることを確認してください。

## 5. （任意）.pkg インストーラを作る

```sh
mkdir -p /tmp/stage/Library/Audio/Plug-Ins/Components /tmp/scripts
cp -R ~/Library/Audio/Plug-Ins/Components/ChimeraAU.component \
  /tmp/stage/Library/Audio/Plug-Ins/Components/
cp packaging/postinstall /tmp/scripts/postinstall && chmod +x /tmp/scripts/postinstall
pkgbuild --root /tmp/stage --scripts /tmp/scripts \
  --identifier local.chimera.au.pkg --version 1.4.1 \
  --install-location / ~/ChimeraAU-1.4.1.pkg
```

postinstall は、初回インストール時に `~/Music/ChimeraAU/` へ歌詞サンプルと
README を置きます（既存の歌詞ファイルは上書きしません）。
