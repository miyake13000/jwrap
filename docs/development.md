# 開発ガイド

## 構成

```
Cargo.toml                 ワークスペース
crates/jwrap/              公開するクレート（ライブラリと jwrap コマンド）
  src/lib.rs                 ライブラリの入口。整形の関数はクレートの直下に公開する
  src/config.rs              設定、既定値、文字幅・禁則の判定
  src/parse.rs               行の解析（字下げ・項目記号・注記）と段落の切り出し
  src/wrap.rs                折り返し（改行できる位置の判定、行の割り付け）
  src/ops.rs                 整形の操作（整形、詰め直し、右寄せ）と位置の追跡
  src/lint.rs                検査
  src/edit.rs                jwrap::edit（エディタ共通の操作、列の単位の変換）
  src/main.rs                jwrap コマンド（人が使う CLI。feature `cli`）
  tests/spec.rs              仕様のテスト
  tests/fixtures/            回帰テスト用の文書
crates/jwrap-nvim/         Neovim プラグインのバックエンド（公開しない）
crates/jwrap-wasm/         VSCode 拡張機能用の WebAssembly（公開しない）
lua/jwrap/init.lua         Neovim プラグイン本体
plugin/jwrap.lua           Neovim のコマンド定義
doc/jwrap.txt              Neovim のヘルプ（:help jwrap。英語。コマンドやオプションを変えたら更新する）
editors/vscode/            VSCode 拡張機能（TypeScript）
  src/extension.ts           本体
  wasm/                      wasm-pack の出力（生成物。Git には入らない）
.vscode/                   VSCode 拡張機能の開発用の起動設定（F5）
docs/                      ドキュメント
```

層の分け方と、新しいエディタに対応させるときの方針は [editor-integration.md](editor-integration.md) にあります。

ライブラリだけを使う場合は、CLI 用の依存（`serde_json`）を外せます。

```toml
jwrap = { version = "0.1", default-features = false }                        # 整形のみ
jwrap = { version = "0.1", default-features = false, features = ["serde"] }  # Config を JSON などから読む
```

`Cargo.toml` の `readme` はリポジトリ直下の `README.md` を指し、`crates/jwrap/LICENSE` は直下の `LICENSE` へのシンボリックリンクです。どちらも `cargo package` でクレートに含まれます。

## ビルドとテスト

```sh
cargo build --release                          # target/release/jwrap と jwrap-nvim ができる
cargo test --workspace
cargo test -p jwrap --no-default-features      # ライブラリだけでビルドできるか
cargo clippy --workspace --all-targets --all-features
cargo fmt --all
cargo package -p jwrap --list                  # 公開するファイルの確認
```

### 回帰テストの文書

`crates/jwrap/tests/fixtures/minutes.txt` は、議事録メールの書式（入れ子の項目記号、右寄せの注記、全角スペースの混じったインデント、手で入れた改行など）を再現した架空の文書です。
`minutes.formatted.txt` はそれを整形した結果で、`minutes_golden` テストで比較しています。
規則を変えて結果が変わるときは、差分を確認してから作り直してください。

```sh
F=crates/jwrap/tests/fixtures
target/release/jwrap format $F/minutes.txt > $F/minutes.formatted.txt
git diff $F
```

テストに実在の氏名やメールアドレスを含む文書を入れないでください。

### VSCode 拡張機能

Node.js と `wasm-pack` が必要です。

```sh
cd editors/vscode
npm install        # 初回のみ
npm run build      # jwrap-wasm を WASM にビルドし、拡張機能を dist/ にまとめる
npm run check      # TypeScript の型検査
```

リポジトリを VSCode で開き、F5（「Run jwrap extension」）で、拡張機能を読み込んだ別ウィンドウが開きます。起動の前に `npm run build` が自動で実行されます。

### Neovim での動作確認

プラグインを読み込まずに、このリポジトリだけで試せます（先に `cargo build --release -p jwrap-nvim`）。

```sh
nvim -u NONE --cmd "set rtp^=$PWD" \
  -c "runtime plugin/jwrap.lua" \
  -c "lua require('jwrap').setup({})" \
  -c "JwrapEnable" crates/jwrap/tests/fixtures/minutes.txt
```

`TextChangedI` は、先行入力が残っている間は発火しません。`feedkeys()` でキーをまとめて流し込むと、挿入モードの自動追従を確かめられません。実際に打鍵するか、疑似端末（pty）から 1 文字ずつキーを送って確かめてください。

## 設計上の判断

経緯の詳細は [requirements.md](requirements.md) にあります。

- **改行の種類を記録しない。** プレーンテキストには、自動で入れた改行か手で入れた改行かという情報が残りません。そこで「編集した位置より後ろだけを詰め直す」ことで、手で入れた改行を守ります。自動追従で次の行を引き上げるかどうかは、編集前の行が詰まっていたかで判断します。
- **中核は Rust にし、Neovim からは子プロセスとして呼ぶ。** 1 文字入力するたびに呼ぶため、プロセスの起動を含めて数 ms で終わる必要があります（実測で約 1.4ms）。Python や Node.js では 40ms 以上かかります。Go ではなく Rust にしたのは、WebAssembly に変換したときに小さく収まるためです。
- **LSP サーバにはしない。** LSP の入力時整形はきっかけにする文字を列挙する仕組みで、任意の文字の入力に追従する用途に合いません。
- **ヘッダや署名を自動で見分けない。** 判定を誤ったときの影響が大きいため、整形したくない部分は利用者が範囲を指定して避けます。
