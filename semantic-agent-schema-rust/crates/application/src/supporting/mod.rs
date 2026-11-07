//! 補完のユースケース（検索 ・ 記録の参照）。トランザクションスクリプト：
//! ドメインの集約や値オブジェクトを作らず、ポートを順に呼ぶ関数で書く。中核のユースケースと混ぜない。

mod log;
mod search;

pub use log::{Detail, Listed, Log, LogQuery, log};
pub use search::{
    Condition, Found, Match, SearchMatch, SearchPrompt, SearchResponse, search_matches,
    search_requested, search_where,
};
