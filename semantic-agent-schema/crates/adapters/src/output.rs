//! 出力。イベントを、1件ずつ標準出力に JSON の1行として書く。1つの値としてメモリに作らない。

use std::io::{self, BufWriter, Write};

use semantic_agent_schema_application::Event;
use serde_json::Value;

/// 行の書き出し先。1件書くごとに flush するので、読み手は書かれた順に受け取れる。
pub struct Output<W: Write> {
    writer: W,
}

impl<W: Write> Output<W> {
    pub fn new(writer: W) -> Self {
        Self { writer }
    }

    /// 値を JSON の1行として書く。
    pub fn line(&mut self, value: &Value) -> io::Result<()> {
        serde_json::to_writer(&mut self.writer, value)?;
        self.writer.write_all(b"\n")?;
        self.writer.flush()
    }

    /// イベントを JSON の1行として書く。検証の結果（validated ・ judged）は判定の一覧が大きいので、
    /// 値の木にせず、型のまま書き出す。書く内容は `Event::to_json` と同じ。
    pub fn event(&mut self, event: &Event) -> io::Result<()> {
        let Some(report) = event.as_report() else {
            return self.line(&event.to_json());
        };
        {
            let mut buffered = BufWriter::with_capacity(1 << 16, &mut self.writer);
            serde_json::to_writer(&mut buffered, &report)?;
            buffered.write_all(b"\n")?;
            buffered.flush()?;
        }
        self.writer.flush()
    }
}
