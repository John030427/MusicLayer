//! Phase 0 evidence report. Contains no track metadata unless `--include-metadata` is given.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use mi_core::command::{CommandRecord, CommandStatus};
use mi_core::engine::AppSnapshot;
use mi_core::model::{Capability, ConnectionStatus};
use mi_wnp::Diagnostics;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ConnectionEvent {
    pub t_ms: u64,
    pub status: ConnectionStatus,
}

#[derive(Debug, Serialize, Clone)]
pub struct SourceSeen {
    pub name: String,
    pub browser: Option<String>,
    pub target: bool,
    pub capabilities: Vec<Capability>,
}

#[derive(Debug, Serialize)]
pub struct CommandEntry {
    pub t_ms: u64,
    pub record: CommandRecord,
    pub ack_ms: Option<u64>,
    pub final_ms: Option<u64>,
}

#[derive(Debug, Default, Serialize)]
pub struct KindSummary {
    pub sent: usize,
    pub confirmed: usize,
    pub confirmed_noop: usize,
    pub failed: usize,
    pub timeout: usize,
    pub rejected: usize,
    pub late_confirmed: usize,
    pub success_rate: Option<f64>,
    pub ack_p50_ms: Option<u64>,
    pub ack_p95_ms: Option<u64>,
    pub confirm_p50_ms: Option<u64>,
    pub confirm_p95_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub tool: &'static str,
    pub version: &'static str,
    pub started_at_unix_ms: u128,
    pub os: &'static str,
    pub arch: &'static str,
    pub port: u16,
    /// Things this tool cannot know; fill them in `docs/POC-RESULTS.md`.
    pub manual_fields: [&'static str; 4],
    pub connection_events: Vec<ConnectionEvent>,
    pub sources_seen: Vec<SourceSeen>,
    pub commands: Vec<CommandEntry>,
    pub summary: BTreeMap<String, KindSummary>,
    pub diagnostics: Option<Diagnostics>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub metadata_samples: Vec<String>,
}

impl Report {
    pub fn new(port: u16) -> Self {
        Report {
            tool: "mi-probe",
            version: env!("CARGO_PKG_VERSION"),
            started_at_unix_ms: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            port,
            manual_fields: [
                "Windows build",
                "browser + version",
                "WebNowPlaying extension version",
                "real Apple Music Web or simulated extension",
            ],
            connection_events: Vec::new(),
            sources_seen: Vec::new(),
            commands: Vec::new(),
            summary: BTreeMap::new(),
            diagnostics: None,
            metadata_samples: Vec::new(),
        }
    }

    pub fn observe_snapshot(&mut self, t_ms: u64, s: &AppSnapshot, include_metadata: bool) {
        if self.connection_events.last().map(|e| &e.status) != Some(&s.connection) {
            self.connection_events.push(ConnectionEvent { t_ms, status: s.connection.clone() });
        }
        if let Some(cur) = &s.current {
            let seen = SourceSeen {
                name: cur.info.name.clone(),
                browser: cur.info.browser.clone(),
                target: cur.info.is_target(),
                capabilities: cur.media.capabilities.iter().copied().collect(),
            };
            if !self
                .sources_seen
                .iter()
                .any(|x| x.name == seen.name && x.browser == seen.browser && x.capabilities == seen.capabilities)
            {
                self.sources_seen.push(seen);
            }
            if include_metadata {
                if let Some(t) = &cur.media.title {
                    let line = format!("{} — {}", t, cur.media.artist.clone().unwrap_or_default());
                    if self.metadata_samples.last() != Some(&line) && self.metadata_samples.len() < 200 {
                        self.metadata_samples.push(line);
                    }
                }
            }
        }
        for src in &s.sources {
            if !self.sources_seen.iter().any(|x| x.name == src.name && x.browser == src.browser) {
                self.sources_seen.push(SourceSeen {
                    name: src.name.clone(),
                    browser: src.browser.clone(),
                    target: src.target,
                    capabilities: Vec::new(),
                });
            }
        }
    }

    /// Keep only the final state of each command.
    pub fn observe_record(&mut self, t_ms: u64, r: &CommandRecord) {
        let ack_ms = r.accepted_at.map(|a| a.saturating_sub(r.requested_at));
        let final_ms = r.finished_at.map(|f| f.saturating_sub(r.requested_at));
        match self.commands.iter_mut().find(|e| e.record.request_id == r.request_id) {
            // Records can arrive out of order (the auto loop also records directly):
            // never replace a final state with an earlier, intermediate one.
            Some(e) if e.record.status.is_final() && !r.status.is_final() => {}
            Some(e) => {
                e.record = r.clone();
                e.ack_ms = ack_ms;
                e.final_ms = final_ms;
            }
            None => self.commands.push(CommandEntry { t_ms, record: r.clone(), ack_ms, final_ms }),
        }
    }

    pub fn summarize(&mut self) {
        let mut by_kind: BTreeMap<String, Vec<&CommandEntry>> = BTreeMap::new();
        for e in &self.commands {
            let kind = serde_json::to_value(e.record.kind)
                .ok()
                .and_then(|v| v.get("kind").and_then(|k| k.as_str()).map(str::to_string))
                .unwrap_or_else(|| "unknown".into());
            by_kind.entry(kind).or_default().push(e);
        }
        self.summary = by_kind
            .into_iter()
            .map(|(kind, entries)| {
                let mut s = KindSummary { sent: entries.len(), ..KindSummary::default() };
                let mut acks = Vec::new();
                let mut confirms = Vec::new();
                for e in &entries {
                    match e.record.status {
                        CommandStatus::Confirmed { noop } => {
                            s.confirmed += 1;
                            if noop {
                                s.confirmed_noop += 1;
                            }
                            confirms.extend(e.final_ms);
                        }
                        CommandStatus::Failed { .. } => s.failed += 1,
                        CommandStatus::Timeout => s.timeout += 1,
                        CommandStatus::Rejected { .. } => s.rejected += 1,
                        CommandStatus::Pending | CommandStatus::Accepted => {}
                    }
                    if e.record.late_confirmed_at.is_some() {
                        s.late_confirmed += 1;
                    }
                    acks.extend(e.ack_ms);
                }
                let dispatched = s.sent - s.rejected;
                s.success_rate = (dispatched > 0).then(|| s.confirmed as f64 / dispatched as f64);
                s.ack_p50_ms = percentile(&mut acks, 50);
                s.ack_p95_ms = percentile(&mut acks, 95);
                s.confirm_p50_ms = percentile(&mut confirms, 50);
                s.confirm_p95_ms = percentile(&mut confirms, 95);
                (kind, s)
            })
            .collect();
    }
}

/// Nearest-rank percentile.
pub fn percentile(values: &mut [u64], p: u32) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let rank = ((f64::from(p) / 100.0) * values.len() as f64).ceil() as usize;
    Some(values[rank.clamp(1, values.len()) - 1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank() {
        assert_eq!(percentile(&mut [], 95), None);
        assert_eq!(percentile(&mut [5], 95), Some(5));
        let mut v: Vec<u64> = (1..=20).collect();
        assert_eq!(percentile(&mut v, 50), Some(10));
        assert_eq!(percentile(&mut v, 95), Some(19));
        assert_eq!(percentile(&mut v, 100), Some(20));
    }

    #[test]
    fn final_record_is_not_overwritten_by_a_late_intermediate_one() {
        use mi_core::model::{CommandKind, RequestId};
        let mut rec =
            CommandRecord::rejected(RequestId(1), CommandKind::Next, 1, mi_core::command::RejectReason::Busy, 0);
        rec.status = CommandStatus::Confirmed { noop: false };
        rec.finished_at = Some(40);
        let mut r = Report::new(7391);
        r.observe_record(40, &rec);
        let mut accepted = rec.clone();
        accepted.status = CommandStatus::Accepted;
        accepted.finished_at = None;
        r.observe_record(41, &accepted);
        assert_eq!(r.commands.len(), 1);
        assert_eq!(r.commands[0].record.status, CommandStatus::Confirmed { noop: false });
    }
}
