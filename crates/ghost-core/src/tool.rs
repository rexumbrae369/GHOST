//! The `Tool` trait, a schema-validating registry, and the built-in pure and jailed tools.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_trait::async_trait;
use jsonschema::Validator;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::calc;
use crate::error::ToolError;
use crate::types::{Risk, SandboxTier};
use crate::workspace::WorkspaceManager;

pub struct ToolContext {
    pub run_id: String,
    pub workspace: Arc<dyn WorkspaceManager>,
}

impl std::fmt::Debug for ToolContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolContext").field("run_id", &self.run_id).finish_non_exhaustive()
    }
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    /// JSON Schema for `args`.
    fn schema(&self) -> Value;
    fn risk(&self) -> Risk;
    fn sandbox_tier(&self) -> SandboxTier;
    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<Value, ToolError>;
}

/// What the planner shows the model about a tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub risk: Risk,
    pub sandbox: SandboxTier,
    pub schema: Value,
}

struct Entry {
    tool: Arc<dyn Tool>,
    validator: Validator,
}

#[derive(Default)]
pub struct ToolRegistry {
    tools: BTreeMap<String, Entry>,
}

impl std::fmt::Debug for ToolRegistry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.tools.keys()).finish()
    }
}

impl ToolRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registry with `workspace.{read,write,list}` and `calc`.
    #[must_use]
    pub fn with_builtin() -> Self {
        let mut r = Self::new();
        for t in [
            Arc::new(WorkspaceRead) as Arc<dyn Tool>,
            Arc::new(WorkspaceWrite),
            Arc::new(WorkspaceList),
            Arc::new(Calc),
        ] {
            // Built-in schemas are generated from derive(JsonSchema); failure here is a build bug.
            if let Err(e) = r.register(t) {
                tracing::error!(error = %e, "built-in tool failed to register");
            }
        }
        r
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<(), String> {
        let name = tool.name().to_owned();
        if self.tools.contains_key(&name) {
            return Err(format!("tool {name} is already registered"));
        }
        let validator =
            jsonschema::validator_for(&tool.schema()).map_err(|e| format!("schema for {name} is invalid: {e}"))?;
        self.tools.insert(name, Entry { tool, validator });
        Ok(())
    }

    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Arc<dyn Tool>> {
        self.tools.get(name).map(|e| &e.tool)
    }

    /// Validates `args` against the tool's schema. Error strings are clipped.
    pub fn validate_args(&self, name: &str, args: &Value) -> Result<(), Vec<String>> {
        let Some(e) = self.tools.get(name) else {
            return Err(vec![format!("unknown tool {name:?}")]);
        };
        let errs: Vec<String> = e
            .validator
            .iter_errors(args)
            .take(8)
            .map(|err| clip(&format!("{name}.args{}: {err}", err.instance_path())))
            .collect();
        if errs.is_empty() {
            Ok(())
        } else {
            Err(errs)
        }
    }

    #[must_use]
    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools
            .values()
            .map(|e| ToolSpec {
                name: e.tool.name().to_owned(),
                risk: e.tool.risk(),
                sandbox: e.tool.sandbox_tier(),
                schema: e.tool.schema(),
            })
            .collect()
    }
}

pub(crate) fn clip(s: &str) -> String {
    const MAX: usize = 200;
    if s.chars().count() <= MAX {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(MAX).collect();
        t.push('…');
        t
    }
}

fn schema_of<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or_else(|_| json!({}))
}

fn parse_args<T: for<'de> Deserialize<'de>>(args: Value) -> Result<T, ToolError> {
    serde_json::from_value(args).map_err(|e| ToolError::InvalidArgs(e.to_string()))
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct PathArgs {
    #[schemars(length(min = 1, max = 1024))]
    path: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default = "dot")]
    #[schemars(length(min = 1, max = 1024))]
    path: String,
}

fn dot() -> String {
    ".".into()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    #[schemars(length(min = 1, max = 1024))]
    path: String,
    contents: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CalcArgs {
    #[schemars(length(min = 1, max = 1024))]
    expr: String,
}

#[derive(Debug, Clone, Copy)]
pub struct WorkspaceRead;

#[async_trait]
impl Tool for WorkspaceRead {
    fn name(&self) -> &str {
        "workspace.read"
    }
    fn schema(&self) -> Value {
        schema_of::<PathArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Jail
    }
    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: PathArgs = parse_args(args)?;
        let bytes = ctx.workspace.read(&a.path).await?;
        let contents = String::from_utf8(bytes).map_err(|_| ToolError::Failed("file is not valid UTF-8".into()))?;
        Ok(json!({ "path": a.path, "bytes": contents.len(), "contents": contents }))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WorkspaceWrite;

#[async_trait]
impl Tool for WorkspaceWrite {
    fn name(&self) -> &str {
        "workspace.write"
    }
    fn schema(&self) -> Value {
        schema_of::<WriteArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Jail
    }
    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: WriteArgs = parse_args(args)?;
        ctx.workspace.write(&a.path, a.contents.as_bytes()).await?;
        Ok(json!({ "path": a.path, "bytes": a.contents.len() }))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct WorkspaceList;

#[async_trait]
impl Tool for WorkspaceList {
    fn name(&self) -> &str {
        "workspace.list"
    }
    fn schema(&self) -> Value {
        schema_of::<ListArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Jail
    }
    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: ListArgs = parse_args(args)?;
        let entries = ctx.workspace.list(&a.path).await?;
        Ok(json!({ "path": a.path, "entries": entries }))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Calc;

#[async_trait]
impl Tool for Calc {
    fn name(&self) -> &str {
        "calc"
    }
    fn schema(&self) -> Value {
        schema_of::<CalcArgs>()
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Pure
    }
    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        let a: CalcArgs = parse_args(args)?;
        let result = calc::eval(&a.expr).map_err(|e| ToolError::Failed(e.to_string()))?;
        Ok(json!({ "expr": a.expr, "result": result }))
    }
}

/// Test double: echoes its arguments back, with a configurable name and risk.
#[derive(Debug, Clone)]
pub struct EchoTool {
    pub name: String,
    pub risk: Risk,
}

impl EchoTool {
    #[must_use]
    pub fn new(name: &str, risk: Risk) -> Self {
        Self { name: name.into(), risk }
    }
}

#[async_trait]
impl Tool for EchoTool {
    fn name(&self) -> &str {
        &self.name
    }
    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }
    fn risk(&self) -> Risk {
        self.risk
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Pure
    }
    async fn execute(&self, _ctx: &ToolContext, args: Value) -> Result<Value, ToolError> {
        Ok(args)
    }
}

/// Test double: sleeps, then succeeds. For timeout and wall-clock tests.
#[derive(Debug, Clone)]
pub struct SlowTool {
    pub delay: std::time::Duration,
}

#[async_trait]
impl Tool for SlowTool {
    fn name(&self) -> &str {
        "test.slow"
    }
    fn schema(&self) -> Value {
        json!({ "type": "object" })
    }
    fn risk(&self) -> Risk {
        Risk::Low
    }
    fn sandbox_tier(&self) -> SandboxTier {
        SandboxTier::Pure
    }
    async fn execute(&self, _ctx: &ToolContext, _args: Value) -> Result<Value, ToolError> {
        tokio::time::sleep(self.delay).await;
        Ok(json!({ "slept_ms": u64::try_from(self.delay.as_millis()).unwrap_or(u64::MAX) }))
    }
}
