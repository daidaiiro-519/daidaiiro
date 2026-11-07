//! 出力（output）の試験。イベントを1件ずつ JSON の1行として書き、1件ごとに flush する（ストリーム）。

use std::io::{self, Write};
use std::sync::{Arc, Mutex};

use semantic_agent_schema_adapters::output::Output;
use serde_json::{Value, json};

/// flush のたびに、そこまで書かれた内容を控える書き出し先。
#[derive(Clone, Default)]
struct Recorder {
    written: Arc<Mutex<Vec<u8>>>,
    flushed: Arc<Mutex<Vec<String>>>,
}

impl Write for Recorder {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.written.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let text = String::from_utf8(self.written.lock().unwrap().clone()).unwrap();
        self.flushed.lock().unwrap().push(text);
        Ok(())
    }
}

fn write_three() -> Recorder {
    let recorder = Recorder::default();
    let mut output = Output::new(recorder.clone());
    output.line(&json!({"event": "a"})).unwrap();
    output.line(&json!({"event": "b", "n": 2})).unwrap();
    output.line(&json!({"event": "日本語"})).unwrap();
    recorder
}

#[test]
fn イベントを1件ずつ_json_の1行で書く() {
    let recorder = write_three();
    let text = String::from_utf8(recorder.written.lock().unwrap().clone()).unwrap();
    let lines: Vec<Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(
        lines,
        vec![
            json!({"event": "a"}),
            json!({"event": "b", "n": 2}),
            json!({"event": "日本語"})
        ]
    );
    assert!(text.ends_with('\n'));
}

#[test]
fn イベントを1件書くごとに_flush_して_読み手は次の件を待たずに受け取れる() {
    let recorder = write_three();
    let line_counts: Vec<usize> = recorder
        .flushed
        .lock()
        .unwrap()
        .iter()
        .map(|snapshot| snapshot.lines().count())
        .collect();
    assert_eq!(line_counts, vec![1, 2, 3]);
}
