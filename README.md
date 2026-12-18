# jwrap

- 日本語を含むプレーンテキスト(メールなど)を，**表示幅**と**禁則**を考慮して決まった桁数(既定 70)で折り返すツール
- コマンドライン(`jwrap` コマンド)とエディタ用プラグインで利用可能
- エディタでは書いている最中に自動で折り返し，改行や削除にも追従可能
- 対応エディタ
    1. Neovim
    2. ~~VSCode~~ (将来対応)

```
(2) 受付開始の直後に予約画面の表示が遅くなる問題の調査
                                                 (資料No.12-02) [鈴木]
  (A) 受付開始の直後に，予約画面の表示に10秒以上かかるという報告が利用
      者から寄せられた．
    (a) アクセスログを確認したところ，受付開始から1分間のリクエスト数
        は通常時のおよそ40倍であった．
```

## 特徴

1. **表示幅を考慮**: 全角を 2，半角を 1 として計算
2. **禁則処理**: 句読点は行末にぶら下げ，`）」` や小書き仮名 `っゃ`，長音 `ー` などは行頭に来ないよう調整 (追い出し)
3. **英単語・URL を考慮**: 英単語は空白でのみ改行．長い URL は 1 行にまとめる．
4. **項目記号に合わせて字下げ**: `(1)` `(A)` `(a)` `1.` `<資料>` などの後ろに 2 行目以降を揃える (対応記号は調整可能)
5. **編集に追従**: 入力・削除・改行に合わせて，規定幅になるよう自動で詰め直し
6. **右寄せ**: `(資料No.1)` のような右寄せした注記は，本文を編集しても右端に固定
7. **検査**: 幅超過や禁則違反を報告 (Neovim では Diagnostic として表示)

整形規則は [docs/formatting-rules.md](https://github.com/miyake13000/jwrap/blob/main/docs/formatting-rules.md) を参照

## CLI の使用方法

### インストール

```sh
cargo install jwrap
# OR,
cargo binstall jwrap # (要 cargo-binstall)
# OR, ビルド済みバイナリ (Linux．ARM は x86_64 を aarch64 に置き換え)
wget https://github.com/miyake13000/jwrap/releases/latest/download/jwrap-x86_64-unknown-linux-musl.tar.gz
tar xzf jwrap-x86_64-unknown-linux-musl.tar.gz  # 展開した jwrap を PATH の通った場所へ配置
```

### 使い方

```sh
jwrap format draft.txt                   # 整形
jwrap lint formatted.txt                 # 検査
jwrap align --line 1 --col 17 notes.txt  # 右寄せ
```
- 入力: ファイル，指定なしの場合標準入力
- 出力: 標準出力

#### `format`: 入力文書を整形して表示
```bash
$ cat draft.txt
(1) 予約画面の表示が遅い問題
  (A) 受付開始の直後に，予約画面の表示に10秒以上かかるという報告が利用者から寄せられた．
$ jwrap format draft.txt
(1) 予約画面の表示が遅い問題
  (A) 受付開始の直後に，予約画面の表示に10秒以上かかるという報告が利用
      者から寄せられた．
```

- その他の使い方
```sh
jwrap format draft.txt > formatted.txt   # 全体を整形
jwrap format --range 10:25 draft.txt     # 10〜25 行目だけを整形
xsel -bo | jwrap format | xsel -bi       # クリップボードの文章を整形
```

#### `lint`: 問題のある位置を報告

```bash
$ jwrap lint draft.txt
draft.txt:2:40: [width] line is 88 columns wide, over the limit of 70
```
- エラーがある場合，ExitCode=1


#### `align`: 指定した位置から行末まで右寄せ

```
$ cat notes.txt
(1) 予約画面の表示が遅い問題 (資料No.1) [鈴木]
$ jwrap align --line 1 --col 17 notes.txt
(1) 予約画面の表示が遅い問題                         (資料No.1) [鈴木]
```

#### 主なオプション

| オプション | 内容 |
|---|---|
| `--width N` | 1 行の最大幅(既定 70) |
| `--hang over\|off` | 句読点を行末にぶら下げるか(既定 `over`．`off` で厳密に幅内に収める) |
| `--config FILE` | 項目記号や禁則文字を変える設定ファイル(JSON) |


- 詳細: [docs/cli.md](https://github.com/miyake13000/jwrap/blob/main/docs/cli.md)
- 設定ファイル: [docs/configuration.md](https://github.com/miyake13000/jwrap/blob/main/docs/configuration.md#設定ファイルjson)


## Neovim での使用方法

### 必要ツール

- Neovim 0.10 以上
- `cargo`：バックエンド (`jwrap-nvim`) のビルドに使用

### インストール

#### lazy.nvim

```lua
{
  "miyake13000/jwrap",
  build = "cargo build --release -p jwrap-nvim",
  opts = {},
}
```


#### その他のプラグインマネージャー

- プラグインマネージャか手動で `cargo build --release -p jwrap-nvim` を実行
- `init.lua`に以下を追記
```lua
require("jwrap").setup({})
```

### 使い方

- 整形したいバッファで `:JwrapEnable` を実行することで自動整形が有効化
- `init.lua` もしくは設定ファイル(`config`指定)から設定を読込
    - 有効化の際に一時的な上書き可能 (例: `:JwrapEnable width=72 hang=off`)
- 特定のファイルタイプで自動起動 (デフォルト無効)
    - `filetypes` を設定(例: `filetypes = { "text" }`)．

> [!TIP]
> Neovim 特有の挙動
> - 最大幅の位置に `colorcolumn` を表示
> - 現在のカーソル行以降のみ整形
>   - 70文字未満で改行しても維持 (ただし，その行より前を再変更すると改行が整形によって消される)
> - もし整形対象にしたくない文章がある場合，一通り記述後に，整形範囲を選んで `:'<,'>JwrapFormat` で整形するのを推奨


| コマンド | 内容 |
|---|---|
| `:JwrapEnable` / `:JwrapDisable` | このバッファで折り返しを有効化 / 無効化 |
| `:JwrapFormat` | バッファ全体を整形．Visualによる範囲指定可能 |
| `:JwrapAlign` | カーソルから行末まで(範囲を選択していればその文字列)を右寄せ |
| `:JwrapLint` | 幅超過と禁則違反を検査する |
| `:JwrapReflow` | カーソルの行から段落の終わりまでを整形 |


`:JwrapEnable` の引数 (設定を上書き，そのバッファのみに適用)

| 引数 | 内容 |
|---|---|
| `width=N` | 1 行の最大幅 |
| `hang=over\|off` | 句読点のぶら下げ |
| `ambiwidth=1\|2` | 曖昧幅文字の幅 |
| `config=FILE` | 設定ファイル |



### 設定

`setup()`のオプション

```lua
require("jwrap").setup({            -- Lazy の場合，opts = {} 内に記述
  width = 70,                       -- 1 行の最大幅
  hang = "over",                    -- 句読点のぶら下げ（"off" で厳密に幅内に収める）
  filetypes = {},                   -- 自動で有効にするファイルタイプ（例: { "mail" }）
  auto_wrap = true,                 -- 挿入モードの編集に追従
  auto_reflow_normal = true,        -- ノーマルモードの編集に追従
  colorcolumn = true,               -- 最大幅の位置を表示
  cellwidths = false,               -- 曖昧幅文字 (○ ※ … など) を幅 2 で表示
  config_file = nil,                -- 設定ファイルパス (CLI の --config と共通，width 等が競合するとこちらで上書き)
})
```

詳細: [docs/configuration.md](https://github.com/miyake13000/jwrap/blob/main/docs/configuration.md)

Neovim 内では `:help jwrap` でコマンド・オプションを参照可能

## 設定ファイル

CLI (`--config`) と Neovim (`config_file`，`:JwrapEnable config=`) で共通の JSON ファイル．
以下は全項目を既定値で記述した例．書いた項目のみ既定値を置き換えるため，変更したい項目だけの記述で十分．

```json
{
  "width": 70,
  "hang": "over",
  "ambiwidth": 2,
  "tabstop": 8,
  "markers": [
    "\\([0-9]+\\)",
    "\\([A-Za-z]\\)",
    "\\((?:ii|iii|iv|vi|vii|viii|ix)\\)",
    "（[0-9０-９]+）",
    "（[A-Za-zＡ-Ｚａ-ｚ]）",
    "([0-9]+[.)])(?:[^0-9]|$)",
    "[0-9０-９]+．",
    "[①-⑳]",
    "<[^<>\\s]+>",
    "【[^】]+】",
    "No\\.[0-9A-Za-z]+-[0-9]+",
    "[・●○■□◆◇▼▽※]",
    "([-*+•])(?:[ \\t]|$)"
  ],
  "line_start_forbidden": "、。，．）］｝〕〉》」』】〙〗〟’”｠»ゝゞヽヾ々〻ーぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ‐゠–〜～：；？！％)]},.:;!?%",
  "line_end_forbidden": "（［｛〔〈《「『【〘〖〝‘“｟«([{",
  "hangable": "、。，．",
  "inseparable": "…‥―"
}
```

| 項目 | 内容 |
|---|---|
| `width` | 1 行の最大幅 |
| `hang` | 句読点のぶら下げ(`"over"` または `"off"`) |
| `ambiwidth` | 曖昧幅文字(`○ ※ …` など)の幅(`1` または `2`) |
| `tabstop` | インデント中のタブの幅 |
| `markers` | 項目記号の正規表現．2 行目以降をこの後ろに揃える |
| `line_start_forbidden` | 行頭禁止の文字 |
| `line_end_forbidden` | 行末禁止の文字 |
| `hangable` | 行末にぶら下げてよい文字 |
| `inseparable` | 2 文字続いたときに分けない文字 |

詳細: [docs/configuration.md](https://github.com/miyake13000/jwrap/blob/main/docs/configuration.md#設定ファイルjson)

## ドキュメント

- [整形の規則](https://github.com/miyake13000/jwrap/blob/main/docs/formatting-rules.md)
- [設定](https://github.com/miyake13000/jwrap/blob/main/docs/configuration.md)
- [CLI リファレンス](https://github.com/miyake13000/jwrap/blob/main/docs/cli.md)
- [エディタとの連携](https://github.com/miyake13000/jwrap/blob/main/docs/editor-integration.md)
- [開発ガイド](https://github.com/miyake13000/jwrap/blob/main/docs/development.md)
- [要件定義](https://github.com/miyake13000/jwrap/blob/main/docs/requirements.md)

## ライセンス

MIT
