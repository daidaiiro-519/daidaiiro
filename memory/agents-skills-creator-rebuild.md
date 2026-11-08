---
name: agents-skills-creator-rebuild
description: Agent Skills Creator の作り直し（ユースケース駆動ドメインモデリングの8ステップ）の現在地。ステップ3の途中で、Skill と Agent の持ち物とデザインシステムの構成を詰めている
metadata:
  node_type: memory
  type: project
---

**2026-11-08：`agents-skills-creator/` のディレクトリは古いので、使わない・触らない（利用者の指示）。新しい作業の場所は未確認。**

以下は、そのディレクトリでの 2026-11-07 時点の記録（古い）。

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

**公開のスキーマ6つへの x-prompt（続ける）**
- 対象は arguments ・ event ・ dialect ・ patch ・ judgment-response ・ search-response。写しは scratchpad の `sas-xp/`（正本には入れていない）。
- 利用者の基準：AI がインターフェースになるなら x-prompt を必要とする。AI がコマンドの内容を作る（arguments ・ patch ・ response）なら、書く先の意味を読めないと作れない。AI が出力を見て判断する（event）なら、読み方を書いておく。
- 写しでは x-prompt を付け終え、試験は通っている。dialect は AI が書くか読むかをまだ確かめていない。

**未決のまま持ち越すこと**
- 6つを Abstract で検証すると、`$schema` 必須と `$ref` 禁止の違反が残る（arguments 4 ・ event 5 ・ dialect 5 ・ patch 1 ・ judgment-response 3 ・ search-response 2）。直すとインスタンスの形が変わる（event に `$schema` が増える、patch が配列でなくなる）。x-prompt が揃っていることを、形を変えずにどう機械で守るかは未決。アドバイザーと反証を通して決める。
- 写しの JSON が indent 2 に整形し直されている。もとのインデントに戻す。
