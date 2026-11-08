//! 補完のユースケース（検索 ・ 記録の参照）。トランザクションスクリプト：
//! ドメインの集約や値オブジェクトを作らず、ポートを順に呼ぶ関数で書く。中核のユースケースと混ぜない。

mod log;
#[allow(clippy::module_inception)]
mod search;

pub use log::{ListedOperation, LogQuery, LogResult, OperationDetail, log};
pub use search::{
    MatchedLocation, ResponseMatch, SearchCondition, SearchPrompt, SearchResponse, SearchResult,
    receive_matches, search_by_conditions, search_requested,
};
