# jwrap for VS Code

日本語を含むプレーンテキスト(メールなど)を，表示幅と禁則を考慮して決まった桁数(既定 70)で折り返す拡張機能．
整形の処理は [jwrap](https://github.com/miyake13000/jwrap) と共通．

開発中．現在の機能は次のとおり．

| コマンド | 内容 |
|---|---|
| `jwrap: Format (selection or whole document)` | 選択した行(選択がなければ文書全体)を整形 |
| `jwrap: Lint` | 幅超過と禁則違反を「問題」パネルに表示 |
| `jwrap: Enable in this document` / `jwrap: Disable in this document` | この文書で有効化 / 無効化．有効な文書には最大幅の位置に縦線を表示 |

## 設定

| 設定 | 既定値 | 内容 |
|---|---|---|
| `jwrap.width` | `70` | 1 行の最大幅 |
| `jwrap.hang` | `"over"` | 句読点のぶら下げ(`"off"` で厳密に幅内に収める) |
| `jwrap.ambiwidth` | `2` | 曖昧幅文字(`○ ※ …` など)の幅 |
| `jwrap.configFile` | `""` | 設定ファイル(JSON．CLI の `--config` と共通．`width` などはこちらが優先) |
