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

**残っている作業**
1. `agents-skills-creator` のアダプターが古い CLI の形（`create --concrete --semantic` ・ `update --semantic --task` ・ `validate <skill.json>` ・ `log --operation`）で呼んでいる。新しい CLI か MCP に直す（別の作業）。
2. Codex の実機で MCP の呼び出しを確かめる（承認の設定を利用者が入れる必要がある）。
3. メモリの係数は 34.4（努力目標 30。必須の 45 は満たす）。案 A（要素ごとの評価）で約 33.5。
4. ほかの workflow（schema-driven.yml など）が `macos-14` のまま。失敗するなら `macos-15` に直す。
