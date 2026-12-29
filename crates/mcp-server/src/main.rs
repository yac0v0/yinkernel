//! yinkernel-mcp：stdio MCP server，一个入口统一五平台音乐元数据。
//! 用法：直接作为 MCP server 启动（宿主配置见 docs/MCP-INTEGRATION.md）。

use serde_json::Value;
use std::io::{BufRead, Write};
use yinkernel_mcp::MusicMcp;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let server = MusicMcp::new()?;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let resp = serde_json::json!({"jsonrpc": "2.0", "id": null,
                    "error": {"code": -32700, "message": format!("parse error: {e}")}});
                writeln!(stdout, "{resp}")?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(resp) = server.handle(&req).await {
            // broken pipe（宿主已断开）时安静退出，不 panic
            if writeln!(stdout, "{resp}").is_err() || stdout.flush().is_err() {
                break;
            }
        }
    }
    Ok(())
}
