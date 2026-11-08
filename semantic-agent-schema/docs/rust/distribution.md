# 配布の設計と現在地

2026-11-08 時点。semantic-agent-schema を、他の利用者が導入してセットアップまで終えられるようにする設計と、できていること ・ まだのことをまとめる。

## 決めたこと

| 項目 | 決めたこと |
|---|---|
| ソースの置き場 | `daidaiiro-519/daidaiiro`（非公開）。ここで開発を続ける |
| 配布の置き場 | `daidaiiro-519/agents-skills`（公開）。第一弾が semantic-agent-schema。実行ファイルだけを載せ、ソースは置かない |
| 配るもの | OS ごとのアーカイブ 3 つ（Linux x86_64 静的 ・ macOS universal2 ・ Windows x86_64）と `SHA256SUMS`。どれも CLI と MCP の 2 つの実行ファイルを含む |
| 導入 | `install.sh`（Linux ・ macOS）と `install.ps1`（Windows）。SHA256 を照合し、一致しなければ中止する |
| 登録 | `claude` ・ `codex` があれば `mcp add` で登録する。登録済みなら変更しない。Codex の承認の設定（`default_tools_approval_mode = "approve"`）は、表示するだけで書き換えない |
| タグ | `semantic-agent-schema-v<版>` |
| 版の確認 | CLI と MCP の `--version`（`{"event":"version",...}` を 1 行返す） |
| 公開の手順 | 手元の `semantic-agent-schema/scripts/release.sh <版>`。CI にトークンを持たせない |
| ビルド | シンボルを除き、ビルド環境のパスを置き換える |

## 公開の手順

1. `semantic-agent-schema/Cargo.toml` の版を上げる。
2. タグ `semantic-agent-schema-v<版>` を push する。
3. CI の `release` ジョブが、タグの版と `Cargo.toml` の版を照合し、3 OS のアーカイブと `SHA256SUMS` を作って、成果物 `release-files` に残す。
4. 手元で `semantic-agent-schema/scripts/release.sh <版>` を実行する。成果物を取り、照合し、`agents-skills` の Releases に載せる。同じ版がすでにあれば止まる。

## 確かめたこと

| 確かめたこと | 方法 |
|---|---|
| 製品が動く | シナリオ 83 件を含む全テスト。Claude Code と Codex から、作成 → 検証 → 判定まで |
| 導入スクリプト（Linux） | 手元の偽のリリースで、導入 ・ SHA256 の改ざんの検出 ・ Claude Code と Codex への登録 ・ 再実行 |
| 3 OS のビルドと試験 | CI（check ・ binary ・ budget） |

## まだのこと

| まだのこと | 備考 |
|---|---|
| タグを push したときの CI の `release` ジョブ | 本物のタグで未確認 |
| `release.sh` | 本物の成果物で未確認 |
| `install.ps1` | Windows で未確認 |
| GitHub 上の本物のリリースからの導入 | 未確認 |
| `agents-skills/LICENSE` の確定 | いまは下書き。`Cargo.toml` の license は MIT のままで、配布の方針と食い違う |
| CI の費用を絞る | 案：macOS と Windows の CI を、リリースのタグのときだけにする |

## 試しのリリース

最初は 1.0.0 でなく、`v0.1.0` のような試しの版で 1 度通す。`agents-skills` に試しのリリースが残るので、確認のあとで消す。

## 費用

非公開のリポジトリの CI は、無料枠（GitHub Free は月 $12）を超えると課金される。1 回の実行（3 OS）は約 32 分、約 $0.85 で、大半は macOS が占める。リポジトリが公開だった間の実行は無料だった。

## この設計に含めないもの

- `agents-skills-creator` の呼び方の更新。別のセッションで行う。
- Go 版（`semantic-agent-schema-go/`）の配布。配らない。
