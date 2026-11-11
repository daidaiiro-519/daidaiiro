//! 補完のユースケース「記録の参照（history）」と「変更の確認（review）」。トランザクションスクリプト：
//! 値と記録を読むだけで、集約のコマンドも中核のユースケースも呼ばない。記録しない。

mod concrete_view;
mod operations;
mod review;
mod summary;
mod timestamp;

pub use operations::{
    ChangeEntry, HistoryQuery, HistoryResult, JudgmentEntry, OperationEntry, Unrecorded, history,
};
pub use review::{Reviewed, review};
pub use summary::{Counts as ReviewCounts, FollowerCounts};
pub(crate) use timestamp::rfc3339;
