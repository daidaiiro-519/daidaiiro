//! 薄い main。結合は compose が持つ。

fn main() -> std::process::ExitCode {
    semantic_agent_schema_adapters::compose::run_process()
}
