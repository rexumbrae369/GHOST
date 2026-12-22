//! Append-only, hash-chained audit log.
//!
//! Each record commits to the previous record's hash:
//! `hash = SHA-256("ghost-audit-v1\0" || seq || ts || prev_hash || compact_json(event))`.
//! Editing or reordering a record breaks every hash after it. Truncating the tail is not
//! detectable from the file alone; anchor `head()` somewhere else if you need that.

use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::AuditError;
use crate::types::now_unix_ms;

pub const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuditEvent {
    RunStarted {
        run_id: String,
        goal: String,
        seed: Option<u64>,
    },
    PlanCreated {
        run_id: String,
        plan_id: String,
        steps: usize,
        attempts: u8,
    },
    PolicyDecision {
        run_id: String,
        step_id: String,
        tool: String,
        decision: String,
        rule: String,
    },
    ApprovalResolved {
        run_id: String,
        step_id: String,
        approved: bool,
    },
    ToolCall {
        run_id: String,
        step_id: String,
        tool: String,
        args: Value,
    },
    ToolResult {
        run_id: String,
        step_id: String,
        ok: bool,
        output_sha256: Option<String>,
        output_bytes: usize,
        error: Option<String>,
    },
    RunFinished {
        run_id: String,
        status: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditRecord {
    pub seq: u64,
    pub ts_unix_ms: u64,
    pub prev_hash: String,
    pub hash: String,
    pub event: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    pub records: u64,
    pub head: String,
}

#[async_trait]
pub trait AuditSink: Send + Sync {
    /// Appends an event. A failure here must stop the caller: no audit, no action.
    async fn append(&self, event: AuditEvent) -> Result<AuditRecord, AuditError>;
}

fn compute_hash(seq: u64, ts: u64, prev: &str, event: &Value) -> Result<String, AuditError> {
    let mut h = Sha256::new();
    h.update(b"ghost-audit-v1\0");
    h.update(seq.to_be_bytes());
    h.update(ts.to_be_bytes());
    h.update(prev.as_bytes());
    h.update(serde_json::to_vec(event)?);
    Ok(hex::encode(h.finalize()))
}

fn make_record(seq: u64, ts: u64, prev: &str, event: &AuditEvent) -> Result<AuditRecord, AuditError> {
    let event = serde_json::to_value(event)?;
    let hash = compute_hash(seq, ts, prev, &event)?;
    Ok(AuditRecord { seq, ts_unix_ms: ts, prev_hash: prev.to_owned(), hash, event })
}

/// Verifies a sequence of records from genesis.
pub fn verify_records<'a>(records: impl IntoIterator<Item = &'a AuditRecord>) -> Result<VerifyReport, AuditError> {
    let mut prev = GENESIS_HASH.to_owned();
    let mut expected_seq = 0u64;
    for r in records {
        if r.seq != expected_seq {
            return Err(AuditError::Tampered { seq: r.seq, reason: format!("expected seq {expected_seq}") });
        }
        if r.prev_hash != prev {
            return Err(AuditError::Tampered { seq: r.seq, reason: "prev_hash does not match".into() });
        }
        let want = compute_hash(r.seq, r.ts_unix_ms, &r.prev_hash, &r.event)?;
        if want != r.hash {
            return Err(AuditError::Tampered { seq: r.seq, reason: "record hash does not match contents".into() });
        }
        prev.clone_from(&r.hash);
        expected_seq += 1;
    }
    Ok(VerifyReport { records: expected_seq, head: prev })
}

/// Verifies a JSONL audit file.
pub fn verify_file(path: impl AsRef<Path>) -> Result<VerifyReport, AuditError> {
    let reader = BufReader::new(File::open(path)?);
    let mut records = Vec::new();
    for (i, line) in reader.lines().enumerate() {
        let line = line?;
        let rec: AuditRecord =
            serde_json::from_str(&line).map_err(|e| AuditError::Corrupt(format!("line {}: {e}", i + 1)))?;
        records.push(rec);
    }
    verify_records(&records)
}

type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// In-memory chain. Mock for tests; also useful for dry runs.
pub struct MemoryAuditSink {
    state: Mutex<Vec<AuditRecord>>,
    clock: Clock,
}

impl std::fmt::Debug for MemoryAuditSink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryAuditSink").finish_non_exhaustive()
    }
}

impl Default for MemoryAuditSink {
    fn default() -> Self {
        Self { state: Mutex::default(), clock: Arc::new(now_unix_ms) }
    }
}

impl MemoryAuditSink {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Fixed timestamps make snapshots stable.
    #[must_use]
    pub fn with_fixed_clock(ts: u64) -> Self {
        Self { state: Mutex::default(), clock: Arc::new(move || ts) }
    }

    #[must_use]
    pub fn records(&self) -> Vec<AuditRecord> {
        self.state.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn verify(&self) -> Result<VerifyReport, AuditError> {
        verify_records(&self.records())
    }

    /// Test hook: replaces the record at `idx`.
    pub fn replace_for_test(&self, idx: usize, rec: AuditRecord) {
        if let Ok(mut g) = self.state.lock() {
            if let Some(slot) = g.get_mut(idx) {
                *slot = rec;
            }
        }
    }
}

#[async_trait]
impl AuditSink for MemoryAuditSink {
    async fn append(&self, event: AuditEvent) -> Result<AuditRecord, AuditError> {
        let mut g = self.state.lock().map_err(|_| AuditError::Corrupt("poisoned lock".into()))?;
        let (seq, prev) = g.last().map_or((0, GENESIS_HASH.to_owned()), |r| (r.seq + 1, r.hash.clone()));
        let rec = make_record(seq, (self.clock)(), &prev, &event)?;
        g.push(rec.clone());
        Ok(rec)
    }
}

#[derive(Debug)]
struct FileState {
    file: File,
    next_seq: u64,
    prev_hash: String,
}

/// JSONL file sink. Opening an existing file verifies the whole chain first and fails closed.
#[derive(Debug, Clone)]
pub struct FileAuditSink {
    path: PathBuf,
    fsync: bool,
    state: Arc<Mutex<FileState>>,
}

impl FileAuditSink {
    /// `fsync = true` calls `sync_data` after every record. That's the default you want in production.
    pub fn open(path: impl AsRef<Path>, fsync: bool) -> Result<Self, AuditError> {
        let path = path.as_ref().to_path_buf();
        let (next_seq, prev_hash) = if path.exists() {
            let rep = verify_file(&path)?;
            (rep.records, rep.head)
        } else {
            (0, GENESIS_HASH.to_owned())
        };
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        Ok(Self { path, fsync, state: Arc::new(Mutex::new(FileState { file, next_seq, prev_hash })) })
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Hash of the newest record. Anchor this outside the node to detect tail truncation.
    #[must_use]
    pub fn head(&self) -> String {
        self.state.lock().map(|s| s.prev_hash.clone()).unwrap_or_default()
    }
}

#[async_trait]
impl AuditSink for FileAuditSink {
    async fn append(&self, event: AuditEvent) -> Result<AuditRecord, AuditError> {
        let state = Arc::clone(&self.state);
        let fsync = self.fsync;
        tokio::task::spawn_blocking(move || {
            let mut s = state.lock().map_err(|_| AuditError::Corrupt("poisoned lock".into()))?;
            let rec = make_record(s.next_seq, now_unix_ms(), &s.prev_hash, &event)?;
            let mut line = serde_json::to_vec(&rec)?;
            line.push(b'\n');
            s.file.write_all(&line)?;
            if fsync {
                s.file.sync_data()?;
            }
            s.next_seq += 1;
            s.prev_hash.clone_from(&rec.hash);
            Ok(rec)
        })
        .await
        .map_err(|e| AuditError::Join(e.to_string()))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(n: u32) -> AuditEvent {
        AuditEvent::RunStarted { run_id: format!("run-{n}"), goal: "g".into(), seed: Some(1) }
    }

    #[tokio::test]
    async fn chain_verifies_and_detects_edits() {
        let sink = MemoryAuditSink::with_fixed_clock(1_700_000_000_000);
        for n in 0..5 {
            sink.append(ev(n)).await.unwrap();
        }
        assert_eq!(sink.verify().unwrap().records, 5);

        let mut tampered = sink.records()[2].clone();
        tampered.event["goal"] = Value::String("something else".into());
        sink.replace_for_test(2, tampered);
        match sink.verify() {
            Err(AuditError::Tampered { seq: 2, .. }) => {}
            other => panic!("expected tamper at seq 2, got {other:?}"),
        }
    }
}
