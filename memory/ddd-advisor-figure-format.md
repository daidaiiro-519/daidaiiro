---
name: ddd-advisor-figure-format
description: ddd-advisor の回答の基本形式を、1枚の図と番号つきの補足（押すとポップアップ）と差分の見せ方にしたい、という利用者の希望。後で計画する
metadata:
  node_type: memory
  type: project
---

2026-11-07。利用者が「もはやアドバイザーが返す基本フォーマットにして欲しいくらい」と言った。いまは計画に入れず、基盤（Semantic Agent Schema）の作り直しのときに計画する。

**希望の中身**
- 回答を文章でなく、全体像の1枚の図にする。
- 補足が必要な所に番号を付け、押すとその場でツールチップのポップアップが開く。
- 提案する形を描き、いまとの差分（追加 ・ 変更 ・ 削除予定 ・ 維持）を図で見せる。削除予定の箱も図に残す。
- やりすぎ ・ 複雑にしすぎ ・ やる必要性も、図に加える。

**見本（artifact）**
- いまのモデルを描いた図：https://claude.ai/artifact/KaxMoVhtS8LaQ6X3oHespn
- 提案する形と差分の図：https://claude.ai/artifact/S1owMHH29cZo8dT7qHwyo7

**次にすること**
- ddd-advisor の回答の形（`.claude/skills/ddd-advisor/references/answer.schema.json`）に、図と差分の欄を足す案を作る。ほかの advisor にも広げるかは、そのとき決める。
- 作り方の道筋：回答の JSON に図の元データ（文脈 ・ 要素 ・ 関係 ・ 番号つきの補足）を持たせ、design-svg でクラスを解決して SVG にし、描画のテンプレートが番号の印とポップアップを描く。
