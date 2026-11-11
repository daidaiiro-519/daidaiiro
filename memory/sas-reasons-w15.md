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
- 承認のページ：Artifact Pps7rwUyxB38K1p9zmKaaJ（version 5。元は scratchpad の reason-design/page/ の template.html と build.py）。中身：冒頭に体験の流れ（AI ・ レビューする人 ・ x-prompt を保守する人）、op ごとの reason 必須、create は reason 1つで全位置を add、（actor は 11-11 に外した）、resolves は基盤が導く、documents 表、judgments.model を消す。コマンドは describe ・ create ・ update ・ validate ・ judge ・ render ・ history の7つ（CLI と MCP で同じ名前）。依頼専用のコマンドは無くし、依頼は前の出力の next で返す。search と UC7 は外す。読むための専用コマンドは作らず、判定の依頼と直す依頼に対象と関連する欄の値を添える。ユースケースの書き換え、10節、本質 P3 から承認と検索を外す。
- 次：承認を待つ → 本質 P3 → 抽象・具体モデリング → 公開する言葉・DB・CLI/MCP の実装とシナリオ試験。
- LT デッキの 14 枚目は「違反を直した変更なら理由をたどれる」に絞ったまま。実装後に差し替える。
- x-prompt の書き方（本質 W16、コミット 748a1458）：承認のページ Artifact XxAWPGD4XmfdAkq2HGDkp1（元は scratchpad の xprompt-quality/page/ の head.part と body.part）。A：Abstract の rule を直す（ルートの目的、why の check、境目の例、good と bad に minItems 1）。B：依頼に目的と値を入れ、理由を先に書かせる。C：改善案は Concrete を Abstract で判定した violated の judgment として残し、update で直す。新しいコマンドは作らない。流れを閉じるため、judge が判定済みの組も受け付けるようにする。理由の記録のページ（Pps7rwUyxB38K1p9zmKaaJ）と合わせて承認待ち。
- x-prompt の項目定義（承認のページ XxAWPGD4XmfdAkq2HGDkp1 version 4）：x-prompt は { meaning, rules }、rule は { id, rule, why, related_fields, good, bad }。when と check は外す。related_fields には相対 JSON Pointer も使える。good と bad はそれぞれ1件以上。例に説明（note）は足さない（実測：scratchpad の xprompt-quality/probe2）。
- 2026-11-10 夜：両ページ（version 7）を最新の実装（357d28b5、バイナリ 11-10）と docs/rust の承認（approve-markdown-prompt ・ approve-output ・ approve-mcp）に照らして直した。依頼の形は approve-output のまま（Markdown の text を直下に置く）。どちらのページも、冒頭に「変える決定 ・ 変えない決定」の表を置いた。検証の記録は scratchpad の audit/result.md ・ result2.md にある。
- 2026-11-11 現在地（ユースケース駆動ドメインモデリング、Skill usecase-driven-modeling）：段1〜6 を承認 ・ 適用済み。段1〜5 は抽象モデリング（08c55bef ・ 740ab32b ・ c33e2008 ・ c3eabc0d ・ 8db5f0cc）、段6 は DESIGN-MODELING.md（f1c6bac8。承認のページ Artifact RcEgWtXUDadP4rSwg6HxTA）。本質 W17（review も責務、ee382fe1）。コマンドは9つ（describe ・ create ・ update ・ validate ・ judge ・ render ・ history ・ improve ・ review）。actor は持たない。
- 段7 適用済み（91a9a6e9。承認のページ Artifact KQLGis5LhpJ7JgmQdKR6mo）：集約は「ドキュメント」と「操作」（「検証」から改名）。change は op ごとに出し理由を付ける。判定の無い組は組の並び。記録の表は contents。
- 段8 適用済み（18165ba1。Artifact LdG8MJrnLrkYsh2bUS5wD1）。実装計画とテストの計画は承認済み（Artifact 2REiKFwKg1aw6Xve4Depto、9ステップ。qa-advisor の回答は scratchpad の test-plan-answer.json）。AI の試走の合格は「3回 × 2つの AI ツールで、どの回も violated ・ not-judged が0、人の介入0」。
- 2026-11-11 現在地：ステップ1〜8 をコミット済み（f4b4c1d1 ・ eb0bf5e1 ・ e9dbc24e ・ eac9bb97 ・ 2a4ac903 ・ 8971f53f ・ 95050640）。コマンドは9つ、試験 748 件、シナリオ 119 件。improve は依頼があったときに打つ（302417fb で抽象モデリングも直した）。Concrete の review は製品の JSON の表示で描く。
- 2026-11-11 ステップ9 の途中：AI の試走を済ませた（Claude Code 3/3、Codex は既定のサンドボックスでシェルから .git に書けず 0/3）。記録の置き場所は .git の下のまま、AI の入口を MCP のツールにした（d7fad874。--help の instruction、書けないときの instruction、render の CLI と MCP の突き合わせ試験。試験 751 件）。MCP を登録した Codex は中立の依頼で 3/3。承認のページ Artifact WSK3VCFNVoJgBcBmV8zFVE。DESIGN-MODELING.md の「8 保存」に入口の行を足した（未コミット）。
- 2026-11-11 ステップ9 を終えた：docs/rust の domain-model.html ・ structure.html と DESIGN-MODELING.md をいまの形にした（c0ade82d）。main を push 済み。リリース（release.sh）と配布リポジトリの README の直しは、利用者が「しなくていい」とした。W15 ・ W16 の作業は完了。
