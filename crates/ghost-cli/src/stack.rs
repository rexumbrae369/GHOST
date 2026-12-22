//! Builds a runnable engine from `$GHOST_HOME`.

use std::io::IsTerminal;
use std::path::PathBuf;
use std::sync::Arc;

use async_trait::async_trait;
use ghost_core::executor::ApprovalRequest;
use ghost_core::{
    Approver, ChannelApprover, DefaultExecutor, Engine, EventBus, FileAuditSink, InProcBus, JailedWorkspace,
    MockProvider, ModelProvider, PolicyEngine, RulePolicy, SchemaPlanner, ToolRegistry,
};
use ghost_sandbox::native::{system_read_paths, NativeProfile};
use ghost_sandbox::tools::{Shell, WasmRun};
use ghost_sandbox::{WasmHost, WasmLimits};

use crate::config::{Config, ConfigError, Home};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderSpec {
    Mock,
    Grpc(PathBuf),
}

impl std::str::FromStr for ProviderSpec {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "mock" => Ok(Self::Mock),
            _ => s
                .strip_prefix("grpc:")
                .filter(|p| !p.is_empty())
                .map(|p| Self::Grpc(PathBuf::from(p)))
                .ok_or_else(|| format!("unknown provider {s:?}; use `mock` or `grpc:/path/to/providers.sock`")),
        }
    }
}

/// Asks on the terminal. Without a terminal the answer is no.
#[derive(Debug, Default)]
pub struct TtyApprover;

#[async_trait]
impl Approver for TtyApprover {
    async fn approve(&self, req: &ApprovalRequest) -> bool {
        if !std::io::stdin().is_terminal() {
            eprintln!(
                "approval needed for {} (step {}) but stdin isn't a terminal; rejecting. Use `ghost serve` and `ghost approve`.",
                req.tool, req.step_id
            );
            return false;
        }
        eprintln!("\napproval needed: {} (step {}), rule {}: {}", req.tool, req.step_id, req.rule, req.reason);
        eprintln!("  args: {}", req.args);
        eprint!("approve? [y/N] ");
        tokio::task::spawn_blocking(|| {
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).is_ok() && matches!(line.trim(), "y" | "Y" | "yes")
        })
        .await
        .unwrap_or(false)
    }
}

pub struct Stack {
    pub engine: Arc<Engine>,
    pub bus: Arc<InProcBus>,
}

impl std::fmt::Debug for Stack {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stack").finish_non_exhaustive()
    }
}

pub fn load_policy(home: &Home) -> Result<RulePolicy, ConfigError> {
    let path = home.policy_path();
    match std::fs::read_to_string(&path) {
        Ok(text) => RulePolicy::from_json(&text).map_err(|e| ConfigError::Parse { path, message: e.to_string() }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(RulePolicy::baseline()),
        Err(source) => Err(ConfigError::Io { path, source }),
    }
}

pub fn build_tools(home: &Home, cfg: &Config) -> Result<Arc<ToolRegistry>, ConfigError> {
    let mut tools = ToolRegistry::with_builtin();
    let bad = |m: String| ConfigError::Invalid(m);

    if cfg.shell.enabled {
        if cfg.shell.allow.is_empty() {
            return Err(bad("shell.enabled is true but shell.allow is empty".into()));
        }
        if let Some(p) = cfg.shell.allow.iter().find(|p| !p.is_absolute()) {
            return Err(bad(format!("shell.allow entries must be absolute paths: {}", p.display())));
        }
        let helper = ghost_sandbox::native::helper_path();
        if !helper.exists() && helper.components().count() > 1 {
            return Err(bad(format!("ghost-sandbox-exec not found at {}", helper.display())));
        }
        let profile = NativeProfile {
            read_paths: system_read_paths(),
            write_paths: cfg.shell.write_paths.clone(),
            ..NativeProfile::default()
        };
        tools.register(Arc::new(Shell::new(cfg.shell.allow.clone(), profile))).map_err(bad)?;
    }

    let dir = home.root.join(&cfg.wasm.modules_dir);
    if dir.is_dir() {
        let host = WasmHost::new(WasmLimits::default()).map_err(|e| bad(e.to_string()))?;
        let mut run = WasmRun::new(host);
        let mut n = 0;
        let mut entries: Vec<_> = std::fs::read_dir(&dir)
            .map_err(|source| ConfigError::Io { path: dir.clone(), source })?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "wasm"))
            .collect();
        entries.sort();
        for p in entries {
            let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
            let bytes = std::fs::read(&p).map_err(|source| ConfigError::Io { path: p.clone(), source })?;
            run.register(&name, &bytes).map_err(|e| bad(format!("{}: {e}", p.display())))?;
            n += 1;
        }
        if n > 0 {
            tools.register(Arc::new(run)).map_err(bad)?;
        }
    }
    Ok(Arc::new(tools))
}

pub async fn build_provider(spec: &ProviderSpec) -> Result<Arc<dyn ModelProvider>, ConfigError> {
    match spec {
        ProviderSpec::Mock => Ok(Arc::new(MockProvider::heuristic())),
        ProviderSpec::Grpc(sock) => {
            let ch = ghost_ipc::connect_uds(sock)
                .await
                .map_err(|e| ConfigError::Invalid(format!("can't reach providers at {}: {e}", sock.display())))?;
            Ok(Arc::new(ghost_ipc::GrpcProvider::new(ch, "providers")))
        }
    }
}

pub struct BuildOptions {
    pub provider: ProviderSpec,
    pub approver: Arc<dyn Approver>,
    /// Overrides `<home>/workspace`.
    pub workspace: Option<PathBuf>,
}

pub async fn build(home: &Home, cfg: &Config, opts: BuildOptions) -> Result<Stack, ConfigError> {
    std::fs::create_dir_all(&home.root).map_err(|source| ConfigError::Io { path: home.root.clone(), source })?;
    let ws_dir = opts.workspace.unwrap_or_else(|| home.workspace_dir());
    std::fs::create_dir_all(&ws_dir).map_err(|source| ConfigError::Io { path: ws_dir.clone(), source })?;
    let workspace = JailedWorkspace::new(&ws_dir).map_err(|e| ConfigError::Invalid(e.to_string()))?;

    let audit = Arc::new(
        FileAuditSink::open(home.audit_path(), cfg.audit.fsync)
            .map_err(|e| ConfigError::Invalid(format!("audit log {}: {e}", home.audit_path().display())))?,
    );
    let tools = build_tools(home, cfg)?;
    let policy = Arc::new(load_policy(home)?);
    let bus = Arc::new(InProcBus::new(1024));
    let provider = build_provider(&opts.provider).await?;
    let planner = Arc::new(SchemaPlanner::new(provider, tools.clone()).map_err(ConfigError::Invalid)?);
    let executor = Arc::new(DefaultExecutor::new(
        tools.clone(),
        policy.clone() as Arc<dyn PolicyEngine>,
        opts.approver,
        audit.clone(),
        Arc::new(workspace),
    ));
    let engine = Arc::new(Engine::new(planner, executor, audit, bus.clone() as Arc<dyn EventBus>));
    Ok(Stack { engine, bus })
}

/// For `serve`: the approver the gRPC `Approve` RPC resolves.
#[must_use]
pub fn channel_approver() -> Arc<ChannelApprover> {
    Arc::new(ChannelApprover::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_specs_parse() {
        assert_eq!("mock".parse::<ProviderSpec>().unwrap(), ProviderSpec::Mock);
        assert_eq!("grpc:/run/p.sock".parse::<ProviderSpec>().unwrap(), ProviderSpec::Grpc("/run/p.sock".into()));
        assert!("grpc:".parse::<ProviderSpec>().is_err());
        assert!("openai".parse::<ProviderSpec>().is_err());
    }
}
