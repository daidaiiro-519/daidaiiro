---
name: agents-abstraction
description: Agents（Agent Skills Creator が作る Agent）の抽象の全体像を決める作業の現在地。全体像は承認済み。次は、製品の定義の見直しと、承認の主体の判断
metadata:
  node_type: memory
  type: project
---

2026-11-08 時点の現在地。作業用の下書き（scratchpad の `asc/` ・ `run2/` 〜 `run5/` ・ `intake/` ・ `abs1/` ・ `abs2/` ・ `res/`）はセッションが終わると消える。残るのは下の Artifact だけ。

**いまどこに居るか**
- 全体像（承認済み）：Agent ＝ 目的の単位。外へ契約を約束し、内に段取り（型：連鎖 ・ 振り分け ・ 並列）と統合を持ち、境界で人の決定を守る。Skill は能力の単位で、Agent が呼ぶ。実行（セッション ・ サブエージェント ・ ツール）は製品の外の環境で、定義への制約になる。https://claude.ai/artifact/5oCwSUN9Fp6HyBYfndYcCU
- 承認済みの方針：Agent の中身は4つ（契約 ・ 段取り ・ 統合 ・ 境界）／全体の構造は「定義の状態 × 担い手」／承認は「定義の承認」と「成果物の承認」の2つに名前を分ける。構造の詳細と不変条件（強制済みか規約か）：https://claude.ai/artifact/1gJVq5JLvGW7iVEri5Sb9g
- 実測で分かったこと
  - 「承認と取り下げは人だけ」の判定は、表の4ツールの環境変数だけを見る。環境変数を消すと通る。この AI のセッションは端末が無い。https://claude.ai/artifact/32ZLz2vptUm4YkZVHQ9yJk
  - 同じ依頼を、変更前の Agent（test-policy）と変更後の Agent（test-support）に動かすと、変更前は相談にも方針書と承認待ちが出て、依頼に合わない欄を形だけ埋めた。https://claude.ai/artifact/4Xf5MtoZ5FNAgQNDWeUnLM
- 他のコーディングエージェント6つ（Codex ・ Copilot ・ Cursor ・ Gemini CLI ・ Kiro ・ OpenCode）の公式文書の調査：https://claude.ai/artifact/B8Eu3uk6czkfwsSGZiD9p3 。要点：承認の確認をコマンド指定で取れるのは5ツール／環境変数で AI を見分ける方式は公式に書かれているのが Gemini CLI だけ（製品の表の Codex ・ Copilot ・ Kiro の変数は確認できず、表に無い Gemini CLI ・ Cursor ・ OpenCode は人として通る）／定義の形は Markdown ・ TOML ・ JSON でばらばらで、共通の核は description と本文／Skill は `.agents/skills` がほぼ共通。取得は要約を通した文字列で、原典との照合はしていない。
- 複数ツールの契約の構造（正本 ・ ツールのプロファイル〔事実と写像〕・ 変換の規則1つ。判断基準と反証役にかけて、5つから3つに直した）：https://claude.ai/artifact/VHiXVddj9GNkY4dDetyRrt 。製品への段階：1 AGENT.md と codex.toml に入力と出力・例を描画する → 2 描画物と正本の一致の検査 → 3 プロファイルをデータで持つ → 4 3つ目のツール。利用者の判断は、まだ無い。
- 定義と描画のプレビュー（JSON ・ 描画 ・ スキーマの連動。Agent の入力・出力・例は AGENT.md に出ない）：https://claude.ai/artifact/HKFaPC1qgnUArwWoi8rivZ
- 製品の Agent 定義の読み方と、定義の側の分かりにくい所7つ：https://claude.ai/artifact/5vJv6Qjzrv1K9XEJFURwkB
- 体験のページ（Creator の体験を、具体 → 抽象 → 具体で見せる）：https://claude.ai/artifact/FqFF1yum64jvp59MLE8Tn2
- 例の Agent test-support と Skill test-policy-writing は、scratchpad の `run2/` にだけある（リポジトリには入れていない）。

**次にすること**
0. 複数ツールの契約の構造について、利用者の判断を受ける（構造3つ ・ プロファイルの分け方 ・ 段階1から進めるか）。
1. 製品の Agent 定義の見直し案を、変更前と変更後の完成イメージで出す（用語を責務 ・ 例外ケース ・ ガードレール ・ 不変条件 ・ 統合にそろえる／承認の2つの名前／統合の置き場所を1つに／振り分けの条件を構造にする／足りない欄：分岐の条件の構造化 ・ 当てにする度合い ・ 見せる文脈 ・ 再試行の上限 ・ 承認後の再開 ・ 食い違いと範囲外の扱い ・ 人に残す決定 ・ 権限）。
2. 承認の主体の判断を受ける（下の未決）。
3. 最終の形の抽象を、判断基準（meta-thinking-advisor）と反証役にもう一度かける。
4. 調査で出た識別子を文書へ写す前に、fact-check で原典と照合する。

**未決のまま持ち越すこと**
- 承認の方式：決める人 ・ 証拠 ・ 記録に分け、基本を「人の発言の原文と材料の識別子と打った主体を記録する」にし、確認機能は能力の表で足し、端末の要求は選べる強化にする案（https://claude.ai/artifact/SLwfWbpeRNTprSBBCJLLJt）。利用者の返事は、まだ無い。
- 検査を足す3つ（呼ぶ Skill の名前 ・ 描画物と写しのずれ ・ 宣言と強制の差の警告）と、規約として書く2つ（別の会話 ・ Skill は他を知らない）の扱い。
- 配布先を広げるか。Cursor は `.claude` ・ `.codex` の agents を読むと読める一方、Gemini CLI ・ Kiro ・ OpenCode ・ Copilot CLI は専用の形式と置き場所が要る。
- Semantic Agent Schema 側の承認の判定が、同じ表を使うか（この環境では呼び出しが合わず、動かせていない）。
