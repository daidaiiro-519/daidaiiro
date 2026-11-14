---
name: acp-local-agent-invoker
description: ローカルのエージェント基盤（ローカルのサーバー ＋ JSON の API で、コーディングエージェントの会話を管理し、同じセッションを再開して呼ぶ最小の道具）。抽象と具体のモデリングのページを公開済み（2026-11-11）。次は、最初の確認（H1）と実装。名前は未決
metadata:
  node_type: memory
  type: project
---

2026-11-10 時点。利用者が「いい情報」と言ったので記録する。作業用の原文（scratchpad の `headless-src/` ・ `headless-src2/` ・ `bridge-src/`）はセッションが終わると消える。残るのは、下の URL と、この記録。

**利用者の構想（利用者の言葉）**
- 画面から、非対話でコーディングエージェントを呼び、結果を画面に映す、ローカルの道具。広く使えるもの。ASC 専用にしない。
- 毎回新しいセッションではなく、**セッションを再開する形**で呼べること。
- 画面から、インターフェースを介して、ローカルのコーディングエージェントを呼べる。いまチャットでやっているオーケストレーションの操作者を、AI 自身にできる。
- 目的ごとにワークツリーを切って、自律的に並行で作業させる（Agents Workspace の動かす部分）。
- サブスクの範囲でできるものがいい（API の費用は避けたい）。
- ASC のストーリーボード（画面の中で答える）が、これを必要とする。同じ作りは、brainstorming Skill の `serve`（AI ツールを起動する）にも先例がある。

**原文で確認した事実（取得日 2026-11-10）**
- 7 ツール（Claude Code ・ Codex ・ Gemini CLI ・ Cursor ・ Kiro ・ Copilot CLI ・ OpenCode）は、非対話で、ID を指して再開する旗を持つ。例：`claude -p … --resume <ID>`、`codex exec resume <SESSION_ID>`、`gemini -r <id>`、`agent -p … --resume`、`kiro-cli chat --no-interactive --resume-id`、`copilot -p --resume=<ID>`、`opencode run --session`。出力の欄名は、Kiro ・ Copilot ・ OpenCode は原文に無い。
- 同じセッションへの同時の呼び出しの決まりは、どのツールの原文にも無い（Cursor の SDK だけ `agent_busy` の記載）。
- **Agent Client Protocol（ACP。agentclientprotocol.com）**：画面とコーディングエージェントの共通のプロトコル（JSON-RPC。通信は標準入出力。HTTP の形は仕様化の途中）。`session/new`（`cwd` と `mcpServers` を渡す）・ `session/load` ・ `session/resume` ・ `session/prompt` ・ `session/update` ・ `session/request_permission` ・ `session/cancel` ・ `session/close`。TypeScript の公式ライブラリ `@agentclientprotocol/sdk`。
- ACP 対応のエージェント：Claude（Zed の変換アダプター経由）・ Codex（codex-acp 経由）・ Cursor（`agent acp`）・ Gemini CLI（`gemini --acp`）・ Kiro（`kiro-cli acp`）・ OpenCode ・ Copilot（公開プレビュー）ほか多数。クライアント側にも、エディター ・ CLI ・ デスクトップ ・ Web がある。並行指揮の例（説明文を読んだだけ）：Orca（CLI とデーモン。Git のワークツリーをまたぐ）・ Raven ・ acp-runner ・ SpurCode。
- 費用（サブスクの範囲か）：Claude Code の通常の `-p` はサブスクのログインを使う（bare モードは使わない）。Claude の ACP 変換アダプターは Agent SDK が土台で、SDK の原文に「許可がない限り、第三者の開発者が claude.ai のログインやレート制限を製品で提供することを許さない」とある（自分用のローカルの道具に当たるかは、原文だけでは判断できない）。Codex は ChatGPT のログイン可（ただし自動化には API キーが既定と勧める）。Kiro の headless は API キーが要り、有料の購読者だけが作れる。Gemini ・ Copilot ・ OpenCode は確認していない。
- SAS の結論（2026-11-01）：SAS はセッションを管理しない。続けるか再開するかは呼び出し元が決める。この構想は、その「呼び出し元」を独立した道具にするもの。

**まだ確かめていないこと**
- 実際に動かした試しはまだ無い（原文の確認だけ）。ACP の対応は、ツールごとに成熟度が違う。
- 並行の会話の利用上限（サブスクの範囲で足りるか）。Orca ・ Raven などの実際の動き。
- 承認の境界（承認は人だけ）を、AI のオーケストレーターが破れないようにする作り。完了の判定（ASC が作る定義の品質ゲートを使える見込み）。


## 2026-11-11 の現在地（別のセッションは、ここから読む）
- **引き継ぎの頁（最初にこれを読む。構想 ・ 現在地 ・ 決めたこと ・ 判断待ち ・ 確認した事実 ・ 未確認 ・ H1 ・ 作業のきまりを 1 枚に集めた）**：https://claude.ai/artifact/LtFd9DiUpc4B2bxN8EZush
- 構想の確定（利用者の言葉）：画面の話ではなく、ローカルのサーバーに**エージェント基盤**を作り、インターフェース（JSON）で呼べるようにする。Orca ほど多機能にしない（使い手を選ぶため）。AI 自身も、この API を呼んで指揮できる。ACP は、基盤の内側の部品の候補（あとで入れ替える）で、基盤そのものではない。
- 公開済みのページ（正本。これを読んで作り始める）：
  - 抽象モデル（区切られた文脈 ・ 会話の集約 ・ ポート ・ プロファイル）：https://claude.ai/artifact/2E9WEzx1vCUj47EA9nBuWM
  - 具体モデル（API ・ エラー ・ プロファイル ・ 設定 ・ 保存 ・ 試験 ・ 完了基準 ・ 作る順序 ・ 引き継ぎのチェックリスト）：https://claude.ai/artifact/VsAX9GmUxmTv8twJ1K6759
  - 参考：ACP の仕組みの一枚絵 https://claude.ai/artifact/6coe3dGfgADwbZFvSBhJ5v ／ ASC から画面で AI を呼ぶ流れ https://claude.ai/artifact/1wXYdMeVF5phwVtTzrWbzY
- 最初の版の方針：エージェントのセッション ID は、最初の成功の出力から取る（`output` 型だけ）。会話は小さな集約（不変条件 4 つ：実行中は 1 つ ・ セッション ID は変えない ・ 作業場所とツールは変えない ・ 起動時に running を interrupted に直す）。直列化は `409 busy` で断る。ツールの違いは、プロファイル（引数の雛形 ＋ 読み方の型 2 つ：JSON ・ JSONL）。安全：127.0.0.1 ＋ トークン認証 ＋ Host ・ Origin の検査。試験：偽のエージェントで自動、本物の claude ・ codex は手で動かす確認。
- 助言者と反証を通した（ddd ・ platform ・ qa ・ fork）。業務領域を「補完」としたのは ddd-advisor の推測。ブラウザ経由の攻撃への備えは、判断基準の範囲外の推測。
- **2026-11-11 の更新（第 3 版）**：利用者が「ワークツリー入れたいな」と決めた。ワークツリーは最初の版に入れる（作成だけ。`git worktree add --no-track -b <branch> <path> [<base>]`。削除 ・ マージ ・ 一覧は、あとで足す）。配り方は、CLI ＋ 短い Skill（入口）＋ `<bin> skills get`（手順の本文を実行ファイルが出す）。MCP は、あとで足す。通信は HTTP ＋ JSON（JSON-RPC は、経過の流れや承認の中継が要るとき、入口として足す）。2 つのページを更新済み（同じ URL）。
- **Orca の調査（ソースの原文。commit 12e809c7556e49bb513b9f009695a9523c088a9e、2026-11-10。github.com/stablyai/orca、MIT、TypeScript の Electron アプリ）**：CLI とアプリの通信は、Unix ソケット（Windows は named pipe）の、1 行 1 件の独自の JSON（JSON-RPC ではない）。認証は、起動ごとの乱数のトークンを 0600 のファイルに置く。AI に指揮させる方法は、CLI を呼ばせ、使い方を Skill で教える（`skills/orchestration/SKILL.md` は短い入口。本文は `orca skills get orchestration`）。コーディネーター用の MCP は見つからなかった。ツールごとの設定は、コード（データのファイルではない）。会話の再開は、ツールごとの引数（`claude --resume <id>` ・ `codex resume <id>` など）。`claude -p` を使う箇所は確認できなかった。読んだのは一部（約 39,000 ファイルのうち関係する所だけ）。
- **2026-11-11 の更新（第 5 版。承認前）**：利用者が「できれば websocket も http も両方できるようにはして欲しい」と言ったので、**入口を 3 つ（ソケット ・ HTTP の `POST /rpc` ・ WebSocket の `GET /ws`）にして、すべて最初のリリースに入れる**（第 4 版の「先送り」を取り消した）。HTTP と WebSocket は、1 つの待ち受け（127.0.0.1 のポート）で、既定では閉じる（`serve --listen`）。**通知（`conversation.updated`）と購読（`subscribe`）も最初のリリースに入れる**（WebSocket とソケットで使う。HTTP の 1 往復では使えない）。ddd-advisor の三分割（事実は集約が返す過去形の値／ 外への約束は、保存成功後に呼ぶ出力ポート 1 つ／ 購読の状態は入口だけが持つ）と、送り先ごとの有限のキューで実装する。ブラウザ経由の守り：トークン（HTTP は `Authorization: Bearer`、WebSocket は最初の `initialize`）と、Host ・ Origin の検査（`allowedOrigins` の既定は空。空の間、ブラウザからの呼び出しは断る。`Origin` を持たない CLI ・ `curl` はトークンだけで許す）。crate：HTTP ・ WebSocket の入口は別の `http-ws` crate（推測）。新しい助言者の回答は取っていない（前の指摘を、そのまま採った）。ページ（抽象 ・ 具体）を更新済み。判断待ちに、「画面へのトークンの渡し方」（案：`<bin> token` で表示して貼る／ 画面を配るプログラムがファイルを読んで渡す）と、`allowedOrigins` の既定を足した。
- **2026-11-11 の更新（第 4 版。通信の方式の見直し。承認前）**：利用者の指摘「これはもはや別プロダクト」を受け、土台の決定を「最初の版に要らない」で先送りしない。私の案：メッセージの形は **JSON-RPC 2.0**、通り道は**ローカルのソケット**（Linux ・ macOS は Unix ソケット。入口のアダプターに閉じる。差し替えられる）、認証は、ソケット 0600 ＋ 接続の情報の JSON（0600。ディレクトリ 0700）＋ `initialize` でトークン、契約の正本は**メソッドごとの JSON Schema**（型は生成しない。有効かどうかは値オブジェクトの 1 か所）。`wait` は入口のアダプターの機能（ユースケースの引数に入れない）。通知 ・ 購読 ・ WebSocket と HTTP の入口は、**形だけ決めて先送り**（反証：通知は状態の変化だけで出力を載せないので、`get` の繰り返しで代替できる。Orca の AI の指揮は、流れを使わない）。起動は、排他ロック → 回復（running → interrupted）→ 待ち受け。ページ（抽象 ・ 具体）を更新済み。助言者（ddd ・ platform）と反証を通した。利用者の「お願いします」は、「JSON Schema を契約の正本にする整理」への返事で、ソケット ＋ JSON-RPC への承認ではない。
- 原文で確認した事実（取得日 2026-11-11）：JSON-RPC 2.0（https://www.jsonrpc.org/specification。通知は `id` なし。`error` は `code` ・ `message` ・ `data`。`-32000` 〜 `-32099` は実装定義）／ MCP は JSON-RPC 2.0（https://modelcontextprotocol.io/specification/latest。標準の通信方式は標準入出力と Streamable HTTP）／ Windows の named pipe の既定の権限は Everyone に読み取りを与える（利用者だけに絞るには DACL を指定）／ AF_UNIX は Insider Build 17063 から（2018 年のブログ。現在の対応範囲の公式の頁は未取得）／ `tokio::net::UnixListener` は Unix だけ、`tokio::net::windows::named_pipe` は Windows だけ／ `interprocess` の `local_socket` は Windows では named pipe、Unix では Unix ソケット（安定性と権限の設定は未確認）。
- 判断待ち（利用者。この順）：(1) 通信の方式：ソケット ＋ JSON-RPC 2.0 を土台にしてよいか／ (2) `conversation.cancel` を入れるか（見解：入れる）／ (3) Windows を最初の対象にするか／ (4) 名前と置き場所（ASC のリポジトリの外が自然）／ (5) `branchPrefix` ・ `worktreeRoot` の既定／ (6) API キーの環境変数による課金の切り替え（H1 で確かめる）／ (7) 方法の名前の付け方（builder の案）。
- 未確認（最初にやること H1）：本物の claude で `--output-format json` の出力を取り、`--session-id` を付けた最初の失敗のあとに `--resume` で再開できるかを確かめる。API キーの環境変数があるとき、サブスクから API 課金に切り替わるかを、原文で確かめる。Gemini など 3 つ目のツールが、2 つの読み方で足りるか。
- 作業用の材料（scratchpad の `agentd/`：spec-v2.md ・ 助言者の回答 JSON）はセッションが終わると消える。残るのは、上のページと、この記録。

## 2026-11-11 H1 の結果（本物の claude 2.1.322 で実測。ログインは claude.ai の Max（`claude auth status` の `authMethod: claude.ai`）。課金の環境変数 `ANTHROPIC_*` ・ `CLAUDE_CODE_USE_*` は無し）
- (a) `claude -p … --output-format json`：終了 0。1 つの JSON に `type: result` ・ `subtype: success` ・ `is_error: false` ・ `session_id` ・ `result` ・ `terminal_reason: completed`。`total_cost_usd` は `costBasis: list`（定価の換算で、請求の額ではない）。
- (b) `--resume <session_id>`：終了 0。同じ `session_id` を返し、前の会話を覚えている。
- (c) `--session-id <uuid>` を付けて `timeout 3` で中断（終了 124、出力は空）→ `--resume <uuid>` は終了 0 で同じ ID の会話として続く（中断した依頼が会話に残る）。同じ uuid で `--session-id` を再び付けると終了 1、stderr に `Error: Session ID <uuid> is already in use.`、stdout は空。→ ID を先に決める形（`--session-id`）でも、失敗のあとは `--resume` で続けられる。2 回目以降に `--session-id` を使ってはいけない。
- (d) `--max-budget-usd 0.0001`：終了 1。stdout に JSON（`subtype: error_max_budget_usd` ・ `is_error: true` ・ `result: null` ・ `terminal_reason: budget_exhausted` ・ `errors: ["Reached maximum budget ($0.0001)"]` ・ `session_id` あり）。→ 失敗でも JSON を返す場合と、stderr だけの場合（c3）の 2 通りがある。
- 実物の出力は scratchpad の `h1/`（消える）。プロファイルの読み方の型には、終了コード ・ `is_error` ・ stdout が空のときの stderr の 3 つを見る規則が要る。

## 2026-11-11 利用者の指摘：実装に進める段階ではない
- 利用者：「もう実装を進められる段階なのか？ユースケース駆動モデリングに欠けなくて大丈夫かな？」→ 判断待ち (1) の前に、usecase-driven-modeling の8段を回す。
- 抽象モデルの頁（第 5 版）にあるのは、目的 ・ 区切られた文脈 ・ 集約 ・ ポート ・ 値 ・ 入口だけ。主成功シナリオ ・ 拡張 ・ 状態遷移 ・ 業務ルール ・ 担保の振り分けは 0 件（語で数えた）。usecase-advisor も通していない。集約を先に決めていて、Skill のガードレール「集約は導出の結果」と逆。
- 次：段1（目的）から回す。いまの 2 頁は参考の事実として扱い、答えにしない。H1 の結果（中断 ・ `already in use` ・ 予算の失敗）は段3の拡張の材料。
- 置き場所：リポジトリ直下の `agent-platform/`（Semantic Agent Schema と同じ形。名前は仮）。ステップ0：`agent-platform/docs/essence/essence.json`（利用者の原文 W1〜W13）。段1の案：`agent-platform/docs/abstract-modeling/step1-purpose.json` と図 `figs/step1-scope.svg`。いずれも未コミット。
- **モデリングの1枚のページ（2026-11-14 から。ステップごとにここを更新し、ページを分けない）**：https://claude.ai/artifact/3cWfgnoikVB8wczwUf6Weo 。元の HTML は `agent-platform/docs/abstract-modeling/modeling.html`。最初の整理（第5版の抽象 ・ 具体モデル）も「参考」の節として同じページに取り込んだ。ステップごとの古いページ3枚は 2026-11-14 に削除した（下の URL は開けない）。
- 段1の承認のページ（2026-11-11 承認済み）：https://claude.ai/artifact/5Te9k21oYm3am7XqiN2GvN 。usecase-advisor と反証を通した。承認を求めた3点：主アクターは利用者1つ（AI ・ 画面 ・ CLI は代理）／ 指揮の判断は基盤の外（呼ぶ側）／ 要約の目的で段2へ。
- 段2の承認のページ（2026-11-11 承認済み。利用者「イメージあいますね」）：https://claude.ai/artifact/R3BTiRVkGmtzsm41oYCT4h 。正本は `agent-platform/docs/abstract-modeling/step2-contexts.json`。中心の語は「作業」（ddd-advisor は「セッション」を推したが、W1 の「セッション」はエージェント側なので反証役の案を採った）。利用者が「ドメインモデルが想像できない」と言ったので、作業の集約の見通し（推測）と1つの作業の流れの図を足した。次は段3（ユースケースの探索）。
- ステップ3（2026-11-14 承認済み。利用者「それでは次に進みますか」）：正本は `agent-platform/docs/abstract-modeling/step3-usecases.json`。次はステップ4（状態遷移と業務ルール）。
- ステップ4（2026-11-15 承認済み。利用者「いいと思いますね」）：正本は `agent-platform/docs/abstract-modeling/step4-states.json`。状態は待ち ・ 実行中の2つ、終わり方は値。エージェントのセッションは未開始 → 開始済み。R1〜R11。ステップ3を直した（「実行中の作業を止める」を足し、時間の上限 2c を外し、ワークツリーを作れなければ作業を作らない）。ユーザー目的3つ ＋ サブ機能「指示を実行させる」。受け付けたらすぐ返す。中止は入れ、取り込み ・ 片付けは範囲外。

（以下は 2026-11-10 の記録。上の現在地が新しい）

**次にすること**
1. 小さな試し：同じ小さなリポジトリにワークツリーを 2 つ切り、Codex の ACP で、目的 A と B の会話を並行で立て、ID を保存して再開する（ChatGPT の利用枠を少し使う。利用者の了承が要る）。または `kiro-cli acp`。
2. 既存のクライアント（ACP UI ・ AgentRQ ・ Raven の Web 画面 ・ acpx）が、ASC の要件（画面の中で答える）に使えるかを調べる。
3. platform-advisor（権限 ・ 外部との接続。配線表で必須）と ddd-advisor に通してから、ASC の構成のページに反映する（入口に HTTP、出口に AI ツールの起動を足すか）。
- 関連：[[agents-skills-creator-rebuild]] ・ [[agents-workspace-board]] ・ [[sas-light-sessions-opinion]]

- ステップ5（2026-11-15 承認済み。利用者「OKです」）：正本は `agent-platform/docs/abstract-modeling/step5-guarantees.json`。R1〜R11 を宣言 ・ ドメインモデル ・ アダプターへ。AI ・ 人は0件。R5 を書き直す（ID は確定した時点で、回の途中でも記録）。ステップ6へは I1〜I4。残る確認：R11 の設定（fact-check）・ Claude 未ログインの --session-id ・ Codex の turn.failed。
- ステップ6（承認待ち。#step6）：案は `agent-platform/docs/abstract-modeling/step6-model.json`（未コミット）。エンティティは作業1つ（状態は実行中の回の有無）、値オブジェクト4つ、列挙2つ、コマンド6つ ＋ 問い合わせ1つ、サービス ・ イベント0件。

## 2026-11-15 Codex の実測（codex-cli 0.166.0、ChatGPT でログイン）
- `codex exec --json`：JSONL。1行目 `thread.started`（thread_id）→ `turn.started` → `item.completed`（agent_message の text）→ `turn.completed`（usage）。終了 0。
- `codex exec resume --json <id> "…"`：同じ thread_id、前の会話を覚えている。
- `timeout 4` で中断（124）：thread.started は出ていた。その ID で resume でき、中断した指示が残る。
- 知らない ID の resume：終了 1、stdout 空、stderr `Error: thread/resume: … no rollout found …`。
- ID を先に指定するオプションは無い → Codex は最初の行で ID を確定する。未実測：実行中の失敗の形。記録は step4-states.json の codex_measured。

## 2026-11-15 製品に入っている機能の実測（記録は agent-platform/docs/abstract-modeling/measure-builtins.json）
- Claude Code：`claude --bg` は約1秒で id を返す。`claude agents --json` は status ・ state だけで本文なし（本文は会話の記録ファイル）。終わっても idle で残り、動いているところへ `--bg --resume` すると写しを作る。`claude stop` のあと `--bg --resume` で同じ ID で続く。信頼したフォルダだけ。`-w` は未実測。
- Codex：`codex app-server` は JSON-RPC（stdio ・ unix ・ ws）。thread/start ・ turn/start（すぐ返る）・ 通知 turn/completed ・ turn/steer ・ turn/interrupt。109メソッド。JSON Schema を生成できる。
- 利用者は、ステップ6（承認待ち）の前に、これを見てステップ1の目的と範囲を見直すかを判断する。

## 2026-11-15 利用者の決定（W14）
- B（薄く作る）で進める。利用者：「これはUIUXを提供するもの」「sessionをどう管理するか、それをどう目的という部分にフォーカスしてUIUXを提供するかの問題」「常駐型はかなり使えるアイデア」。
- 影響：ステップ1の範囲（画面は範囲外 ・ 指揮の判断は呼ぶ側）とステップ2の語（「目的」は基盤で使わない）を見直す。常駐型（記事の inbox ・ タイマー ・ outbox）を取り込むかも見直す。ステップ6は承認待ちのまま止める。
- W15（同日）：UIUX は「AI にとって UX がいいもの」の意味。画面ではない。オーケストレーター次第なので、セッションの動きをハーネスし、/goal や /loop を仕組みとして、利用者が認知負荷低く回せ、AI にも利用者にも体験がよいもの。
- ステップ1の見直し（2026-11-15 承認。利用者「かなりいい体験になってないか？これ？」）：正本は `agent-platform/docs/abstract-modeling/step1-revision.json`。要約の目的に完了条件 ・ 間隔、「目的」は作業の値、判定は支援アクター、インボックスで積む、3つの時だけ返す。承認後にステップ2〜6を直し、ステップ6の承認をやり直す。
- 2026-11-15 Codex の常駐サーバー（0.169.0、すでに動いていた）と `codex queue --thread <id> --message … --resume` を実測：0.5秒で返り、常駐サーバーが同じ thread で回を走らせる。実行中に3つ積むと順に1つずつ別の回。`codex app-server proxy` は応答なし（未解明）。
- 2026-11-15 worktree の実測：`claude -w` は origin の既定ブランチから .claude/worktrees/<name>（ブランチ worktree-<name>、終わっても locked で残る）。`codex exec --worktree` は手元の HEAD から ~/.codex/worktrees/<4桁>/（ブランチなし）。`codex exec resume` はいまのフォルダで再開し worktree に戻らない。`codex agents` は画面だけで JSON なし。試したものは消した。
- 次：ステップ2〜6を見直しに合わせて直し（目的の値 ・ /goal ・ /loop ・ インボックス ・ アウトボックス ・ 終わり方）、ステップ6の承認をやり直す。積んだ指示を「まとめる」か「1つずつ」（Codex は1つずつ）もステップ4で決める。
- 2026-11-15 構想のまとめを1枚のページの先頭（#concept）に置いた：目的を1回渡す → 基盤が回す → 確かめ方（コマンド ・ Semantic Agent Schema ＋ checker）→ 3つの時だけ返す。製品の機能はアダプターが使う。
