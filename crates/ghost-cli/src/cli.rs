//! Command-line definition.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::stack::ProviderSpec;

pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("GHOST_GIT_SHA"), ")");

#[derive(Debug, Parser)]
#[command(name = "ghost", version = VERSION, about = "Generative plans, sandboxed execution, local-first routing.", propagate_version = true)]
pub struct Cli {
    /// Directory holding config, policy, workspace and the audit log.
    #[arg(long, global = true, env = "GHOST_HOME", value_name = "DIR")]
    pub home: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create the home directory with a default config and policy.
    Init(InitArgs),
    /// Plan and execute a goal.
    Run(RunArgs),
    /// Serve the data plane on a Unix socket for the gateway and CLI clients.
    Serve(ServeArgs),
    /// Approve or reject a high-risk step on a running `ghost serve`.
    Approve(ApproveArgs),
    /// List steps waiting for approval on a running `ghost serve`.
    Approvals(ConnectArgs),
    /// Show what happened in a run, from the audit log.
    Trace(TraceArgs),
    /// Audit log commands.
    #[command(subcommand)]
    Audit(AuditCmd),
    /// List registered tools with their risk and sandbox tier.
    Tools(ToolsArgs),
    /// Check kernel sandbox support and run the escape probes.
    Doctor(DoctorArgs),
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// Overwrite files that already exist.
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum PrivacyArg {
    Public,
    Sensitive,
    Secret,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    /// What you want done, in plain words.
    pub goal: String,
    /// `mock` or `grpc:/path/to/providers.sock`. Defaults to `provider.default` in ghost.toml.
    #[arg(long)]
    pub provider: Option<ProviderSpec>,
    /// Makes the plan id and run id reproducible.
    #[arg(long)]
    pub seed: Option<u64>,
    #[arg(long, value_enum, default_value = "public")]
    pub privacy: PrivacyArg,
    #[arg(long)]
    pub max_tokens: Option<u32>,
    #[arg(long)]
    pub max_wall_ms: Option<u64>,
    #[arg(long)]
    pub max_tool_calls: Option<u32>,
    /// Use this directory as the workspace instead of `<home>/workspace`.
    #[arg(long, value_name = "DIR")]
    pub workspace: Option<PathBuf>,
    /// Run on a `ghost serve` at this socket instead of in-process.
    #[arg(long, value_name = "SOCK")]
    pub connect: Option<PathBuf>,
    /// Print events and the result as JSON lines.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ServeArgs {
    /// Socket path. Defaults to `<home>/run/ghost.sock`.
    #[arg(long, value_name = "SOCK")]
    pub socket: Option<PathBuf>,
    #[arg(long)]
    pub provider: Option<ProviderSpec>,
    /// Address for `/metrics` and `/healthz`.
    #[arg(long, default_value = "127.0.0.1:9464")]
    pub metrics_addr: std::net::SocketAddr,
    /// OTLP gRPC endpoint for traces. Needs a build with the `otlp` feature.
    #[arg(long, env = "OTEL_EXPORTER_OTLP_ENDPOINT")]
    pub otlp_endpoint: Option<String>,
    /// Log filter, `RUST_LOG` syntax.
    #[arg(long, default_value = "info")]
    pub log: String,
}

#[derive(Debug, Args)]
pub struct ConnectArgs {
    /// Socket of the running `ghost serve`. Defaults to `<home>/run/ghost.sock`.
    #[arg(long, value_name = "SOCK")]
    pub connect: Option<PathBuf>,
}

#[derive(Debug, Args)]
pub struct ApproveArgs {
    pub run_id: String,
    pub step_id: String,
    /// Reject instead of approving.
    #[arg(long)]
    pub reject: bool,
    #[command(flatten)]
    pub conn: ConnectArgs,
}

#[derive(Debug, Args)]
pub struct TraceArgs {
    /// Run id, or a unique prefix of one.
    pub run_id: String,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum AuditCmd {
    /// Check the hash chain. Exits 1 if anything was edited, reordered or removed.
    Verify {
        /// Verify this file instead of `<home>/audit.jsonl`.
        #[arg(long)]
        file: Option<PathBuf>,
    },
}

#[derive(Debug, Args)]
pub struct ToolsArgs {
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    #[arg(long)]
    pub json: bool,
}
