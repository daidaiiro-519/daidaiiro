//! 出ていく側の実装（ファイル ・ Git ・ 差分 ・ 時刻 ・ 記録 ・ ロック ・ スキーマの検査 ・ テンプレート ・ 公開された言葉の埋め込み）。

pub mod clock;
pub mod documents;
pub mod git;
pub mod html_templates;
pub mod patcher;
pub mod prompt_texts;
pub mod published_language;
pub mod recordstore;
pub mod schemacheck;
pub mod templates;
pub mod write_lock;
