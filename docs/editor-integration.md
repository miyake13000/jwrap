# エディタとの連携

jwrap を新しいエディタに対応させるとき、または Neovim プラグインの内部を知りたいときの資料です。

## 層の分け方

| 層 | 場所 | 内容 |
|---|---|---|
| 整形 | `jwrap` クレートの直下 | 幅・禁則・段落の判定、整形（`format_range`、`reflow_from`）、右寄せ（`align_right`）、検査（`lint`） |
| エディタ共通 | `jwrap::edit` | 書いている最中の操作（`newline`、`auto_wrap`）、変更範囲の計算（`diff`）、列の単位の変換、曖昧幅の文字の範囲 |
| 呼び出し手段 | `crates/jwrap-nvim` など | エディタとのデータの受け渡し（今はプロセス＋JSON） |
| エディタ固有 | `lua/jwrap` など | キー割り当て、自動コマンド、undo のまとめ方、colorcolumn、`setcellwidths()` で除く文字の決定 |

- どのエディタでも同じ動作にしたいもの（Enter を押したときの字下げ、自動追従で次の行を引き上げるかの判定）は `jwrap::edit` に置きます。エディタごとに実装し直すと、動作が少しずつずれるためです。
- エディタの設定や API に依存するものは、エディタ側の言語（Lua、TypeScript）に置きます。Rust 側でエディタごとのモジュールは作りません。
- エディタによって列の数え方が違います（Neovim はバイト、VSCode は UTF-16）。`jwrap::edit::to_byte_col` と `from_byte_col` に `ColumnUnit` を渡して変換します。
- エディタの設定（自動追従の有無、対象の filetype など）は Rust の `Config` に入れません。`Config` は整形の規則だけを持ちます。

## 呼び出し手段

呼び出し手段ごとにクレートを分けます。どれも crates.io には公開しません（`publish = false`）。

| クレート | 手段 | 使うエディタ | 状態 |
|---|---|---|---|
| `jwrap-nvim` | 子プロセス＋JSON | Neovim（他のエディタからも使える） | 実装済み |
| `jwrap-nvim`（置き換え） | mlua のネイティブモジュール | Neovim | 検討中 |
| `jwrap-wasm` | wasm-bindgen | VSCode | 実装中（整形と検査のみ） |

mlua や WebAssembly は `crate-type = ["cdylib"]` と専用の依存・ビルド設定が要るため、公開する `jwrap` クレートには混ぜません。

## jwrap-wasm の API

`jwrap-wasm` は、jwrap を WebAssembly にして JavaScript から呼べるようにします。`wasm-pack build --target nodejs` で、`.wasm` と JavaScript のつなぎのコードができます。
行と列の数え方は VSCode の API に合わせています（行は 0 始まり、列は 0 始まりの UTF-16 の位置）。

```js
const { Formatter } = require("./wasm/jwrap_wasm.js");
const f = new Formatter({ width: 70, hang: "over", ambiwidth: 2, config: "<設定ファイルの中身>" });
f.format(text, start, end); // { start, end, lines }（行 start..end を lines に置き換える）。変更がなければ undefined
f.lint(text);               // [{ line, col, endCol, code, message }]
f.free();                   // WASM 側のメモリを解放する
```

- `Formatter` は規則（正規表現など）を組み立て済みで持つので、設定が変わらない間は使い回せます。
- WASM はファイルを読めないため、設定ファイルはパスではなく中身の文字列で渡します。`width`、`hang`、`ambiwidth` は、ファイルにあればそちらが優先されます（Neovim と同じ）。
- 本文は文書全体を文字列で渡します。結果は行単位の置き換えなので、エディタ側で 1 つの編集にできます。

## jwrap-nvim のプロトコル

`jwrap-nvim` は、バッファの内容を標準入力から受け取り、結果を JSON で標準出力に書きます。
行と列の数え方は Neovim の `nvim_win_get_cursor()` に合わせています（行は 1 始まり、列は 0 始まりのバイト位置）。

```sh
jwrap-nvim <コマンド> [オプション] < バッファの内容
```

### コマンド

| コマンド | 内容 | 必要なオプション |
|---|---|---|
| `format` | 段落をすべて整形する。`--range` で範囲を限定できる | なし |
| `reflow` | `--line` の行から段落の終わりまでを詰め直す | `--line` |
| `newline` | `--line`/`--col` の位置で改行し、新しい行から段落の終わりまでを詰め直す | `--line`、`--col` |
| `wrap` | 編集のあとの自動の詰め直し。行が幅を超えたか、`--before`（編集前の行）の行末が自動の折り返しだったときだけ詰め直す | `--line` |
| `align` | `--line`/`--col` から行末（または `--end-col`）までを右寄せする | `--line`、`--col` |
| `lint` | 幅超過と禁則違反を報告する。問題があれば終了コード 1 | なし |
| `cellwidths` | 曖昧幅の文字の範囲を出力する（入力は読まない） | なし |

### オプション

| オプション | 内容 |
|---|---|
| `--width N`、`--hang over\|off`、`--ambiwidth 1\|2`、`--config FILE` | `jwrap` コマンドと同じ |
| `--range A:B` | `format` の対象行（1 始まり、B を含む） |
| `--line N` | 対象の行（1 始まり） |
| `--col C` | 対象の列（0 始まりのバイト位置） |
| `--end-col C` | `align` の対象の終わり（0 始まりのバイト位置、含まない） |
| `--before TEXT` | `wrap` で使う、編集前の `--line` の行の内容 |
| `--cursor L:C` | `format`/`reflow` でカーソル位置を追跡する（L は 1 始まり、C は 0 始まりのバイト位置） |

### 出力

#### 整形系（`format`、`reflow`、`newline`、`wrap`、`align`）

```json
{"changed": true, "start": 41, "end": 44, "lines": ["...", "..."], "cursor": [43, 44]}
```

| フィールド | 内容 |
|---|---|
| `changed` | 変更があったか。`false` のときは `start`/`end`/`lines` がない |
| `start`、`end` | 置き換える行の範囲（0 始まり、`end` を含まない。`nvim_buf_set_lines()` と同じ） |
| `lines` | 置き換え後の行 |
| `cursor` | 新しいカーソル位置 `[行, 列]`（行は 1 始まり、列は 0 始まりのバイト位置）。分からないときは `null` |

#### `lint`

```json
{"diagnostics": [{"line": 0, "col": 60, "end_col": 120, "code": "width", "message": "line is 80 columns wide, over the limit of 40"}]}
```

| フィールド | 内容 |
|---|---|
| `line` | 行（0 始まり） |
| `col`、`end_col` | 範囲（0 始まりのバイト位置、`end_col` を含まない） |
| `code` | `width`（幅超過）、`line-start`（行頭禁則）、`line-end`（行末禁則） |
| `message` | 説明 |

#### `cellwidths`

```json
{"ranges": [[161, 161], [164, 164], [167, 167]]}
```

各要素は、曖昧幅の文字のコードポイントの範囲 `[開始, 終了]`（両端を含む）です。Unicode の定義どおりの範囲で、Nerd Font のアイコン（私用領域）や罫線も含みます。表示幅を変えない文字を除くのはプラグイン側（`lua/jwrap/init.lua` の `keep_width`）です。

### 終了コード

| コード | 意味 |
|---|---|
| 0 | 成功 |
| 1 | `lint` で問題が見つかった |
| 2 | 引数・入力・設定ファイルの誤り |
