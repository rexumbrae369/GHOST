use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct AuditEntry {
    pub sequence: u64,
    pub timestamp_unix_ms: u64,
    pub kind: String,
    pub payload: serde_json::Value,
    pub previous_hash: String,
    pub hash: String,
}

#[derive(Debug, Default)]
pub struct AuditLog { entries: Vec<AuditEntry> }

#[derive(Debug, Error, PartialEq, Eq)]
pub enum AuditVerificationError {
    #[error("entry {sequence} has an unexpected sequence number")]
    Sequence { sequence: u64 },
    #[error("entry {sequence} does not link to its predecessor")]
    PreviousHash { sequence: u64 },
    #[error("entry {sequence} has an invalid hash")]
    Hash { sequence: u64 },
}

impl AuditLog {
    pub fn append(&mut self, timestamp_unix_ms: u64, kind: impl Into<String>, payload: serde_json::Value) -> &AuditEntry {
        let sequence = self.entries.len() as u64;
        let kind = kind.into();
        let previous_hash = self.entries.last().map(|entry| entry.hash.clone()).unwrap_or_else(|| "0".repeat(64));
        let hash = entry_hash(sequence, timestamp_unix_ms, &kind, &payload, &previous_hash);
        self.entries.push(AuditEntry { sequence, timestamp_unix_ms, kind, payload, previous_hash, hash });
        self.entries.last().expect("entry was pushed")
    }

    pub fn entries(&self) -> &[AuditEntry] { &self.entries }

    pub fn verify(entries: &[AuditEntry]) -> Result<(), AuditVerificationError> {
        let mut previous = "0".repeat(64);
        for (expected, entry) in entries.iter().enumerate() {
            if entry.sequence != expected as u64 { return Err(AuditVerificationError::Sequence { sequence: entry.sequence }); }
            if entry.previous_hash != previous { return Err(AuditVerificationError::PreviousHash { sequence: entry.sequence }); }
            let expected_hash = entry_hash(entry.sequence, entry.timestamp_unix_ms, &entry.kind, &entry.payload, &entry.previous_hash);
            if entry.hash != expected_hash { return Err(AuditVerificationError::Hash { sequence: entry.sequence }); }
            previous = entry.hash.clone();
        }
        Ok(())
    }
}

fn entry_hash(sequence: u64, timestamp_unix_ms: u64, kind: &str, payload: &serde_json::Value, previous_hash: &str) -> String {
    let canonical = serde_json::json!({"sequence":sequence,"timestamp_unix_ms":timestamp_unix_ms,"kind":kind,"payload":payload,"previous_hash":previous_hash});
    let bytes = serde_json::to_vec(&canonical).expect("audit entry is serializable");
    format!("{:x}", Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detects_tampering() {
        let mut log = AuditLog::default();
        log.append(1, "tool.called", serde_json::json!({"name":"calc"}));
        log.append(2, "tool.completed", serde_json::json!({"ok":true}));
        let mut entries = log.entries().to_vec();
        entries[0].payload = serde_json::json!({"name":"shell"});
        assert_eq!(AuditLog::verify(&entries), Err(AuditVerificationError::Hash { sequence: 0 }));
    }
}
