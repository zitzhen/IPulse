use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::provider::RecordType;

pub const DEFAULT_MAX_HISTORY_ENTRIES: usize = 500;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryAction {
    Updated,
    Created,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub timestamp: DateTime<Utc>,
    pub domain: String,
    pub record_type: RecordType,
    pub action: HistoryAction,
    pub old_ip: Option<IpAddr>,
    pub new_ip: Option<IpAddr>,
    pub latency_ms: u64,
    pub error: Option<String>,
}

/// Lightweight JSONL persistence for IP change and DNS sync history (zero C/SQLite dependencies).
#[derive(Debug, Clone)]
pub struct HistoryStore {
    path: PathBuf,
    max_entries: usize,
}

impl HistoryStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            max_entries: DEFAULT_MAX_HISTORY_ENTRIES,
        }
    }

    pub fn with_max_entries(mut self, max_entries: usize) -> Self {
        self.max_entries = max_entries.max(10);
        self
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load up to `limit` most recent entries, ordered newest-first.
    pub fn load_recent(&self, limit: usize) -> Result<Vec<HistoryEntry>> {
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let file = File::open(&self.path)?;
        let reader = BufReader::new(file);
        let mut entries = Vec::new();
        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(entry) = serde_json::from_str::<HistoryEntry>(trimmed) {
                entries.push(entry);
            }
        }
        entries.reverse();
        entries.truncate(limit);
        Ok(entries)
    }

    /// Append a history entry and compact the JSONL file if it exceeds `max_entries`.
    pub fn append(&self, entry: &HistoryEntry) -> Result<()> {
        if let Some(parent) = self.path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }

        let line = serde_json::to_string(entry)?;
        {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.path)?;
            writeln!(file, "{line}")?;
        }

        self.compact_if_needed()?;
        Ok(())
    }

    fn compact_if_needed(&self) -> Result<()> {
        let file = File::open(&self.path)?;
        let lines: Vec<String> = BufReader::new(file)
            .lines()
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter()
            .filter(|l| !l.trim().is_empty())
            .collect();

        if lines.len() <= self.max_entries + 25 {
            return Ok(());
        }

        let keep_from = lines.len().saturating_sub(self.max_entries);
        let kept = &lines[keep_from..];
        let tmp = self
            .path
            .with_file_name(format!(".history.jsonl.tmp.{}", std::process::id()));
        {
            let mut out = File::create(&tmp)?;
            for line in kept {
                writeln!(out, "{line}")?;
            }
            out.sync_all()?;
        }
        std::fs::rename(&tmp, &self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jsonl_history_appends_reloads_newest_first_and_compacts() {
        let dir = std::env::temp_dir().join(format!("ipulse-test-hist-{}", std::process::id()));
        let store = HistoryStore::new(dir.join("history.jsonl")).with_max_entries(10);

        for i in 0..40u8 {
            store
                .append(&HistoryEntry {
                    timestamp: Utc::now(),
                    domain: format!("host-{i}.example.com"),
                    record_type: RecordType::A,
                    action: HistoryAction::Updated,
                    old_ip: Some(IpAddr::V4(std::net::Ipv4Addr::new(203, 0, 113, i))),
                    new_ip: Some(IpAddr::V4(std::net::Ipv4Addr::new(203, 0, 113, i + 1))),
                    latency_ms: 120,
                    error: None,
                })
                .unwrap();
        }

        let recent = store.load_recent(50).unwrap();
        assert!(recent.len() <= 35);
        assert_eq!(recent[0].domain, "host-39.example.com");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
