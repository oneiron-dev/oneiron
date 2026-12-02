//! Pace rows: one read of deliveries in place of three counters (old `connector_key/meter/rate_window.rs`, the
//! LinkedIn seat's daily cap, the caps by the standing of a mail address). Pure.
//!
//! A row of `delivery.pace` applies to a send on its platform, and when it names them, from its address, of its
//! standing and of its word. The deliveries of the address in the row's period are counted, also those not yet
//! settled; a send that did not leave counts for nothing. Over a row the send waits for the next period; the sender
//! may send it anyway after the warning (CHOICE[deliv-4]). Talk between two people of the vault is paced by no row:
//! the caller does not judge such a send.

use crate::forms::pace_fields as f;
use core_pack_api::decls::setting::Value;

/// One row of `delivery.pace`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaceRow {
    pub platform: String,
    pub address: Option<String>,
    pub standing: Option<String>,
    pub word: Option<String>,
    pub sends: u64,
    pub period_s: u64,
    pub gap_s: u64,
    pub reason: String,
}

impl PaceRow {
    /// Reads one row; a row that does not read paces nothing.
    pub fn read(value: &Value) -> Option<PaceRow> {
        let Value::Map(map) = value else { return None };
        let text = |key: &str| match map.get(key) {
            Some(Value::Text(t)) => Some(Some(t.clone())),
            None => Some(None),
            _ => None,
        };
        let int = |key: &str| match map.get(key) {
            Some(Value::Int(n)) if *n >= 0 => Some(Some(*n as u64)),
            None => Some(None),
            _ => None,
        };
        let row = PaceRow {
            platform: crate::ladder::normalize_platform(&text(f::PLATFORM)??),
            address: text(f::ADDRESS)?,
            standing: text(f::STANDING)?,
            word: text(f::WORD)?,
            sends: int(f::SENDS)??,
            period_s: int(f::PERIOD)??,
            gap_s: int(f::GAP)?.unwrap_or(0),
            reason: text(f::REASON)?.unwrap_or_default(),
        };
        (row.sends >= 1 && row.period_s >= 1).then_some(row)
    }

    /// True when the row applies to a send on this platform, from this address, of this standing and word.
    pub fn applies(&self, send: &PacedSend) -> bool {
        let named = |want: &Option<String>, have: &str| want.as_deref().is_none_or(|w| w == have);
        self.platform == crate::ladder::normalize_platform(&send.platform)
            && named(&self.address, &send.from)
            && named(&self.standing, &send.standing)
            && named(&self.word, &send.word)
    }

    /// When a send under this row may go, given the moments (seconds) of the earlier sends it counts; `None`: now.
    pub fn wait_until(&self, earlier: &[u64], now_s: u64) -> Option<u64> {
        let since = now_s.saturating_sub(self.period_s);
        let mut inside: Vec<u64> = earlier.iter().copied().filter(|at| *at > since && *at <= now_s).collect();
        inside.sort_unstable();
        let by_count = (inside.len() as u64 >= self.sends)
            .then(|| inside[inside.len() - self.sends as usize].saturating_add(self.period_s));
        let by_gap = earlier.iter().copied().filter(|at| *at <= now_s).max().map(|last| last.saturating_add(self.gap_s)).filter(|end| self.gap_s > 0 && *end > now_s);
        by_count.into_iter().chain(by_gap).max()
    }
}

/// One send as the pace rows see it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PacedSend {
    pub platform: String,
    pub from: String,
    pub standing: String,
    pub word: String,
}

/// The rows of `delivery.pace` as handed (a `Value::List`).
pub fn rows_of(value: Option<&Value>) -> Vec<PaceRow> {
    match value {
        Some(Value::List(items)) => items.iter().filter_map(PaceRow::read).collect(),
        _ => Vec::new(),
    }
}

/// The row that holds the send longest, and the moment it may go: `None` when no row holds it.
pub fn paced<'a>(rows: &'a [PaceRow], send: &PacedSend, earlier: &[u64], now_s: u64) -> Option<(&'a PaceRow, u64)> {
    rows.iter().filter(|r| r.applies(send)).filter_map(|r| r.wait_until(earlier, now_s).map(|until| (r, until))).max_by_key(|(_, until)| *until)
}
