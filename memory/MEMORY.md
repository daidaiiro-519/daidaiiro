# 記憶の索引

次のセッションが続きから始めるために必要な事実だけを置く。恒久の決まりは置かない ──
それは、それが適用される Skill のガードレールか knowledge が保持する。

- [基盤を巡るユースケース駆動の探索の経緯](ucdm-sas-foundation-process.md) ── 2026-11-07。ユースケースから不変条件 ・ 担保 ・ 文脈 ・ 集約を導いた道筋と、進め方で分かったこと。`$ref` の承認待ち。ユースケース駆動ドメインモデリングの事例
- [ddd-advisor の回答を図と差分の形式にする](ddd-advisor-figure-format.md) ── 利用者の希望。基盤の作り直しのときに計画する。見本の artifact 2つ
- [Rust 版の現在地](rust-structure-design.md) ── R0〜R12 完了。semantic-agent-schema が Rust 版、Go 版は -go に残す。Codex の MCP も確認済み。残りは agents-skills-creator の呼び方の更新（別セッション）。メモリの係数は必須の 45 だけを基準にする
- [中核の言語の選び方（Go か Rust か）](core-language-choice.md) ── 利用者が Rust で1から作ると決定（メモリ ・ CPU を考えたくないため）。決定前の Go 案は覆った
- [Agent Skills Creator の作り直し](agents-skills-creator-rebuild.md) ── 8ステップの3まで。持ち物（Agent は agent.json だけ ・ assets は静的な資源）とデザインシステムの契約（b5d4f08b）が決まった。次は持ち物のページへ反映し、Skill と Agent の未決を出す。公開のスキーマ6つへの x-prompt は続ける（AI がインターフェースなら x-prompt を必要とする）
- [Agents の抽象の全体像](agents-abstraction.md) ── 全体像は承認済み（契約 ・ 段取り ・ 統合 ・ 境界）。次は製品の定義の見直し案（変更前と変更後）と、承認の主体の判断。他の6ツールの調査と、人だけの判定の穴の実測は完了
- [ユースケース抽象設計モデリングと抽象コーディングのボード](usecase-modeling-coding-board.md) ── 9月のスキーマ駆動のボードと合わせて考える。20回目。Q8 の名前は use-case-driven-modeling ・ coding ・ development で承認。土台の決め直しは use-case-driven-development のボードへ
- [AIワークショップの共同制作](ai-workshop-shared.md) ── 共通方針・制作ガイド・担当別進捗への入口。このセッションは共通導入、別セッションは企画書・オリエンテーション。
- [advisor の判断基準の漏れ](advisor-coverage-gaps.md) ── usecase ・ ddd ・ meta-thinking は原典の全頁から作り直して完了（0115 ・ 0119 ・ 0127）。qa ・ platform も完了（0131 ・ 0134）。design-svg の作り直しは完了（0157〜0160）。advisor-answer は論点4 承認済み。次は ACDR 1（雛形）
- [advisor の作り直し](advisor-rebuild.md) ── usecase ・ ddd ・ qa ・ platform ・ ux の5つとも完了（ux は ACDR 0105 ・ 0106、push 済み）
- [skills-creator を契約中心に作り直すボード](skills-creator-contract-board.md) ── ACDR 0096〜0100 まで承認・コミット済み（未 push）。次は platform ・ ux のブレストと qa の返事待ち3件
- [新しい形へ Skill を移す作業](brainstorming-board-migration.md) ── schema-driven と skills-creator は完成（0165〜0167）。いまはボード brainstorming-board-migration の Q4 承認待ち。残りの順番もここ
- [ユースケース駆動の concrete の宣言のボード](usecase-driven-concrete-board.md) ── 論点1〜5決着、論点6（セマンティックマイグレーション）承認待ち。土台の決め直しの結果で改める
- [ユースケース駆動開発の手法の構成のボード](use-case-driven-development-board.md) ── プロダクトを最上位のドメインに置く構成と、2冊の概念の置き場所。論点1〜3 決着。次は ACDR で2つのボードへ反映
- [具体と抽象の advisor](concrete-abstract-advisor.md) ── meta-thinking-advisor（判断基準65件）を作って承認済み。配線表に2行（0135）
- [Semantic Agent Schema のボード](semantic-contract-core-board.md) ── 土台（Q0 ・ Q8 ・ Q9）を直した。次は論点「目的ごとのセッション」
- [基盤で用意すべきスキーマ](sas-foundation-schemas.md) ── 2026-11-01：計画 版2 は全部済み（b2ae6ad7 ・ dc769345）。残る決め事は意味の手順の量と判定者の扱い
- [ユースケースからドメインモデリングへ](usecase-to-domain-modeling-board.md) ── ガイドのボードとシミュレーション。Q2 回答待ち・Q8 決着。見るのは土台と設計のページの2つ（ACDR 0215）。シミュレーション版4 の承認待ち。語は「要求を書く」「要求文書」（2026-10-31）
- [Agents Workspace](agents-workspace-board.md) ── 依存を外した入れ物。エージェントがワークフローの定義になる版6 を公開、感想待ち（2026-11-01）
- [SAS のセッション管理を軽くする意見](sas-light-sessions-opinion.md) ── Agents Workspace の話から出た、SAS のセッションへの1つの意見（未承認）。表3つ・-p のやり直しは新しく起動・DB は git-common-dir（2026-10-31）
- [理由を記録する（W15）](sas-reasons-w15.md) — 書いた値・判定した値の理由。承認のページ Pps7rwUyxB38K1p9zmKaaJ の承認待ち
