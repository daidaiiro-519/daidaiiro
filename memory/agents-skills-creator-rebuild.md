---
name: agents-skills-creator-rebuild
description: AgentsSkillsCreator の作り直しの現在地（2026-11-09）。ドメインモデルとアーキテクチャの案を、アーティファクトにまとめた。判断待ち 3 つ。`agents-skills-creator/` のディレクトリは使わない
metadata:
  node_type: memory
  type: project
---

2026-11-09 時点の現在地。

**使わないもの**
- `agents-skills-creator/` のディレクトリは使わない・触らない（利用者の指示）。新しい作業は、別名のディレクトリ（案：`agents-skills-creator-rust/`）で行い、最後に入れ替える。

**成果物（アーティファクト）**
- ドメインモデル：https://claude.ai/artifact/VnE6iivKZsaPVJzAuvJocg
- 構成（アーキテクチャとディレクトリ）：https://claude.ai/artifact/9ThxM4v6YGzZF2xki6YXn9
- Skill と Agent の抽象構造（原文で確認）：https://claude.ai/artifact/HwPriVTUmx1RpsDFKVuhoi
- 配布の設計と現在地：semantic-agent-schema/docs/rust/distribution.md

**決まったこと（利用者の言葉）**
- 価値は2つ：作成（具体スキーマの項目値を、目的と用途から埋める）と、変換（どのコーディングエージェントツールにも変換できる。ツールは拡張できる契約＝ツールのプロファイルで足す）。具体スキーマは開発中に定める固定の資産。
- 契約は SAS が提供するだけ。AgentsSkillsCreator が決めるのは、具体スキーマと、デザインシステムの内容。
- ユースケース：Skill を作る／Agent を作る／直す（変更前と変更後を見る）／取り下げる。
- 新しい集約は無い。Skill の定義・Agent の定義・下書き・デザインシステムの内容・ツールのプロファイルは、SAS のドキュメント（集約）のインスタンス。
- 下書き：聞き取り用の具体スキーマに従うドキュメント。完成イメージのデータになる。下書き用スキーマの導出は、この製品が持つ（SAS の責務ではない）。実験で、必須の全階層の削除と minItems の削除は通り、oneOf を required で見分けるスキーマは壊れると確認した。
- アーキテクチャ：トランザクションスクリプト＋3 層（軽いヘキサゴナル）。crate は 3 つ（logic ← app ← adapters）。出口のポートは 3 つ（SAS・プロファイル・ファイル）。SAS は子プロセスの CLI で呼ぶ。実装は Rust。

**判断待ち（利用者）**
1. 変換を中核でなく補完とする（推奨：はい。中核は資産）。
2. 作業用のディレクトリ名 `agents-skills-creator-rust/`（推奨：はい）。
3. 配布の前の確認を A（尋ねるだけ）にする（推奨：A。B は承認時のハッシュを持つ）。

**確かめていないこと**
- 質問の順を具体スキーマで表せるか。配布物の印の入れ方。条件つきの規則をプロファイルのデータで書ける範囲。SAS の契約の変更頻度。体験のページの案のうち、配布の置き方（Skill はリンク、Agent は写し）。

**SAS の実物で確かめた境界**
- 必須の欠けた値は create で断られる。読み出しは、validate と search がハッシュを返し、値はファイルを直接読む。削除と承認のコマンドは無い。update に期待するハッシュの引数は無い。log --operation <コマンド>:<番号> で、変更の位置と変更前後の値が取れる。

**次にすること**
判断待ち 3 つが決まったら、ドメインモデルのページの「中核」の書き方を直し、実装の計画（ステップ）のページを作る。
