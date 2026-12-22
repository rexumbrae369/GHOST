#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

use std::os::unix::fs::symlink;

use ghost_core::error::WorkspaceError;
use ghost_core::workspace::{JailedWorkspace, WorkspaceManager};

struct Jail {
    _dir: tempfile::TempDir,
    root: std::path::PathBuf,
    outside: std::path::PathBuf,
    ws: JailedWorkspace,
}

fn jail() -> Jail {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    let outside = dir.path().join("outside");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), "top secret").unwrap();
    let ws = JailedWorkspace::new(&root).unwrap();
    Jail { _dir: dir, root, outside, ws }
}

#[tokio::test]
async fn reads_and_writes_inside() {
    let j = jail();
    j.ws.write("notes/a.txt", b"hi").await.unwrap();
    assert_eq!(j.ws.read("notes/a.txt").await.unwrap(), b"hi");
    let entries = j.ws.list("notes").await.unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "a.txt");
}

#[tokio::test]
async fn symlink_to_outside_dir_is_refused_for_read_write_and_list() {
    let j = jail();
    symlink(&j.outside, j.root.join("evil")).unwrap();
    assert!(matches!(j.ws.read("evil/secret.txt").await, Err(WorkspaceError::Escape(_))));
    assert!(matches!(j.ws.write("evil/planted.txt", b"x").await, Err(WorkspaceError::Escape(_))));
    assert!(matches!(j.ws.list("evil").await, Err(WorkspaceError::Escape(_))));
    assert!(!j.outside.join("planted.txt").exists());
}

#[tokio::test]
async fn symlink_to_outside_file_is_refused() {
    let j = jail();
    symlink(j.outside.join("secret.txt"), j.root.join("link.txt")).unwrap();
    assert!(matches!(j.ws.read("link.txt").await, Err(WorkspaceError::Escape(_))));
    assert!(matches!(j.ws.write("link.txt", b"overwrite").await, Err(WorkspaceError::Escape(_))));
    assert_eq!(std::fs::read_to_string(j.outside.join("secret.txt")).unwrap(), "top secret");
}

#[tokio::test]
async fn dangling_symlink_is_refused_so_writes_cannot_create_the_target() {
    let j = jail();
    symlink(j.outside.join("not-yet.txt"), j.root.join("dangling")).unwrap();
    assert!(matches!(j.ws.write("dangling", b"x").await, Err(WorkspaceError::Escape(_))));
    assert!(!j.outside.join("not-yet.txt").exists());
}

#[tokio::test]
async fn symlink_that_stays_inside_is_fine() {
    let j = jail();
    j.ws.write("real/a.txt", b"inside").await.unwrap();
    symlink(j.root.join("real"), j.root.join("alias")).unwrap();
    assert_eq!(j.ws.read("alias/a.txt").await.unwrap(), b"inside");
}

#[tokio::test]
async fn absolute_and_dotdot_paths_are_refused() {
    let j = jail();
    for p in ["/etc/passwd", "../outside/secret.txt", "a/../../outside/secret.txt"] {
        assert!(matches!(j.ws.read(p).await, Err(WorkspaceError::Escape(_))), "{p}");
    }
}

#[tokio::test]
async fn size_limits_apply() {
    let j = jail();
    let big = vec![0u8; usize::try_from(ghost_core::workspace::MAX_FILE_BYTES).unwrap() + 1];
    assert!(matches!(j.ws.write("big.bin", &big).await, Err(WorkspaceError::TooLarge { .. })));
}

#[tokio::test]
async fn missing_file_is_not_found() {
    let j = jail();
    assert!(matches!(j.ws.read("nope.txt").await, Err(WorkspaceError::NotFound(_))));
}
