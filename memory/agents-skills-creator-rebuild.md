---
name: agents-skills-creator-rebuild
description: Agent Skills Creator の作り直し（ユースケース駆動ドメインモデリングの8ステップ）の現在地。ステップ3の途中で、Skill と Agent の持ち物とデザインシステムの構成を詰めている
metadata:
  node_type: memory
  type: project
---

2026-11-07 時点の現在地。

**いまどこに居るか**
- 作業の場所：`agents-skills-creator/`（本質 `docs/essence/essence.json`、進み具合 `docs/progress.json`）。ステップ1・2は完了、ステップ3（ユースケースの探索）は承認待ち。
- Skill と Agent のスキーマと持ち物の下書き：`agents-skills-creator/schemas/` と `examples/`（未コミット）。作業用の試作は scratchpad の `asc5/`（持ち物のページは artifact `4yS3BXqAJ5mUpyyM5JD88c`）。
- 決まった形（利用者が確認済み）
  - Agent は `agent.json` だけで持ち物を持たない。
  - Skill の `references/` は AI が読む文書（JSON のまま置く。型は `references/schemas/`）、`assets/` は静的な資源（テンプレート ・ 画像 ・ データ ・ スキーマ。出力の形は `assets/schemas/`）。
  - 描画するのは `SKILL.md` と Agent の定義（md か toml）だけ。ほかは元データをそのまま置く。
- デザインシステム：Semantic Agent Schema の契約を変えて正本に入れた（コミット b5d4f08b。K166〜K169）。内容は、トークンを `.tokens.json` のファイルにする ・ `name` と `contrast` を足す ・ カタログは Semantic Agent Schema が持つ ・ `template-language.json` を消す。

**次にすること**
1. 持ち物のページに、デザインシステムの構成（`design-system.json` ・ `design.tokens.json` ・ `templates/`）を反映する。
2. Skill と Agent のスキーマで、利用者に決めてもらう点を出す：入力と出力の型を任意にするか（おすすめは任意）／ Agent の `permissionMode` に `bypassPermissions` を残すか／ 人が判断する品質ゲートがあるか／ 足りない項目（title ・ 補足の節 ・ 出典）。
3. ステップ3の承認 → スキーマと例をコミット → 進み具合のページを更新 → ステップ4（状態遷移と業務ルール）へ。

**止めた作業（再開しない見込み）**
- 公開のスキーマ6つ（arguments ・ event ・ dialect ・ patch ・ judgment-response ・ search-response）に x-prompt を付ける作業は、私が広げたもので、止めた。写しは scratchpad の `sas-xp/`（正本には入れていない）。利用者の説明では、x-prompt を必要とするのは、Abstract から Concrete のスキーマを作る AI が従う先として、公開する x- 項目に付ける場合である。この6つはその対象でない見込みで、確かめてから最終の扱いを決める。

**未決のまま持ち越すこと**
- Abstract をコマンドの入出力のスキーマにも当てるかは、本質に書かれていない。扱うなら、アドバイザーと反証を通して決める。
