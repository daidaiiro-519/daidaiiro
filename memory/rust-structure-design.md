---
name: rust-structure-design
description: 基盤を Rust で1から作る場合の crate とディレクトリの構成の設計。2026-11-07 に3 crate で承認。一次情報の原文を根拠にし、既存の実装は根拠にしない
metadata:
  node_type: memory
  type: project
---

2026-11-07。基盤（Semantic Agent Schema）を Rust で作るときの構成を設計し、利用者が承認した。ページ：artifact `BCJ2PCfXTMByLbveQ3QFjX`。一次情報の原文：scratchpad の `rust-src/quotes.json`（85件。セッションが変わると消える。必要なら取り直す）。

**承認した構成**
- crate は3つ：domain ・ application ・ adapters ＋ xtask。依存の向きは domain ← application ← adapters。
- ポートとアダプター：出ていく側の port だけを trait にする。ユースケースは関数で、port は `impl Port` の引数で受ける。入る側（CLI）は trait にしない。
- domain の依存は serde_json ・ sha2 だけ。ファイル ・ 通信 ・ プロセス ・ 時刻に触らない（clippy の disallowed-methods）。
- adapters に、スキーマの JSON ・ cli ・ outbound（files ・ schemacheck ・ recordstore ・ patching ・ templates）・ budget（メモリの予約）・ compose を置く。

**進め方で決めたこと**
- 構成や規則の根拠は、一次情報の原文にする。既存の実装（このリポジトリの Rust 版の CODING.md や ctxtrace）は、根拠にしない。決まりごとに「一次情報で決まる／私の設計判断／未確定」の区分を付ける。

**一次情報で確かめたこと**
- Rust の公式（The Book ・ Cargo Book ・ Reference ・ API Guidelines ・ Clippy ・ rustup）に、ポートとアダプターの指針は無い（検索して0件）。crate の数も、公式は決めていない（成長したら切り出す、までが一次情報）。
- Rust の `jsonschema` crate（0.60.2）で、サブスキーマと値の位置の組を、通ったものだけ取れる。別ファイルの `$ref` も、resource つきの位置で取れる。Abstract のコンパイルと検証も、Go と同じ結果。

**次にすること**
1. 期限つきの試作（1〜2日分）：`validate` を端から端まで、この構成で作る。合格の基準は、シナリオ82件のうち validate に関わるものが、決めた文面で通ること、7 MB の文書で最大メモリと時間が予算に収まること。描画（`minijinja`）は、その後。
2. 試作が通れば、Rust で新しい設計を直接実装する。Go を段階的に直す計画（19ステップ）は、描き直す。通らなければ、Go のまま。
3. 実装の前に、外部 crate の選定を試作で確かめる。

**未決のまま持ち越すこと**
- エラーの文面は、Go のライブラリの文面と違う。シナリオの文面の比べ方（自分の文面を決める）。
