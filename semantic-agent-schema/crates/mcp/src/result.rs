//! 実行した結果（イベントの JSON の行）を、ツールの結果の content にする。
//!
//! 結果は content の text だけで返す。structuredContent と outputSchema は付けない
//! （Codex は structuredContent があると、それだけをモデルに渡して content を捨てるため、
//! Markdown の本文が JSON のエスケープ（\n）に戻る）。
//! イベントごとに、機械が読む JSON（`text` を除いたイベント）の text を 1 つ。
//! イベントが `text`（Markdown の本文）を持つなら、その本文だけの text をもう 1 つ。

use serde_json::Value;

/// content の text の並びと、isError。
pub struct Outcome {
    pub texts: Vec<String>,
    pub is_error: bool,
}

/// `lines` は、イベントを JSON の 1 行ずつ書いたもの。rejected があれば isError にする。
/// violated（検出）は誤りではないので、isError にしない。
pub fn outcome_of(lines: &str) -> Outcome {
    let mut texts = Vec::new();
    let mut is_error = false;
    for line in lines.lines().filter(|line| !line.trim().is_empty()) {
        let Ok(mut event) = serde_json::from_str::<Value>(line) else {
            texts.push(line.to_owned());
            continue;
        };
        is_error |= event["event"] == "rejected";
        let body = event
            .as_object_mut()
            .and_then(|object| object.remove("text"))
            .and_then(|text| text.as_str().map(str::to_owned));
        texts.push(event.to_string());
        texts.extend(body);
    }
    Outcome { texts, is_error }
}
