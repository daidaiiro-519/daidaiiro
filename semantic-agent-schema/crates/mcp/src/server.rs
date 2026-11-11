//! ServerHandler。ツールの呼び出しを、CLI と同じユースケースの実行にする。

use std::io;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    ListToolsResult, PaginatedRequestParams, ServerCapabilities, ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler};
use semantic_agent_schema_adapters::compose::Surface;
use semantic_agent_schema_adapters::compose::run_arguments;
use semantic_agent_schema_adapters::output::Output;
use serde_json::{Map, Value};

use crate::result::outcome_of;
use crate::tools::{self, TOOLS, ToolSpec};

pub struct Handler;

impl ServerHandler for Handler {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "semantic-agent-schema-mcp",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(
                "JSON ドキュメントを、JSON Schema と x-prompt に従って作る ・ 直す ・ 検証する ・ 判定する ・ 描く。操作ごとに、変更の理由と判定を記録する",
            )
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let listed = TOOLS
            .iter()
            .map(|tool| Tool::new(tool.name, tool.description(), tool.input_schema()))
            .collect();
        Ok(ListToolsResult::with_all_items(listed))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let Some(tool) = tools::find(&request.name) else {
            return Err(McpError::invalid_params(
                format!("そのツールは無い: {}", request.name),
                None,
            ));
        };
        let given = request.arguments.unwrap_or_default();
        // ユースケースは同期で、ファイルと SQLite に触る。待ちの外で動かす。
        let lines = tokio::task::spawn_blocking(move || execute(tool, &given))
            .await
            .map_err(|error| McpError::internal_error(error.to_string(), None))?;
        let outcome = outcome_of(&lines);
        let content = outcome.texts.into_iter().map(ContentBlock::text).collect();
        let result = if outcome.is_error {
            CallToolResult::error(content)
        } else {
            CallToolResult::success(content)
        };
        Ok(result.into())
    }
}

/// ツールの引数を引数の JSON に直し、CLI と同じ検査と実行に通す。書かれたイベントの行を返す。
fn execute(tool: &ToolSpec, given: &Map<String, Value>) -> String {
    let arguments = tool.arguments(given);
    let mut buffer: Vec<u8> = Vec::new();
    let cwd = std::env::current_dir().unwrap_or_default();
    // "-"（標準入力から読む）は、標準入力が MCP のメッセージなので読まない。空の入力にする。
    run_arguments(
        &arguments,
        Surface::Mcp,
        &cwd,
        &mut io::empty(),
        &mut Output::new(&mut buffer),
    );
    String::from_utf8_lossy(&buffer).into_owned()
}
