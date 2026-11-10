---
name: sas-reasons-w15
description: Semantic Agent Schema に「書いた値・判定した値の理由」（本質 W15）を入れる作業の現在地
metadata:
  type: project
---

2026-11-10 の現在地。

- 発端：LT デッキ（Artifact VhVq7DZRjCp6hrtnKpihY1）を作る中で、update に変更理由の欄が無いと分かった。以前の版（archives、コミット f11b9128）には `--reason` があったが、作り直しで抜けた。
- 本質 W15 を essence.json に追加済み（コミット 98fc549b）。
- 利用者の決定：承認するかどうか・承認の状態は基盤が持たない。基盤が持つのは承認の判断に使えるデータ（何が変わったか・なぜ・どの rule で何を見てなぜそう判定したか）。
- 承認のページ：Artifact Pps7rwUyxB38K1p9zmKaaJ（元は scratchpad の reason-design/page/）。中身：op ごとの reason 必須、create は reason 1つで全位置を add、actor（ai・human）、resolves は基盤が導く、documents 表、judgments.model を消す、log --operation <番号> と --location、コマンドを prompt X ／ X（judge・search-matches）に統一。ユースケース 31 行の書き換え、10節、本質 P3 から承認を外す。
- 次：承認を待つ → 本質 P3 → 抽象・具体モデリング → 公開する言葉・DB・CLI/MCP の実装とシナリオ試験。
- LT デッキの 14 枚目は「違反を直した変更なら理由をたどれる」に絞ったまま。実装後に差し替える。
