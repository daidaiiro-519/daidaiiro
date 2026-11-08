//! semantic-agent-schema の MCP サーバー（stdio）。CLI と同じユースケースを、ツールとして呼ぶ入口。
//!
//! 標準出力には、MCP のメッセージ以外を 1 バイトも書かない（仕様が禁じている）。
//! ツールの一覧は tools.rs の 1 か所から組み、`#[tool]` マクロは使わない。

mod result;
mod server;
mod tools;

use rmcp::ServiceExt;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args()
        .skip(1)
        .any(|a| a == "--version" || a == "-V")
    {
        println!(
            "{{\"event\":\"version\",\"name\":\"semantic-agent-schema-mcp\",\"version\":\"{}\"}}",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let service = server::Handler.serve(rmcp::transport::stdio()).await?;
    service.waiting().await?;
    Ok(())
}
