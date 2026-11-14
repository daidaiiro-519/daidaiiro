---
name: ucdm-sas-foundation-process
description: 2026-11-07 に Semantic Agent Schema の基盤を巡って、ユースケースからドメインモデルを探索した経緯。ユースケース駆動ドメインモデリング（usecase-driven-modeling/）の事例として使う
metadata:
  node_type: memory
  type: project
---

目的：この経緯は、ユースケース駆動ドメインモデリングの8ステップ（usecase-driven-modeling の Skill の `references/plan.json`）の事例になる。実際に、ユースケースからドメインモデルの探索が始まっている。

**いまどこに居るか（2026-11-07）**
- 基盤（Semantic Agent Schema）の範囲は、Concrete から作るインスタンスの JSON（文書）まで。Concrete の中身には依存しない（本質 C5）。
- 本質に追記済み：W13（Abstract は検証 ・ 意味の生成 ・ 描画 ・ 操作の記録を持つ基盤で、Concrete は雛形）、W14（共有できるのは同じ文脈のときだけ）。コミットは 38539d70 と a2b3a6b8。
- 決め待ち：Concrete の `$ref` の扱い（案B：同じファイルの `$defs` だけ許す）。承認のページは artifact `DUdysyGYjd1okxAW1unBBH`、実験の比較は `JzZ7wiGN1EM8G6RmFRFQ9N`。
- 公開のスキーマ6つ（arguments ・ event ・ dialect ・ patch ・ judgment-response ・ search-response）への x-prompt は、写し（scratchpad の `sas-xp/`）で付け終えた。正本には入れていない。

**探索の道筋（ステップとの対応）**
1. ユースケース：AI がコマンドで引数を作り、出力を読み、response を書く。AI がインターフェースになる。
2. 不変条件の洗い出し：「型の範囲は機械で、意味の範囲は x-prompt で強制する」。AI が書く ・ 読む所には x-prompt が必要。
3. 担保の振り分け：x-prompt の欠けを守る決まりは Abstract（JSON Schema）に書く。Go は、JSON Schema で書けない所だけ。
4. 実験で境界を見つけた：`$ref` を許すと、別ファイルの参照先の x-prompt が AI に届かず、`$defs` の中の欄は x-prompt が無くても通る（実験 26件）。
5. 区切られた文脈：共有できるのは同じ文脈のときだけ（W14）。Abstract ・ Concrete ・ インスタンスは、同じ文脈の3つの段という読み（仮説）。Concrete の中身は使う側の文脈で、基盤は知らない。
6. 集約：1回の操作で一緒に守る不変条件から導く。ハッシュの照合 ・ change ・ Concrete を満たすことは、どれも1つの文書で決まるので、集約は「JSON ドキュメント」。判定は別の集約「検証」。文書をまたぐ整合は、基盤が守る不変条件に入らない。

**進め方で分かったこと（事例として残す）**
- 決まりの目的を確かめずに「当てない」と断定した（誤り）。禁止の理由が記録に無いときは、実験で、外したときに何が崩れるかを見る。
- 設計の問いは、利用者に「これでよいか」と聞かず、不変条件から導いた理由と一緒に提案する（集約を「1つの文書でよいか」と聞いたのは誤り）。
- 基盤の範囲を越えて、使う側のモデル（値オブジェクトの共有など）を基盤の根拠にしない。

**次にすること**
1. `$ref` の承認を受ける。承認後は、写しの Abstract ・ Go ・ design-tokens の書き直し ・ 試験 ・ CODING.md と2枚のページを1つのコミットにする。
2. ddd-advisor と fork の反証で、次の3点を確かめる：Abstract と Concrete は同じ文脈の別の段か／ Concrete の文書としての側面と中身の側面を文脈で分けてよいか／ 集約「JSON ドキュメント」は Concrete 自身にも当たるか。
3. Concrete を更新したとき、範囲のインスタンスもすべて新しい Concrete を満たす、という成功時保証が、書き込みをまたぐのか、読んで確かめるだけなのかを、コードで確かめる。

**未決のまま持ち越すこと**
- 公開のスキーマ6つに x-prompt が揃っていることを、Abstract を当てずにどう守るか（全部たどる試験か、x-prompt の決まりだけを持つ別のメタスキーマか）。
