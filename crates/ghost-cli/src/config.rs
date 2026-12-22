//! `$GHOST_HOME` layout and `ghost.toml`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("can't find a home directory; set GHOST_HOME or pass --home")]
    NoHome,
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: std::io::Error },
    #[error("{path}: {message}")]
    Parse { path: PathBuf, message: String },
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct AuditCfg {
    /// `fsync` after every audit record. Leave on outside of benchmarks.
    pub fsync: bool,
}
impl Default for AuditCfg {
    fn default() -> Self {
        Self { fsync: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LimitsCfg {
    pub max_tokens: u32,
    pub max_wall_ms: u64,
    pub max_tool_calls: u32,
}
impl Default for LimitsCfg {
    fn default() -> Self {
        let b = ghost_core::Budget::default();
        Self { max_tokens: b.max_tokens, max_wall_ms: b.max_wall_ms, max_tool_calls: b.max_tool_calls }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ShellCfg {
    /// Off by default. Turning it on also needs an allowlist and a policy rule; approval is always required.
    pub enabled: bool,
    /// Absolute paths of programs the model may pick by file name.
    pub allow: Vec<PathBuf>,
    /// Directories the program may write to, in addition to nothing.
    pub write_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct WasmCfg {
    /// Directory of `*.wasm` components, relative to the home dir. Each file stem is a module name.
    pub modules_dir: PathBuf,
}
impl Default for WasmCfg {
    fn default() -> Self {
        Self { modules_dir: PathBuf::from("wasm") }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ProviderCfg {
    /// `mock` or `grpc:/path/to/providers.sock`.
    pub default: String,
}
impl Default for ProviderCfg {
    fn default() -> Self {
        Self { default: "mock".into() }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub audit: AuditCfg,
    pub limits: LimitsCfg,
    pub shell: ShellCfg,
    pub wasm: WasmCfg,
    pub provider: ProviderCfg,
}

pub const DEFAULT_CONFIG: &str = r#"# GHOST configuration. Every key shown here is the default.

[audit]
fsync = true

[limits]
max_tokens = 8192
max_wall_ms = 30000
max_tool_calls = 16

# The shell tool is off. To turn it on: set enabled, list absolute program paths in `allow`,
# and add a rule for "shell" to policy.json. Every call still needs `ghost approve`.
[shell]
enabled = false
allow = []
write_paths = []

[wasm]
modules_dir = "wasm"

[provider]
default = "mock"
"#;

#[derive(Debug, Clone)]
pub struct Home {
    pub root: PathBuf,
}

impl Home {
    pub fn resolve(flag: Option<&Path>) -> Result<Self, ConfigError> {
        if let Some(p) = flag {
            return Ok(Self { root: p.to_path_buf() });
        }
        let home = std::env::var_os("HOME").map(PathBuf::from).filter(|p| !p.as_os_str().is_empty());
        home.map(|h| Self { root: h.join(".ghost") }).ok_or(ConfigError::NoHome)
    }

    #[must_use]
    pub fn config_path(&self) -> PathBuf {
        self.root.join("ghost.toml")
    }
    #[must_use]
    pub fn policy_path(&self) -> PathBuf {
        self.root.join("policy.json")
    }
    #[must_use]
    pub fn audit_path(&self) -> PathBuf {
        self.root.join("audit.jsonl")
    }
    #[must_use]
    pub fn workspace_dir(&self) -> PathBuf {
        self.root.join("workspace")
    }
    #[must_use]
    pub fn socket_path(&self) -> PathBuf {
        self.root.join("run").join("ghost.sock")
    }

    /// Missing file means defaults. A present but invalid file is an error, never silently ignored.
    pub fn load_config(&self) -> Result<Config, ConfigError> {
        let path = self.config_path();
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).map_err(|e| ConfigError::Parse { path, message: e.to_string() }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(source) => Err(ConfigError::Io { path, source }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documented_default_file_parses_to_the_defaults() {
        let c: Config = toml::from_str(DEFAULT_CONFIG).unwrap();
        assert!(c.audit.fsync && !c.shell.enabled);
        assert_eq!(c.limits.max_tool_calls, ghost_core::Budget::default().max_tool_calls);
        assert_eq!(c.provider.default, "mock");
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(toml::from_str::<Config>("[shell]\nenable = true\n").is_err());
    }
}
