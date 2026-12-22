//! `Tool` implementations backed by the sandbox: `shell` here, `wasm.run` in `wasm_tool`.

use std::path::PathBuf;
use std::time::Duration;

use async_trait::async_trait;
use ghost_core::error::ToolError;
use ghost_core::tool::{Tool, ToolContext};
use ghost_core::types::{Risk, SandboxTier};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::AsyncReadExt;

use crate::native::{sandboxed_command, NativeProfile};
#[cfg(feature = "wasm")]
pub use crate::wasm_tool::WasmRun;

fn schema_of<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShellArgs {
    /// Program name from the operator's allowlist. No shell parsing happens.
    #[schemars(length(min = 1, max = 128))]
    program: String,
    #[serde(default)]
    #[schemars(length(max = 32))]
    args: Vec<String>,
}

/// `shell`: runs an allowlisted program under the native sandbox. Disabled unless the
/// operator constructs it. Risk is high, so policy always routes it through approval.
#[derive(Debug)]
pub struct Shell {
    allow: Vec<PathBuf>,
    profile: NativeProfile,
    timeout: Duration,
    max_output: usize,
}

impl Shell {
    /// `allow` holds absolute paths. The model picks by file name, never by path.
    #[must_use]
    pub fn new(allow: Vec<PathBuf>, profile: NativeProfile) -> Self {
        Self { allow, profile, timeout: Duration::from_secs(10), max_output: 64 * 1024 }
    }

    fn resolve(&self, name: &str) -> Option<&PathBuf> {
        if name.contains('/') {
            return None;
        }
        self.allow.iter().find(|p| p.file_name().is_some_and(|f| f == name))
    }
}

#[async_trait]
impl Tool for Shell {
    fn name(&self) -> &str {
        "shell"
    }
    fn schema(&self) -> Value {
        schema_of::<ShellArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::High
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Native
    }
    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: ShellArgs = serde_json::from_value(args).map_err(|e| ToolError::InvalidArgs(e.to_string()))?;
        let program = self
            .resolve(&a.program)
            .ok_or_else(|| ToolError::InvalidArgs(format!("{:?} is not on the shell allowlist", a.program)))?;
        let cmd = sandboxed_command(&self.profile, program, &a.args).map_err(|e| ToolError::Failed(e.to_string()))?;
        let mut cmd = tokio::process::Command::from(cmd);
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        let mut child = cmd.spawn().map_err(|e| ToolError::Failed(format!("spawn: {e}")))?;
        let mut stdout = child.stdout.take().ok_or_else(|| ToolError::Failed("no stdout".into()))?;
        let mut stderr = child.stderr.take().ok_or_else(|| ToolError::Failed("no stderr".into()))?;
        let cap = self.max_output as u64;

        let run = async {
            let mut out = Vec::new();
            let mut err = Vec::new();
            let mut out_r = (&mut stdout).take(cap);
            let mut err_r = (&mut stderr).take(cap);
            let (a, b) = tokio::join!(out_r.read_to_end(&mut out), err_r.read_to_end(&mut err));
            a.and(b).map_err(|e| ToolError::Failed(e.to_string()))?;
            let status = child.wait().await.map_err(|e| ToolError::Failed(e.to_string()))?;
            Ok::<_, ToolError>((status, out, err))
        };
        let (status, out, err) = tokio::time::timeout(self.timeout, run).await.map_err(|_| ToolError::Timeout)??;
        if status.code() == Some(125) {
            return Err(ToolError::Failed(format!("sandbox setup failed: {}", String::from_utf8_lossy(&err).trim())));
        }
        Ok(json!({
            "exit_code": status.code(),
            "stdout": String::from_utf8_lossy(&out),
            "stderr": String::from_utf8_lossy(&err),
        }))
    }
}
