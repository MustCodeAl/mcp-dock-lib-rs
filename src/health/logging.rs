//! Structured logging and audit-trail helpers for MCP installations (zero stdout/stderr noise).
//!
//! Pass an [`EventSink`] (such as [`TracingSink`], [`MemorySink`], or [`JsonlFileSink`]) to
//! record every backup, install, upgrade, doctor repair, companion asset install, and error.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Log severity for one [`DockEvent`].
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    /// Fine-grained path/probe details.
    Debug,
    /// Normal lifecycle events (backups, writes, skips).
    Info,
    /// Non-fatal conditions (drifted entry, Raycast/Claude Desktop notes).
    Warn,
    /// Errors or refused operations.
    Error,
}

/// Structured audit event emitted during `mcp-dock` operations.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct DockEvent {
    /// Unix epoch timestamp in seconds.
    pub timestamp_unix: u64,
    /// Severity level.
    pub level: LogLevel,
    /// Stable event tag (e.g. `install.added`, `backup.created`, `doctor.repaired`).
    pub event: String,
    /// Target client ID when scoped to a single client.
    pub client: Option<String>,
    /// Target server entry name when scoped to one entry.
    pub entry: Option<String>,
    /// Human-readable message.
    pub message: String,
}

impl DockEvent {
    /// Builds a timestamped [`DockEvent`].
    #[must_use]
    pub fn new(level: LogLevel, event: impl Into<String>, message: impl Into<String>) -> Self {
        let timestamp_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        Self {
            timestamp_unix,
            level,
            event: event.into(),
            client: None,
            entry: None,
            message: message.into(),
        }
    }

    /// Attaches a client identifier.
    #[must_use]
    pub fn with_client(mut self, client: impl Into<String>) -> Self {
        self.client = Some(client.into());
        self
    }

    /// Attaches a server entry name.
    #[must_use]
    pub fn with_entry(mut self, entry: impl Into<String>) -> Self {
        self.entry = Some(entry.into());
        self
    }

    /// Formats this event as a compact single-line human log record.
    #[must_use]
    pub fn format_line(&self) -> String {
        let lvl = match self.level {
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO ",
            LogLevel::Warn => "WARN ",
            LogLevel::Error => "ERROR",
        };
        let scope = match (&self.client, &self.entry) {
            (Some(c), Some(e)) => format!(" [{c}:{e}]"),
            (Some(c), None) => format!(" [{c}]"),
            (None, Some(e)) => format!(" [:{e}]"),
            (None, None) => String::new(),
        };
        format!(
            "[{}] {lvl} {}{} {}",
            self.timestamp_unix, self.event, scope, self.message
        )
    }
}

/// Sink receiving structured [`DockEvent`] records.
pub trait EventSink: std::fmt::Debug + Send + Sync {
    /// Emits `event` to the backing sink without panicking or blocking the caller on failure.
    fn record(&self, event: &DockEvent);
}

/// Default silent sink (discards events).
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopSink;

impl EventSink for NoopSink {
    fn record(&self, _event: &DockEvent) {}
}

/// Forwards [`DockEvent`] records into the `tracing` subscriber.
#[derive(Clone, Copy, Debug, Default)]
pub struct TracingSink;

impl EventSink for TracingSink {
    fn record(&self, event: &DockEvent) {
        match event.level {
            LogLevel::Debug => {
                tracing::debug!(event = %event.event, client = ?event.client, entry = ?event.entry, "{}", event.message);
            }
            LogLevel::Info => {
                tracing::info!(event = %event.event, client = ?event.client, entry = ?event.entry, "{}", event.message);
            }
            LogLevel::Warn => {
                tracing::warn!(event = %event.event, client = ?event.client, entry = ?event.entry, "{}", event.message);
            }
            LogLevel::Error => {
                tracing::error!(event = %event.event, client = ?event.client, entry = ?event.entry, "{}", event.message);
            }
        }
    }
}

/// In-memory event collector (useful for TUIs, tests, and JSON responses).
#[derive(Clone, Debug, Default)]
pub struct MemorySink {
    events: Arc<Mutex<Vec<DockEvent>>>,
}

impl MemorySink {
    /// Creates an empty collector.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a snapshot of all recorded events.
    #[must_use]
    pub fn snapshot(&self) -> Vec<DockEvent> {
        self.events
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Renders all recorded events as newline-delimited JSON (JSONL).
    #[must_use]
    pub fn to_jsonl(&self) -> String {
        let mut out = String::new();
        for ev in self.snapshot() {
            if let Ok(line) = serde_json::to_string(&ev) {
                out.push_str(&line);
                out.push('\n');
            }
        }
        out
    }
}

impl EventSink for MemorySink {
    fn record(&self, event: &DockEvent) {
        if let Ok(mut guard) = self.events.lock() {
            guard.push(event.clone());
        }
    }
}

/// Append-only JSONL audit log file sink.
#[derive(Clone, Debug)]
pub struct JsonlFileSink {
    path: PathBuf,
}

impl JsonlFileSink {
    /// Creates a sink appending JSONL events to `path` (creating parent folders on write).
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Returns the target log file path.
    #[must_use]
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}

impl EventSink for JsonlFileSink {
    fn record(&self, event: &DockEvent) {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
            && let Err(error) = fs::create_dir_all(parent)
        {
            tracing::warn!(%error, path = %parent.display(), "cannot create mcp-dock log directory");
            return;
        }
        let line = match serde_json::to_string(event) {
            Ok(line) => line,
            Err(error) => {
                tracing::warn!(%error, "cannot serialize mcp-dock audit event");
                return;
            }
        };
        let mut opts = OpenOptions::new();
        opts.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&self.path) {
            Ok(mut file) => {
                if let Err(error) = writeln!(file, "{line}") {
                    tracing::warn!(%error, path = %self.path.display(), "cannot append mcp-dock audit log");
                }
            }
            Err(error) => {
                tracing::warn!(%error, path = %self.path.display(), "cannot open mcp-dock audit log");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_and_jsonl_sinks_record_structured_events() {
        let sink = MemorySink::new();
        let ev = DockEvent::new(LogLevel::Info, "install.added", "added cursor entry")
            .with_client("cursor")
            .with_entry("demo");
        sink.record(&ev);
        assert_eq!(sink.snapshot().len(), 1);
        assert!(ev.format_line().contains("[cursor:demo]"));
        assert!(sink.to_jsonl().contains("\"event\":\"install.added\""));

        let dir = tempfile::tempdir().unwrap();
        let log_path = dir.path().join("logs").join("dock.jsonl");
        let file_sink = JsonlFileSink::new(&log_path);
        file_sink.record(&ev);
        let raw = fs::read_to_string(&log_path).unwrap();
        assert!(raw.contains("\"client\":\"cursor\""));
    }
}
