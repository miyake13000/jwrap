# 設定

設定は 2 か所で行います。

- **Neovim のオプション**（`require("jwrap").setup({...})`）：幅やぶら下げ、自動整形のオン・オフ、表示の補助
- **設定ファイル（JSON）**：項目記号や禁則文字など、整形の規則そのもの。CLI（`jwrap --config`）と Neovim（`config_file`）で同じファイルを使えます

CLI と Neovim の両方で同じ規則を使いたい場合は、規則を設定ファイルにまとめ、両方からそのファイルを指定してください。

## Neovim のオプション

```lua
require("jwrap").setup({
  cmd = nil,
  width = 70,
  hang = "over",
  ambiwidth = 2,
  config_file = nil,
  filetypes = {},
  auto_reflow_on_newline = true,
  auto_wrap = true,
  auto_reflow_normal = true,
  colorcolumn = true,
  cellwidths = false,
  lint = true,
  lint_events = { "BufWritePost", "TextYankPost" },
})
```

| オプション | 既定値 | 内容 |
|---|---|---|
| `cmd` | `nil` | 整形用のプログラム（`jwrap-nvim`）のパス。`nil` なら、プラグイン内の `target/release/jwrap-nvim`、`PATH` 上の `jwrap-nvim` の順に探す |
| `width` | `70` | 1 行の最大幅。バッファごとに `:JwrapEnable width=N` で上書きできる |
| `hang` | `"over"` | 句読点の行末のぶら下げ。`"off"` にすると追い出しのみで幅内に収める |
| `ambiwidth` | `2` | 曖昧幅の文字（`○ ※ …` など）の幅。`1` または `2` |
| `config_file` | `nil` | 設定ファイル（JSON）のパス。ファイルに書いた `width`、`hang`、`ambiwidth` は、上のオプションより優先される |
| `filetypes` | `{}` | 自動で有効にするファイルタイプ（例: `{ "mail" }`）。空なら自動では有効にならず、`:JwrapEnable` で有効にする |
| `auto_reflow_on_newline` | `true` | 挿入モードの `<CR>` で、後ろを詰め直す |
| `auto_wrap` | `true` | 挿入モードの編集に追従して詰め直す |
| `auto_reflow_normal` | `true` | ノーマルモードの編集（`x`、`dw`、`p`、`J` など）に追従して詰め直す |
| `colorcolumn` | `true` | 最大幅の位置に `colorcolumn` を表示する（ぶら下げが有効なら 2 桁分） |
| `cellwidths` | `false` | 曖昧幅の文字を幅 2 で表示する（[後述](#曖昧幅の文字の表示)） |
| `lint` | `true` | 検査を自動で実行する |
| `lint_events` | `{ "BufWritePost", "TextYankPost" }` | 検査を実行するイベント |

有効にしたバッファでは、Neovim 本体の自動改行と競合しないように、次の設定を変更します。

- `textwidth=0`、`wrapmargin=0`
- `formatexpr`：`gq` で jwrap の整形を使う
- 挿入モードの `<CR>`：バッファローカルに割り当てる（補完メニューの表示中は補完の確定として動く）

`:JwrapDisable` で元に戻ります。

### 曖昧幅の文字の表示

jwrap は `○ ※ … ―` などの曖昧幅の文字を幅 2 と数えます。一方、Neovim の既定（`ambiwidth=single`）では幅 1 で表示されるため、これらを含む行では `colorcolumn` の位置と jwrap の判定がずれます。

`ambiwidth=double` にすればずれは解消しますが、`ambiwidth` はグローバルな設定です。Nerd Font のアイコンを使う lualine などが崩れることがあります。

`cellwidths = true` にすると、jwrap が有効なバッファにいる間だけ、`setcellwidths()` を使ってこれらの文字を幅 2 で表示します。バッファを離れると元の設定に戻します。次の文字は対象外なので、ステータスラインや枠線は崩れません。

- 私用領域の文字（U+E000–F8FF ほか。Nerd Font のアイコン）
- 罫線・ブロック要素（U+2500–259F）
- `listchars`、`fillchars`、`showbreak` で使っている文字
- 利用者がすでに `setcellwidths()` で設定している範囲

> [!IMPORTANT]
> 端末（tmux を使う場合は tmux も）が、これらの文字を幅 2 で描画する必要があります。
> 有効にしたら、`○※…` を含む行でカーソル移動や表示がずれないか確認してください。
> ずれる場合は無効のままにしてください。整形の結果は変わりません。

## 設定ファイル（JSON）

`config_file` に JSON ファイルのパスを指定します。CLI では `--config` で指定します。どちらも同じ形式です。
書いた項目だけが既定値を置き換えます。知らない項目名があるとエラーになります。ファイルは自動では読み込みません（決まった置き場所はありません）。

```json
{
  "markers": ["\\([0-9]+\\)", "\\([A-Za-z]\\)", "([0-9]+[.)])(?:[^0-9]|$)", "<[^<>\\s]+>"],
  "line_start_forbidden": "、。，．）」』ー",
  "hangable": "、。，．"
}
```

| 項目 | 内容 |
|---|---|
| `markers` | 項目記号の正規表現の配列（[後述](#項目記号)） |
| `line_start_forbidden` | 行頭禁止の文字 |
| `line_end_forbidden` | 行末禁止の文字 |
| `hangable` | 行末にぶら下げてよい文字 |
| `inseparable` | 2 文字続いたときに分けない文字 |
| `width` | 最大幅 |
| `hang` | `"over"` または `"off"` |
| `ambiwidth` | `1` または `2` |
| `tabstop` | インデント中のタブの幅（既定 8） |

`width`、`hang`、`ambiwidth` は、次の順で決まります（左ほど優先）。

| CLI | Neovim |
|---|---|
| コマンドラインの指定（`--width` など） > 設定ファイル > 既定値 | `:JwrapEnable` の引数（バッファごと） > 設定ファイル > `setup()` のオプション > 既定値 |

Neovim では、設定ファイルは `:JwrapEnable` を実行したとき（`filetypes` による自動の有効化を含む）に読みます。ファイルを書き換えたら、有効なバッファで `:JwrapEnable` を引数なしで実行し直すと読み直します。

### バッファごとの設定（`:JwrapEnable` の引数）

`:JwrapEnable` に `キー=値` の形で引数を付けると、そのバッファだけ設定を変えられます。すべて省略でき、順番も問いません。`<Tab>` で補完できます。

```vim
:JwrapEnable width=72 hang=off
:JwrapEnable config=~/lab/jwrap.json
```

| 引数 | 内容 |
|---|---|
| `width=N` | 1 行の最大幅 |
| `hang=over\|off` | 句読点のぶら下げ |
| `ambiwidth=1\|2` | 曖昧幅の文字の幅 |
| `config=FILE` | 設定ファイル。`setup()` の `config_file` の代わりに使う（2 つのファイルを重ねて読むことはしない） |

- 有効なバッファで実行し直すと、指定したキーの値を更新し、設定ファイルを読み直します。前に指定した値は、上書きしない限り残ります。
- `:JwrapDisable` を実行すると、引数で指定した値は破棄されます。次に `:JwrapEnable` を実行すると、`setup()` と設定ファイルの値で始まります。
- 値はバッファ変数（`vim.b.jwrap_width`、`vim.b.jwrap_hang`、`vim.b.jwrap_ambiwidth`、`vim.b.jwrap_config_file`）に保存されます。`:JwrapEnable` の前にこれらを設定しておく（`FileType` の自動コマンドなど）こともできます。

### 項目記号

`markers` の各要素は、行の本文の先頭（字下げの後ろ）に固定して照合する正規表現です（[Rust の regex の構文](https://docs.rs/regex/latest/regex/#syntax)）。
キャプチャグループ 1 がある場合は、その終わりまでを記号とみなします。記号の後ろの空白は自動で記号に含めます。

既定値（上から順に照合し、最初に一致したものを使います）:

| パターン | 一致する例 |
|---|---|
| `\([0-9]+\)` | `(1)` `(12)` |
| `\([A-Za-z]\)` | `(A)` `(a)` |
| `\((?:ii\|iii\|iv\|vi\|vii\|viii\|ix)\)` | `(ii)` `(iv)` |
| `（[0-9０-９]+）` | `（1）` `（１）` |
| `（[A-Za-zＡ-Ｚａ-ｚ]）` | `（a）` `（Ａ）` |
| `([0-9]+[.)])(?:[^0-9]\|$)` | `1.` `105.` `1)`（`1.5` のような小数は除く） |
| `[0-9０-９]+．` | `１．` |
| `[①-⑳]` | `①` |
| `<[^<>\s]+>` | `<資料>` `<日時>` |
| `【[^】]+】` | `【注】` |
| `No\.[0-9A-Za-z]+-[0-9]+` | `No.12-01` |
| `[・●○■□◆◇▼▽※]` | `・` `※` |
| `([-*+•])(?:[ \t]\|$)` | `- ` `* `（後ろに空白があるもの） |

記号は 3 段まで重ねて認識します（`<資料> No.12-04 本文` など）。

### 禁則文字

既定値:

| 項目 | 文字 |
|---|---|
| `line_start_forbidden` | `、。，．）］｝〕〉》」』】〙〗〟’”｠»ゝゞヽヾ々〻ーぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ‐゠–〜～：；？！％)]},.:;!?%` |
| `line_end_forbidden` | `（［｛〔〈《「『【〘〖〝‘“｟«([{` |
| `hangable` | `、。，．` |
| `inseparable` | `…‥―` |

`・` は箇条書きの記号として使うので、行頭禁止に含めていません。
