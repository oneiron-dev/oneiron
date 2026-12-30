//! Path receipts (cross-arch-0019:158, invariant 4): one row for every connection the mesh made or took (direct or
//! relayed), every change of its path, every attempt it refused or was refused, and every close. The owner reads
//! them newest first. A receipt holds no key, no ticket, no address and no content: the endpoint is shown by its
//! short form, the machine by its id.

use core_machine::MachineId;
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

/// How the selected path of a connection runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    /// A direct UDP path between the two machines (hole-punched, or on one network).
    Direct,
    /// Through a relay, which forwards packets it cannot read.
    Relayed,
}

impl PathKind {
    pub fn word(self) -> &'static str {
        match self {
            PathKind::Direct => "direct",
            PathKind::Relayed => "relayed",
        }
    }
}

/// Which machine began the attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// This machine dialed.
    Dialed,
    /// The peer dialed this machine.
    Accepted,
}

impl Side {
    pub fn word(self) -> &'static str {
        match self {
            Side::Dialed => "dialed",
            Side::Accepted => "accepted",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The connection was admitted and runs on this path.
    Connected(PathKind),
    /// The selected path of a live connection changed (a relayed start that hole punching made direct).
    PathChanged(PathKind),
    /// The attempt was refused, with the refusal's word (`crate::words`).
    Refused(String),
    /// A live connection ended, with the word of why.
    Closed(String),
}

impl Outcome {
    pub fn word(&self) -> &str {
        match self {
            Outcome::Connected(_) => "connected",
            Outcome::PathChanged(_) => "path_changed",
            Outcome::Refused(_) => "refused",
            Outcome::Closed(_) => "closed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathReceipt {
    /// The receipt's number in this process, growing: the order key, also when two receipts share a millisecond.
    pub seq: u64,
    /// Milliseconds since the Unix epoch, by this machine's clock.
    pub at_ms: u64,
    pub side: Side,
    /// The peer's endpoint id in its short form.
    pub endpoint: String,
    /// The machine the endpoint is bound to, when it is bound to one.
    pub machine: Option<MachineId>,
    /// The protocol (ALPN) of the attempt.
    pub protocol: String,
    pub outcome: Outcome,
    /// How many times in a row the same attempt ended the same way (a peer that keeps dialing while revoked).
    pub repeats: u32,
}

pub(crate) struct ReceiptBook {
    next: u64,
    kept: usize,
    rows: VecDeque<PathReceipt>,
}

const MAX_PROTOCOL_LEN: usize = 64;

fn sanitize_protocol(protocol: &[u8]) -> String {
    let slice = &protocol[..protocol.len().min(MAX_PROTOCOL_LEN)];
    slice
        .iter()
        .map(|&b| if b.is_ascii_graphic() { b as char } else { '?' })
        .collect()
}

impl ReceiptBook {
    pub(crate) fn new(kept: usize) -> ReceiptBook {
        ReceiptBook {
            next: 1,
            kept: kept.max(1),
            rows: VecDeque::new(),
        }
    }
    pub(crate) fn note(
        &mut self,
        side: Side,
        endpoint: String,
        machine: Option<MachineId>,
        protocol: &[u8],
        outcome: Outcome,
    ) -> u64 {
        let protocol = sanitize_protocol(protocol);
        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let seq = self.next;
        self.next = self.next.saturating_add(1);
        if let Some(newest) = self.rows.front_mut()
            && matches!(outcome, Outcome::Refused(_))
            && newest.side == side
            && newest.endpoint == endpoint
            && newest.machine == machine
            && newest.protocol == protocol
            && newest.outcome == outcome
        {
            newest.repeats = newest.repeats.saturating_add(1);
            newest.seq = seq;
            newest.at_ms = at_ms;
            return seq;
        }
        self.rows.push_front(PathReceipt {
            seq,
            at_ms,
            side,
            endpoint,
            machine,
            protocol,
            outcome,
            repeats: 1,
        });
        self.rows.truncate(self.kept);
        seq
    }
    /// Every receipt kept, newest first.
    pub(crate) fn newest_first(&self) -> Vec<PathReceipt> {
        self.rows.iter().cloned().collect()
    }
    /// Puts an earlier book's receipts (newest first) behind this one's, and numbers this book's on above them.
    pub(crate) fn carry(&mut self, earlier: Vec<PathReceipt>) {
        let base = earlier.iter().map(|r| r.seq).max().unwrap_or(0);
        for row in self.rows.iter_mut() {
            row.seq = row.seq.saturating_add(base);
        }
        self.next = self.next.saturating_add(base);
        self.rows.extend(earlier);
        self.rows.truncate(self.kept);
    }
    /// The number of the newest receipt (0 before the first): a reader that kept it knows whether anything changed.
    pub(crate) fn newest_seq(&self) -> u64 {
        self.next.saturating_sub(1)
    }
}
