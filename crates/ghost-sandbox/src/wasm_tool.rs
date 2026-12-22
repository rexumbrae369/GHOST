//! `wasm.run`: runs a pre-registered component. Models can't supply code, only pick a module.

use std::sync::Arc;

use async_trait::async_trait;
use ghost_core::error::ToolError;
use ghost_core::tool::{Tool, ToolContext};
use ghost_core::types::{Risk, SandboxTier};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::wasm::{WasmError, WasmHost, WasmModule};

fn schema_of<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WasmArgs {
    /// Name of a module the operator registered.
    #[schemars(length(min = 1, max = 64), regex(pattern = r"^[a-z][a-z0-9_-]*$"))]
    module: String,
    #[schemars(length(max = 1048576))]
    input: String,
}

/// `wasm.run`: runs a pre-registered component. Models can't supply code, only pick a module.
pub struct WasmRun {
    host: Arc<WasmHost>,
    modules: std::collections::BTreeMap<String, WasmModule>,
}

impl std::fmt::Debug for WasmRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmRun").field("modules", &self.modules.keys().collect::<Vec<_>>()).finish_non_exhaustive()
    }
}

impl WasmRun {
    #[must_use]
    pub fn new(host: Arc<WasmHost>) -> Self {
        Self { host, modules: std::collections::BTreeMap::new() }
    }

    pub fn register(&mut self, name: &str, wasm: &[u8]) -> Result<(), WasmError> {
        let m = self.host.compile(wasm)?;
        self.modules.insert(name.to_owned(), m);
        Ok(())
    }
}

#[async_trait]
impl Tool for WasmRun {
    fn name(&self) -> &str {
        "wasm.run"
    }
    fn schema(&self) -> Value {
        schema_of::<WasmArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::Medium
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Wasm
    }
    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: WasmArgs = serde_json::from_value(args).map_err(|e| ToolError::InvalidArgs(e.to_string()))?;
        let module = self
            .modules
            .get(&a.module)
            .cloned()
            .ok_or_else(|| ToolError::InvalidArgs(format!("no WASM module named {:?}", a.module)))?;
        let host = Arc::clone(&self.host);
        let out = tokio::task::spawn_blocking(move || host.run(&module, &a.input))
            .await
            .map_err(|e| ToolError::Failed(format!("wasm task: {e}")))?;
        match out {
            Ok(s) => Ok(json!({ "output": s })),
            Err(WasmError::Deadline(_)) => Err(ToolError::Timeout),
            Err(e) => Err(ToolError::Failed(e.to_string())),
        }
    }
}
