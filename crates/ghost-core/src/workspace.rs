use std::fs;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum WorkspaceError { #[error("path escapes the workspace")]
    Escape, #[error("workspace I/O failed: {0}")] Io(#[from] std::io::Error) }

#[derive(Clone, Debug)]
pub struct WorkspaceManager { root: PathBuf }
impl WorkspaceManager {
    pub fn new(root: impl Into<PathBuf>) -> Result<Self, WorkspaceError> { let root = root.into(); fs::create_dir_all(&root)?; Ok(Self { root: fs::canonicalize(root)? }) }
    pub fn read(&self, path: impl AsRef<Path>) -> Result<Vec<u8>, WorkspaceError> { Ok(fs::read(self.resolve(path.as_ref())?)?) }
    pub fn write(&self, path: impl AsRef<Path>, contents: &[u8]) -> Result<(), WorkspaceError> { let target = self.resolve(path.as_ref())?; if let Some(parent) = target.parent() { fs::create_dir_all(parent)?; } fs::write(target, contents)?; Ok(()) }
    pub fn list(&self, path: impl AsRef<Path>) -> Result<Vec<PathBuf>, WorkspaceError> { Ok(fs::read_dir(self.resolve(path.as_ref())?)?.map(|entry| entry.map(|item| item.path())).collect::<Result<_, _>>()?) }
    fn resolve(&self, path: &Path) -> Result<PathBuf, WorkspaceError> {
        if path.is_absolute() || path.components().any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_))) { return Err(WorkspaceError::Escape); }
        Ok(self.root.join(path))
    }
}
