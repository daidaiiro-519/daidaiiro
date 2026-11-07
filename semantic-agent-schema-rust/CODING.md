# コーディング規則

semantic-agent-schema-rust のコードを書くときの規則である。規則ごとに、なぜ守るかと、何が止めるかを書く。根拠は Cargo Book ・ Clippy の公式文書 ・ The Rust Programming Language（Book）である。

## 構成

| 規則 | なぜ | 検査 |
|---|---|---|
| crate は domain ・ application ・ adapters の3つ。依存の向きは domain ← application ← adapters | domain が application や外の技術を参照する違反は、1つの crate にまとめるとコンパイルを通る。crate を分けると Cargo が止める | Cargo（循環する依存は許されない）・ `architecture-lint.json` |
| domain の外部依存は serde_json と sha2 だけ。application は domain と serde だけ | 外の crate を足す判断を、Cargo.toml の変更と一緒に見直すため | `architecture-lint check --cargo`（終了コード 1 で止まる） |
| 依存の版は `[workspace.dependencies]` に1か所だけ書き、各 crate は `workspace = true` で継承する | 版が crate ごとにずれない | レビュー |
| 設定は `[workspace.package]` と `[workspace.lints]` に集め、各 crate は継承する | lint の設定を crate ごとに書き直さない | 各 crate の `[lints] workspace = true`（Cargo Book） |

## 外の技術に触らない（domain と application）

| 規則 | なぜ | 検査 |
|---|---|---|
| ファイル ・ 通信 ・ プロセス ・ 現在時刻の関数を呼ばない | 外の技術に触る所を adapters に集め、domain と application を試験しやすくする | `clippy.toml` の `disallowed-methods`（`std::fs` ・ `std::net` ・ `std::process` ・ `SystemTime` ・ `Instant`） |
| `Rc` ・ `RefCell` ・ `Mutex` を使わない | 共有して変える網を作らない。所有者を1つにする | `clippy.toml` の `disallowed-types`、`rc_mutex` ・ `rc_buffer` ・ `clone_on_ref_ptr` |
| `impl Deref` ・ `impl DerefMut` を書かない | 継承の代わりに Deref を使わない（API Guidelines C-DEREF） | `crates/adapters/tests/architecture.rs` の文字列の検査 |
| `dyn` を書かない。実装が1つしかない trait は報告する | 何にでも trait を作らない。trait は、本物の adapter と試験の代役の2つがあるときだけ置く | `crates/adapters/tests/architecture.rs` |

## 失敗と警告

| 規則 | なぜ | 検査 |
|---|---|---|
| `unwrap` ・ `expect` ・ `panic!` ・ `todo!` ・ `unimplemented!` ・ `unreachable!` ・ 添字での取り出しを使わない。失敗は `Result` で返す | 呼び出し側が失敗を扱えるようにする。Book 9 は、回復できる失敗に `Result` を使うと書いている | `[workspace.lints.clippy]` の `unwrap_used` ・ `expect_used` ・ `panic` ・ `panic_in_result_fn` ・ `indexing_slicing` ・ `todo` ・ `unimplemented` ・ `unreachable`。試験の中は `clippy.toml` の `allow-*-in-tests` で許す |
| `dbg!` ・ `println!` ・ `eprintln!` ・ `{:?}` の出力を残さない。出力は adapters の output だけ | デバッグの出力を出荷しない | `dbg_macro` ・ `print_stdout` ・ `print_stderr` ・ `use_debug` |
| `#[allow]` を書かない。必要なら理由つきの `#[expect]` を書く | 警告を黙って消さない。不要になった `expect` は警告になる | `allow_attributes` ・ `allow_attributes_without_reason` |
| `unsafe` を書かない | メモリの安全をコンパイラに任せる | `[workspace.lints.rust] unsafe_code = "forbid"` |
| ソースに `#![deny(warnings)]` を書かない。警告を止めるのは CI | ツールチェーンが変わっても、手元のビルドが警告で壊れないようにする | CI の `cargo clippy -- -D warnings` |

## 型の形

| 規則 | なぜ | 検査 |
|---|---|---|
| 不要な `clone` を書かない。引数は、所有権を必要とするときだけ値で受ける | 借用の都合の複製を避ける | `redundant_clone` ・ `implicit_clone` ・ `needless_pass_by_value` |
| bool の引数 ・ bool のフィールドを並べない。閉じた集合は enum にする | 意味が bool の並びに隠れない | `fn_params_excessive_bools` ・ `struct_excessive_bools` |
| enum の match に `_` を書かない | 種類が増えたとき、match の見直しをコンパイルで強いる | `wildcard_enum_match_arm` |
| 型引数を連ねない。引数を増やしすぎない | 読めなくなる前に型や構造体に名前を付ける | `type_complexity` ・ `too_many_arguments` |

## 検査の確かめ方

検査が効いているかは、違反を1つわざと書いて、検査が落ちることで確かめる。確かめたら、すぐ元へ戻す。
