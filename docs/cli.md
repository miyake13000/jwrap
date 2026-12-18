# CLI リファレンス

`jwrap` コマンドは、文書をファイルまたは標準入力から読み、結果を標準出力に書きます。

```sh
cargo install jwrap
```

```sh
jwrap format [オプション] [ファイル]
jwrap lint   [オプション] [ファイル]
jwrap align  --line N --col C [オプション] [ファイル]
```

ファイルを省略するか `-` を指定すると、標準入力から読みます。
`jwrap --help` や `jwrap format --help` で、コマンドごとのヘルプを表示できます（ヘルプとエラーメッセージは英語です）。

## 例

```sh
jwrap format draft.txt > formatted.txt       # 全体を整形する
jwrap format --range 10:25 < draft.txt       # 10〜25 行目だけを整形する
jwrap format --width 72 --hang off a.txt     # 幅 72、ぶら下げなし
jwrap lint formatted.txt                     # 検査する（問題があれば終了コード 1）
jwrap align --line 3 --col 25 draft.txt      # 3 行目の 25 文字目から行末までを右寄せする
```

## コマンド

| コマンド | 内容 | 必要なオプション |
|---|---|---|
| `format` | 段落をすべて整形する。`--range` で範囲を限定できる | なし |
| `lint` | 幅超過と禁則違反を報告する。問題があれば終了コード 1 | なし |
| `align` | `--line` の行の `--col` から行末までを右寄せする | `--line`、`--col` |

## オプション

| オプション | 内容 |
|---|---|
| `--width N` | 最大幅（既定 70） |
| `--hang over\|off` | 句読点の行末のぶら下げ（既定 `over`） |
| `--ambiwidth 1\|2` | 曖昧幅の文字の幅（既定 2） |
| `--config FILE` | 設定ファイル（JSON。[configuration.md](configuration.md#設定ファイルjson)）。コマンドラインの指定が優先される |
| `--range A:B` | `format` の対象行（1 始まり、B を含む） |
| `--line N` | `align` の対象の行（1 始まり） |
| `--col C` | `align` で右寄せする部分の始まり（1 始まりの文字位置） |
| `-h`、`--help` | ヘルプを表示する |
| `-V`、`--version` | バージョンを表示する |

## 出力

`format` と `align` は、処理後の文書全体を出力します。改行は LF に揃え、末尾の改行の有無は入力に合わせます。

`lint` は、問題ごとに次の形式で 1 行ずつ出力します。行と列はどちらも 1 始まりで、列は文字単位です（`align` の `--col` と同じ数え方です）。

```
formatted.txt:12:1: [line-start] "。" must not begin a line
```

| コード | 内容 |
|---|---|
| `width` | 規定幅の超過（ぶら下げた句読点は除く） |
| `line-start` | 行頭禁則の違反 |
| `line-end` | 行末禁則の違反 |

## 終了コード

| コード | 意味 |
|---|---|
| 0 | 成功 |
| 1 | `lint` で問題が見つかった |
| 2 | 引数・入力・設定ファイルの誤り |
