//! Jailed path operations.
//!
//! The lexical rules here are the first layer. Landlock (in `ghost-sandbox`) is the
//! second: it covers the TOCTOU window between the symlink walk and the open.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::error::WorkspaceError;

pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_PATH_BYTES: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DirEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[async_trait]
pub trait WorkspaceManager: Send + Sync {
    async fn read(&self, rel: &str) -> Result<Vec<u8>, WorkspaceError>;
    async fn write(&self, rel: &str, data: &[u8]) -> Result<(), WorkspaceError>;
    async fn list(&self, rel: &str) -> Result<Vec<DirEntry>, WorkspaceError>;
}

/// Splits a relative path into components, rejecting anything that could leave the jail.
///
/// Rejected: empty paths, NUL, backslashes, absolute paths, and any `..` component
/// (even when it would stay inside). `.` and empty components are dropped.
/// An empty result means "the workspace root".
pub fn normalize_rel(rel: &str) -> Result<Vec<String>, WorkspaceError> {
    if rel.is_empty() {
        return Err(WorkspaceError::Invalid("empty path".into()));
    }
    if rel.len() > MAX_PATH_BYTES {
        return Err(WorkspaceError::Invalid(format!("path longer than {MAX_PATH_BYTES} bytes")));
    }
    if rel.contains('\0') {
        return Err(WorkspaceError::Invalid("NUL byte in path".into()));
    }
    if rel.contains('\\') {
        return Err(WorkspaceError::Invalid("backslash in path".into()));
    }
    if rel.starts_with('/') {
        return Err(WorkspaceError::Escape(rel.into()));
    }
    let mut out = Vec::new();
    for comp in rel.split('/') {
        match comp {
            "" | "." => {}
            ".." => return Err(WorkspaceError::Escape(rel.into())),
            c => out.push(c.to_owned()),
        }
    }
    Ok(out)
}

fn require_file_path(rel: &str) -> Result<Vec<String>, WorkspaceError> {
    let comps = normalize_rel(rel)?;
    if comps.is_empty() {
        return Err(WorkspaceError::Invalid(format!("{rel:?} does not name a file")));
    }
    Ok(comps)
}

/// A workspace rooted at a real directory.
#[derive(Debug, Clone)]
pub struct JailedWorkspace {
    root: PathBuf,
}

impl JailedWorkspace {
    /// `root` must exist. It's canonicalized once, up front.
    pub fn new(root: impl AsRef<Path>) -> Result<Self, WorkspaceError> {
        let root = std::fs::canonicalize(root.as_ref())?;
        Ok(Self { root })
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Resolves components against the root, following symlinks that exist and
    /// rejecting any that land outside. Dangling symlinks are rejected, because
    /// writing through one would create the target outside the jail.
    pub fn resolve(&self, comps: &[String]) -> Result<PathBuf, WorkspaceError> {
        let mut cur = self.root.clone();
        for (i, c) in comps.iter().enumerate() {
            let next = cur.join(c);
            match std::fs::symlink_metadata(&next) {
                Ok(md) if md.file_type().is_symlink() => {
                    let real = std::fs::canonicalize(&next)
                        .map_err(|_| WorkspaceError::Escape(format!("dangling symlink at {c}")))?;
                    if !real.starts_with(&self.root) {
                        return Err(WorkspaceError::Escape(format!("symlink {c} leaves the workspace")));
                    }
                    cur = real;
                }
                Ok(_) => cur = next,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    for rest in &comps[i..] {
                        cur.push(rest);
                    }
                    return Ok(cur);
                }
                Err(e) => return Err(e.into()),
            }
        }
        Ok(cur)
    }
}

#[async_trait]
impl WorkspaceManager for JailedWorkspace {
    async fn read(&self, rel: &str) -> Result<Vec<u8>, WorkspaceError> {
        let path = self.resolve(&require_file_path(rel)?)?;
        let md = tokio::fs::metadata(&path).await.map_err(|e| map_not_found(e, rel))?;
        if md.is_dir() {
            return Err(WorkspaceError::Invalid(format!("{rel} is a directory")));
        }
        if md.len() > MAX_FILE_BYTES {
            return Err(WorkspaceError::TooLarge { size: md.len(), limit: MAX_FILE_BYTES });
        }
        tokio::fs::read(&path).await.map_err(|e| map_not_found(e, rel))
    }

    async fn write(&self, rel: &str, data: &[u8]) -> Result<(), WorkspaceError> {
        let size = data.len() as u64;
        if size > MAX_FILE_BYTES {
            return Err(WorkspaceError::TooLarge { size, limit: MAX_FILE_BYTES });
        }
        let path = self.resolve(&require_file_path(rel)?)?;
        if let Ok(md) = tokio::fs::metadata(&path).await {
            if md.is_dir() {
                return Err(WorkspaceError::Invalid(format!("{rel} is a directory")));
            }
        }
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        tokio::fs::write(&path, data).await?;
        Ok(())
    }

    async fn list(&self, rel: &str) -> Result<Vec<DirEntry>, WorkspaceError> {
        let path = self.resolve(&normalize_rel(rel)?)?;
        let mut rd = tokio::fs::read_dir(&path).await.map_err(|e| map_not_found(e, rel))?;
        let mut out = Vec::new();
        while let Some(e) = rd.next_entry().await? {
            let md = e.metadata().await?;
            out.push(DirEntry {
                name: e.file_name().to_string_lossy().into_owned(),
                is_dir: md.is_dir(),
                size: if md.is_dir() { 0 } else { md.len() },
            });
        }
        out.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(out)
    }
}

fn map_not_found(e: std::io::Error, rel: &str) -> WorkspaceError {
    if e.kind() == std::io::ErrorKind::NotFound {
        WorkspaceError::NotFound(rel.into())
    } else {
        WorkspaceError::Io(e)
    }
}

/// In-memory workspace with the same path rules. Used by tests and by `--provider mock` dry runs.
#[derive(Debug, Default)]
pub struct MemoryWorkspace {
    files: Mutex<BTreeMap<String, Vec<u8>>>,
}

impl MemoryWorkspace {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn snapshot(&self) -> BTreeMap<String, Vec<u8>> {
        self.files.lock().map(|g| g.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl WorkspaceManager for MemoryWorkspace {
    async fn read(&self, rel: &str) -> Result<Vec<u8>, WorkspaceError> {
        let key = require_file_path(rel)?.join("/");
        let g = self.files.lock().map_err(|_| WorkspaceError::Invalid("poisoned".into()))?;
        g.get(&key).cloned().ok_or_else(|| WorkspaceError::NotFound(rel.into()))
    }

    async fn write(&self, rel: &str, data: &[u8]) -> Result<(), WorkspaceError> {
        let size = data.len() as u64;
        if size > MAX_FILE_BYTES {
            return Err(WorkspaceError::TooLarge { size, limit: MAX_FILE_BYTES });
        }
        let key = require_file_path(rel)?.join("/");
        let mut g = self.files.lock().map_err(|_| WorkspaceError::Invalid("poisoned".into()))?;
        g.insert(key, data.to_vec());
        Ok(())
    }

    async fn list(&self, rel: &str) -> Result<Vec<DirEntry>, WorkspaceError> {
        let prefix = normalize_rel(rel)?.join("/");
        let g = self.files.lock().map_err(|_| WorkspaceError::Invalid("poisoned".into()))?;
        let mut seen: BTreeMap<String, DirEntry> = BTreeMap::new();
        for (k, v) in g.iter() {
            let rest = if prefix.is_empty() {
                k.as_str()
            } else if let Some(r) = k.strip_prefix(&format!("{prefix}/")) {
                r
            } else {
                continue;
            };
            match rest.split_once('/') {
                Some((dir, _)) => {
                    seen.entry(dir.to_owned()).or_insert(DirEntry { name: dir.to_owned(), is_dir: true, size: 0 });
                }
                None => {
                    seen.insert(
                        rest.to_owned(),
                        DirEntry { name: rest.to_owned(), is_dir: false, size: v.len() as u64 },
                    );
                }
            }
        }
        Ok(seen.into_values().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_escapes() {
        for bad in ["/etc/passwd", "../x", "a/../../x", "a/..", "..", "a\\b", "a\0b", ""] {
            assert!(normalize_rel(bad).is_err(), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn normalize_drops_dots_and_empty_components() {
        assert_eq!(normalize_rel("./a//b/./c").unwrap(), ["a", "b", "c"]);
        assert!(normalize_rel(".").unwrap().is_empty());
    }
}
