---
name: rust-structure-design
description: 基盤（Semantic Agent Schema）の Rust 版の現在地。2026-11-08 に R0〜R12 が完了し、semantic-agent-schema が Rust 版になった。残りの作業だけを書く
metadata:
  node_type: memory
  type: project
---

2026-11-08。Rust 版の作り直しが完了した（計画のステップ R0〜R12、進捗 14/14）。`semantic-agent-schema/` が Rust 版で、Go 版は `semantic-agent-schema-go/` に残している。CI は 3 OS（check ・ binary ・ budget）で通っている。

**置き場所**
- 構成：crate は domain ・ application ・ adapters ・ mcp の4つ。実行ファイルは semantic-agent-schema（CLI）と semantic-agent-schema-mcp。
- 設計の記録の HTML：`semantic-agent-schema/docs/rust/`（README.md が一覧）。Go 版の docs（essence ・ abstract-modeling ・ concrete-modeling ・ design-modeling）は `semantic-agent-schema/docs/` に移した。
- workflow は `.github/workflows/semantic-agent-schema.yml`。
- 規則：`DESIGN-MODELING.md`（ドメインモデル）・ `CODING.md` / `coding-rules.json`（20件）。

**Codex での確認（2026-11-08 済み）**
- Codex 0.166.0 で、MCP の create → validate → 判定 → `judged`（verified）まで完走した。本文は改行つきで届いた。
- MCP ツールは、承認が必要になる。`approval_policy=never` だけでは `MCP tool call requires approval` で拒否される。サーバーごとに `mcp_servers.<名前>.default_tools_approval_mode = "approve"` を設定すると通る。
- 設定は ~/.codex/config.toml にはまだ入れていない（確認は `-c` の上書きだけで行った）。

**配布（2026-11-08 に進行中）**
- ソースのリポジトリ daidaiiro-519/daidaiiro は非公開にした。配布は、公開リポジトリ daidaiiro-519/agents-skills（第一弾が semantic-agent-schema。導入スクリプト ・ README ・ LICENSE の下書き）の Releases に、実行ファイルだけを載せる。
- まとめ：semantic-agent-schema/docs/rust/distribution.md。公開の手順：Cargo.toml の版を上げ、タグ `semantic-agent-schema-v<版>` を push → CI の release ジョブが 3 OS のアーカイブと SHA256SUMS を作って成果物（release-files）に残す（タグの版と Cargo.toml の版が違えば止まる）→ 手元で `semantic-agent-schema/scripts/release.sh <版>` を実行して、agents-skills の Releases に載せる。トークンは使わない（利用者の判断）。
- 未了：(1) LICENSE の確定（いまは下書き）。Cargo.toml の license は MIT のまま（非公開の配布と食い違う）。(2) Cargo.toml の版を 1.0.0 にして、タグ semantic-agent-schema-v1.0.0 を push し、release.sh で公開し、実際の導入を確かめる。
- 手元で、偽のリリースを使った install.sh の確認は済み（導入 ・ 改ざんの検出 ・ Claude Code と Codex への登録 ・ 再実行）。install.ps1 は Windows で未確認。
- 非公開にしたので、既存の brainstorming ・ skills-creator の Releases は外から取れない。GitHub Actions の分（macOS は 10 倍、Windows は 2 倍）の消費に注意する。

**残っている作業**
1. `agents-skills-creator` の呼び方の更新は、別のセッションで行う（利用者の判断）。

**メモリの係数（2026-11-08 に決着）**
- いまは 34.4。基準は必須の 45 だけで、努力目標 30 は取り下げた。本当に困る大きさの文書が出たら、案 A（要素ごとの評価。約 33.5）を採る。
