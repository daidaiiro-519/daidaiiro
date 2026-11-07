# コーディング規則

Rust で作る semantic-agent-schema の規則である。この文書は `coding-rules.json` から描画した。規則を足すときは、`coding-rules.json` を直す。規則は、防ぐ失敗と、根拠と、検査を必ず持つ。形は `coding-rules.schema.json` が決める。

## アーキテクチャ

| 規則 | 防ぐ失敗 | 根拠 | 検査 |
|---|---|---|---|
| domain と application は、ファイル ・ 通信 ・ プロセス ・ 現在時刻の関数を呼ばない。外の技術に触るのは adapters だけにする（適用先：domain・application） | 中核（core domain）が外の技術に触ると、中核の試験にファイルや時刻が要り、中核だけで試験できなくなる | 原典（Rust の公式ではない）：「Both the user-side and the server-side problems actually are caused by the same error in design and programming -- the entanglement between the business logic and the interaction with external entities. The asymmetry to exploit is not that between left and right sides of the application but between inside and outside of the application. The rule to obey is that code pertaining to the inside part should not leak into the outside part.」（https://alistair.cockburn.us/hexagonal-architecture/） | Clippy の disallowed-methods（clippy.toml） |
| 依存の向きは domain ← application ← adapters にする。逆向きの依存を書かない（適用先：domain・application・adapters） | 中核が外の技術に引きずられ、依存の向きが崩れる | 原典（Rust の公式ではない）：「Bob Martin's Dependency Inversion Principle (also called Dependency Injection by Martin Fowler) states that "High-level modules should not depend on low-level modules. Both should depend on abstractions. Abstractions should not depend on details. Details should depend on abstractions." The Dependency Injection pattern by Martin Fowler gives some implementations. These show how to create swappable secondary actor adapters.」（https://alistair.cockburn.us/hexagonal-architecture/） | Cargo（循環は止まる）と architecture-lint（dev-dependencies の循環は Cargo が許すので、こちらで止める） |
| ポート（port）は、出ていく側だけを trait にする。ユースケース（use case）は関数で、ポートを generics の引数（trait bound）で受ける。dyn は、実行時に型が決まるときだけ使う。domain と application に dyn を書かない（適用先：domain・application） | 差し替える実装が無い trait を作ると、dyn の実行時の費用だけが残る | Rust の公式：「If you’ll only ever have homogeneous collections, using generics and trait bounds is preferable because the definitions will be monomorphized at compile time to use the concrete types.」（https://doc.rust-lang.org/book/ch18-02-trait-objects.html）<br>Rust の公式：「This lookup incurs a runtime cost that doesn’t occur with static dispatch. Dynamic dispatch also prevents the compiler from choosing to inline a method’s code, which in turn prevents some optimizations, and Rust has some rules about where you can and cannot use dynamic dispatch, called dyn compatibility.」（https://doc.rust-lang.org/book/ch18-02-trait-objects.html） | 試験（crates/adapters/tests/architecture.rs が dyn を探す） |

## Rust の書き方

| 規則 | 防ぐ失敗 | 根拠 | 検査 |
|---|---|---|---|
| 不変条件（invariant）を持つ型（集約（aggregate） ・ 値オブジェクト（value object））のフィールドは private にし、作り関数が Result で検証する。受動的なデータ（不変条件を持たない値の入れ物）は、公開フィールドでよい。getter は認められる（適用先：domain） | 不変条件を破る値が作れる | Rust の公式：「Making a field public is a strong commitment: it pins down a representation choice, and prevents the type from providing any validation or maintaining any invariants on the contents of the field, since clients can mutate it arbitrarily. Public fields are most appropriate for struct types in the C spirit: compound, passive data structures. Otherwise, consider providing getter/setter methods and hiding fields instead.」（https://rust-lang.github.io/api-guidelines/future-proofing.html）<br>Rust の公式：「Instead, Rust code should enforce the validity of input whenever practical.」（https://rust-lang.github.io/api-guidelines/dependability.html） | 試験（不変条件ごとの表の試験） |
| Path::new は、先頭の /、空の要素、.、..、バックスラッシュ、コロン、NUL を含む値を拒否する（適用先：domain） | Windows で prefix 付きの path が元の path を置き換え、working tree の外へ書く | Rust の公式（std）：「if path has a prefix but no root, it replaces self.」（https://doc.rust-lang.org/std/path/struct.PathBuf.html） | 試験（拒否する入力の表）。3 OS の CI |
| 「作法を確かめ済みでなければ書けない」は、型の状態（typestate）で書く。Conformance を作れるのは、作法の確認だけにする（適用先：domain） | 作法を確かめ忘れた書き込みが通る | Rust の公式：「However, our gain is that invalid states are now impossible because of the type system and the type checking that happens at compile time!」（https://doc.rust-lang.org/book/ch18-03-oo-design-patterns.html） | 試験（compile_fail の doc テストは補助。将来の Rust で通るようになりうる） |
| 継承の代わりに Deref を使わない。コードの再利用は trait の default 実装で書く（適用先：domain・application） | Deref で継承を真似ると、意図しないメソッドが解決される | Rust の公式：「The Deref traits are used implicitly by the compiler in many circumstances, and interact with method resolution. The relevant rules are designed specifically to accommodate smart pointers, and so the traits should be used only for that purpose.」（https://rust-lang.github.io/api-guidelines/predictability.html）<br>Rust の公式：「You can do this in a limited way in Rust code using default trait method implementations」（https://doc.rust-lang.org/book/ch18-01-what-is-oo.html） | 試験（architecture.rs が impl Deref を探す。Clippy に lint が無い） |
| 共有して変えるオブジェクト（Rc と RefCell）を使わない。所有者を1つにする。例外は、理由つきの #[expect] で書く（適用先：domain・application） | 借用の検査が実行時に移って panic し、循環でメモリが漏れる | Rust の公式：「With references and Box<T>, the borrowing rules’ invariants are enforced at compile time. With RefCell<T>, these invariants are enforced at runtime. With references, if you break these rules, you’ll get a compiler error. With RefCell<T>, if you break these rules, your program will panic and exit.」（https://doc.rust-lang.org/book/ch15-05-interior-mutability.html）<br>Rust の公式：「We can see that Rust allows memory leaks by using Rc<T> and RefCell<T>: It’s possible to create references where items refer to each other in a cycle.」（https://doc.rust-lang.org/book/ch15-06-reference-cycles.html） | Clippy の disallowed-types（clippy.toml） |
| 起こりうる失敗は Result で返す。失敗の値（Failure）は、code と「次にすること」を持つ（適用先：domain・application・adapters） | 落ちて AI が読むイベントが出ず、AI が次の行動を決められない | Rust の公式：「However, when failure is expected, it’s more appropriate to return a Result than to make a panic! call.」（https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html）<br>利用者の決定：「AI が出力を読む。エラーに次のアクションを載せる」 | 試験（Failure の欄が空でないこと） |

## 非機能

| 規則 | 防ぐ失敗 | 根拠 | 検査 |
|---|---|---|---|
| 書き込みは、意図の行 → 文書（一時ファイル ・ fsync ・ 名前の変更）→ 確定の行の1操作だけで行う。確定のない意図は、読むときに報告する（適用先：application・adapters） | 書き込みの途中で落ちて、文書と記録が食い違う | アドバイザーの判断基準：「必要なら、同時実行コントロール（ロック、トランザクション、オプティミスティック同時実行コントロールなど）で、一貫性と原子性を保つ。トークンを記録する操作と、そのリクエストに関わる変更操作をひとまとめにする」（platform-advisor の判断基準（AWS Well-Architected 日本語版）（rel-04）） | 失敗の注入の試験（意図の後 ・ 名前の変更の後 ・ 確定の前で失敗させる） |
| 文書を開く操作は、メモリの予約を通した所だけに置く。収まらない要求は、読む前に断る（適用先：application・adapters） | メモリの上限を超えて読み、8 GB の PC を逼迫させる | アドバイザーの判断基準：「ベストプラクティス：「フェイルファストとキューの制限」 ・ 何をするか：リクエストに正しく応えられないときは、すぐに失敗させる」（platform-advisor の判断基準（AWS Well-Architected 日本語版）（rel-05））<br>利用者の決定：「8 GB の PC で、コーディングエージェントと併用しても逼迫させない」 | 測定（メモリの上限つきで、7 MB の文書を8本同時に動かす） |

## テスト

| 規則 | 防ぐ失敗 | 根拠 | 検査 |
|---|---|---|---|
| ユースケースの試験は、ポートの呼び出しの順でなく、返したイベントと記録の内容（結果）で確かめる（適用先：application） | 構造を変えただけで試験が落ちる（Overspecified Software） | 原典（Rust の公式ではない）：「A test says too much about how the software should be structured or behave.」（http://xunitpatterns.com/Fragile%20Test.html） | レビュー |
| ポートの代役（メモリ上の代役）は、遅い ・ 外部に触るものだけに使う。代役を使わない試験を、最低1つ残す（適用先：application・adapters） | 代役が本物とずれても、誰も気づかない | 原典（Rust の公式ではない）：「So we really should have at least one test that verifies it works without a Test Double.」（http://xunitpatterns.com/Test%20Double.html） | レビュー |
| アダプター（adapter）の試験は、テストごとに別の一時ディレクトリと別の SQLite を作る（適用先：adapters） | 試験が互いの状態に依存して、並列で不安定になる | Rust の公式：「Because the tests are running at the same time, you must make sure your tests don’t depend on each other or on any shared state, including a shared environment, such as the current working directory or environment variables.」（https://doc.rust-lang.org/book/ch11-02-running-tests.html）<br>原典（Rust の公式ではない）：「Using a Fresh Fixture (page X) built using Inline Setup (page X) is the obvious solution for Mystery Guest.」（http://xunitpatterns.com/Obscure%20Test.html） | 試験の書き方のレビュー |
| シナリオの試験は、実行された件数を、期待する件数と照らす（適用先：adapters） | シナリオが黙って実行されなくなる（Lost Test） | アドバイザーの判断基準：「Lost Test：スイートで実行されるテストの数が減ったか、期待したほど増えていないか」（qa-advisor の判断基準（production-bugs）。原典は JSTQB シラバスと xUnit Patterns） | シナリオの試験場が件数を数えて落とす |
| 1つの試験は、1つの条件だけを確かめる。試験の中に if やループを書かない（適用先：domain・application・adapters） | どの確認で落ちたか分からない（Eager Test） | 原典（Rust の公式ではない）：「The test is verifying too much functionality in a single Test Method.」（http://xunitpatterns.com/Obscure%20Test.html）<br>原典（Rust の公式ではない）：「Any control structures within a Test Method should be viewed with extreme suspicion!」（http://xunitpatterns.com/Conditional%20Test%20Logic.html） | レビュー |
| シナリオ以外の試験は、入力と期待値を試験の中に書く。シナリオは、1つの JSON に入力と期待値の両方を持たせる（適用先：domain・application・adapters） | 読み手が、原因と結果を試験の中で追えない（Mystery Guest） | 原典（Rust の公式ではない）：「The test reader is not able to see the cause and effect between fixture and verification logic because part of it is done outside the Test Method.」（http://xunitpatterns.com/Obscure%20Test.html） | レビュー |

## 検査

| 規則 | 防ぐ失敗 | 根拠 | 検査 |
|---|---|---|---|
| 各ステップの終わりに、書式 ・ Clippy（-D warnings）・ 試験 ・ architecture-lint が、Linux ・ Windows ・ macOS で通ることを確かめる（適用先：domain・application・adapters） | 手元の OS でだけ通り、Windows でだけ外へ書ける path のような失敗が残る | Rust の公式（std）：「if path has a prefix but no root, it replaces self.」（https://doc.rust-lang.org/std/path/struct.PathBuf.html）<br>利用者の決定：「配布は3 OS」 | CI（3 OS） |
