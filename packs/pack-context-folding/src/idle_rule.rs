// PORTED FROM crates/oneiron/src/idle_fold/e_plus.rs, idle_fold/returns.rs, idle_fold/mod.rs, idle_fold/horizon.rs @ fc850abbb26
//! The idle rule: while a run waits on a tool or on its person, the provider's prompt cache runs down. Shortly before
//! it goes (`fold.idle.lead_ms` ahead), one call is made for the wait, Fold or Expire, by E+ over return estimates
//! by session kind, wait class, four-hour band and weekend, rebuilt weekly from the waits of the trailing eight
//! weeks (RESEARCH-1333; ARCH-0067 #idle-fold-policy).
//!
//! E+ at `elapsed` seconds into the wait, with the prefix alive `hold` seconds more, over the waits of the wait's cell
//! still waiting then (one that never returns costs nothing more):
//! - Expire pays a warm read of the prefix for each return within the hold, and a cold write of it for each return
//!   after: `n[t, t + hold) * C * read + n[t + hold, inf) * C * write`;
//! - Fold pays a cold write of the folded prefix for every return: `n[t, inf) * (C - F) * write`. A fold by kind makes
//!   no model call, so the fold itself costs nothing.
//!
//! `C` is the cached prefix, `F` the prompt tokens the fold's stubs replace (at most `C`). With no kind mark to fold,
//! `F` is zero and the call is Expire. A cell too thin to read decides Expire (RULING L2-37-COLD-START = A), as does a
//! price the catalogue does not hold.
//!
//! Pure: the waits, the cells, the moment and the prices are handed in; the caller keeps the rows and arms the job.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The estimates are made again once a week.
pub const REBUILD_EVERY_SECS: u64 = 7 * 86_400;
/// The waits the estimates are made from: the trailing eight weeks.
pub const WINDOW_SECS: u64 = 8 * 7 * 86_400;
/// A wait open longer than a day, or one that came back after more than a day, counts as never.
pub const NEVER_AFTER_SECS: u64 = 86_400;
/// The call is made this long before the provider lets the prefix go: the default of `fold.idle.lead_ms`.
pub const CALL_BEFORE_EXPIRY_MS: u64 = 60_000;
/// The waits still waiting a level must hold to be read: a wait on a person, and a wait on a tool.
pub const USER_WAIT_FLOOR: u64 = 30;
pub const TOOL_WAIT_FLOOR: u64 = 20;

/// How the waiting run's root was admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionKind {
    /// A caller over a connection: a person's client at the other end.
    Connected,
    /// The host's own dispatch, a resident among them.
    Hosted,
    /// No dispatch input, or one that names no origin.
    Unknown,
}

impl SessionKind {
    const fn code(self) -> u8 {
        match self {
            Self::Connected => 0,
            Self::Hosted => 1,
            Self::Unknown => 2,
        }
    }
}

/// Who the wait waits on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WaitClass {
    /// A person: an answer or an approval of theirs.
    User,
    /// A tool: a peer's result.
    Tool,
}

impl WaitClass {
    const fn code(self) -> u8 {
        match self {
            Self::User => 0,
            Self::Tool => 1,
        }
    }
}

/// One parked wait's record (`fold.wait`): no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitRecord {
    pub kind: SessionKind,
    pub class: WaitClass,
    pub parked_at_ms: u64,
    /// When the reply came back; `None` while the wait is open, or once it counts as never.
    pub returned_at_ms: Option<u64>,
    /// The weekly pass found it still open a day after it parked.
    pub never: bool,
}

impl WaitRecord {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.returned_at_ms.is_none() && !self.never
    }
}

/// One estimate: how long each wait of its key took to come back (ascending), and how many never did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReturnCell {
    pub returned_after_secs: Vec<u32>,
    pub never: u32,
}

/// The key of one estimate: session kind, wait class, band, weekend.
pub type CellKey = [u8; 4];

#[must_use]
pub const fn cell_key(kind: SessionKind, class: WaitClass, band: u8, weekend: bool) -> CellKey {
    [kind.code(), class.code(), band, weekend as u8]
}

/// What the weekly pass does with one wait row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitFate {
    /// Parked before the window: the row is deleted.
    Delete,
    /// Open a day after it parked: the row is marked never, and counted so.
    MarkNever,
    /// Counted as it stands.
    Counted,
    /// Still waiting, and not for a day yet: how it ends is not known; not counted.
    Open,
}

/// The estimates made again from `waits` (each with the owner's clock offset east of UTC at its park, in minutes)
/// at `now_secs`, and each wait's fate, in the order given. A return after more than a day counts as never.
#[must_use]
pub fn rebuild_return_cells(waits: &[(WaitRecord, i16)], now_secs: u64) -> (BTreeMap<CellKey, ReturnCell>, Vec<WaitFate>) {
    let now_ms = now_secs.saturating_mul(1_000);
    let window_start_ms = now_secs.saturating_sub(WINDOW_SECS).saturating_mul(1_000);
    let mut cells: BTreeMap<CellKey, ReturnCell> = BTreeMap::new();
    let mut fates = Vec::with_capacity(waits.len());
    for (wait, offset) in waits {
        if wait.parked_at_ms < window_start_ms {
            fates.push(WaitFate::Delete);
            continue;
        }
        let (returned_after_secs, fate) = match wait.returned_at_ms {
            Some(returned_at_ms) => {
                let secs = returned_at_ms.saturating_sub(wait.parked_at_ms) / 1_000;
                (u32::try_from(secs).ok().filter(|_| secs <= NEVER_AFTER_SECS), WaitFate::Counted)
            }
            None if wait.never => (None, WaitFate::Counted),
            None if now_ms.saturating_sub(wait.parked_at_ms) > NEVER_AFTER_SECS * 1_000 => (None, WaitFate::MarkNever),
            None => {
                fates.push(WaitFate::Open);
                continue;
            }
        };
        fates.push(fate);
        let (band, weekend) = band_of(wait.parked_at_ms / 1_000, *offset);
        let cell = cells.entry(cell_key(wait.kind, wait.class, band, weekend)).or_default();
        match returned_after_secs {
            Some(secs) => cell.returned_after_secs.push(secs),
            None => cell.never = cell.never.saturating_add(1),
        }
    }
    for cell in cells.values_mut() {
        cell.returned_after_secs.sort_unstable();
    }
    (cells, fates)
}

/// Whether the estimates are due again at `now_secs`, last made at `built_secs`.
#[must_use]
pub fn rebuild_due(built_secs: Option<u64>, now_secs: u64) -> bool {
    built_secs.is_none_or(|built| now_secs.saturating_sub(built) >= REBUILD_EVERY_SECS)
}

/// One level of the back-off: which cells it merges.
type BackOffLevel<'a> = &'a dyn Fn(&CellKey) -> bool;

/// The estimate E+ reads for a wait of `kind` and `class` parked in `band` and `weekend`, at `elapsed_secs` into it:
/// the first level of the back-off whose waits still waiting then reach the class's floor, its cells merged. A wait
/// on a person backs off from its own cell to its band, its session kind and every person wait (floor 30); a wait on
/// a tool states no length, so it reads its session kind's tool waits and then every tool wait (floor 20). `None`
/// when even the last level is below the floor.
#[must_use]
pub fn backed_off_cell(
    cells: &BTreeMap<CellKey, ReturnCell>,
    (kind, class): (SessionKind, WaitClass),
    (band, weekend): (u8, bool),
    elapsed_secs: u64,
) -> Option<ReturnCell> {
    let own_kind = |key: &CellKey| key[0] == kind.code();
    let own_band = |key: &CellKey| own_kind(key) && key[2] == band;
    let own_cell = |key: &CellKey| own_band(key) && key[3] == u8::from(weekend);
    let every = |_: &CellKey| true;
    let (floor, levels): (u64, Vec<BackOffLevel<'_>>) = match class {
        WaitClass::User => (USER_WAIT_FLOOR, vec![&own_cell, &own_band, &own_kind, &every]),
        WaitClass::Tool => (TOOL_WAIT_FLOOR, vec![&own_kind, &every]),
    };
    for level in levels {
        let mut merged = ReturnCell::default();
        for (_, cell) in cells.iter().filter(|(key, _)| key[1] == class.code() && level(key)) {
            merged.returned_after_secs.extend_from_slice(&cell.returned_after_secs);
            merged.never = merged.never.saturating_add(cell.never);
        }
        merged.returned_after_secs.sort_unstable();
        if still_waiting(&merged, elapsed_secs) >= floor {
            return Some(merged);
        }
    }
    None
}

/// How many of `cell`'s waits were still waiting at `elapsed_secs`: those that returned then or later, and those that
/// never did.
#[must_use]
pub fn still_waiting(cell: &ReturnCell, elapsed_secs: u64) -> u64 {
    returned_from(cell, elapsed_secs).saturating_add(u64::from(cell.never))
}

fn returned_from(cell: &ReturnCell, from: u64) -> u64 {
    let at = cell.returned_after_secs.partition_point(|&gap| u64::from(gap) < from);
    u64::try_from(cell.returned_after_secs.len() - at).unwrap_or(u64::MAX)
}

/// What one prompt token of the cached prefix costs to read from the cache and to write into it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachePrices {
    pub read_per_token: f64,
    pub write_per_token: f64,
}

impl CachePrices {
    /// The prices of a catalogue's quotes per million tokens; `None` when either is missing or does not read as a
    /// finite rate of zero or more.
    #[must_use]
    pub fn of(read_per_million: Option<&str>, write_per_million: Option<&str>) -> Option<Self> {
        let per_token = |quoted: Option<&str>| {
            quoted?.trim().parse::<f64>().ok().filter(|rate| rate.is_finite() && *rate >= 0.0).map(|rate| rate / 1_000_000.0)
        };
        Some(Self { read_per_token: per_token(read_per_million)?, write_per_token: per_token(write_per_million)? })
    }
}

/// The prompt as the idle call sees it: the cached prefix and what a fold would take off it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PromptAtHorizon {
    pub prefix_tokens: u64,
    pub folded_tokens: u64,
}

/// Whether Fold costs less than Expire for a wait of `cell` at `elapsed_secs` with the prefix alive `hold_secs` more.
/// A tie, or nothing to fold, is Expire.
#[must_use]
pub fn fold_beats_expire(
    cell: &ReturnCell,
    elapsed_secs: u64,
    hold_secs: u64,
    prompt: PromptAtHorizon,
    prices: CachePrices,
) -> bool {
    let folded = prompt.folded_tokens.min(prompt.prefix_tokens);
    if folded == 0 {
        return false;
    }
    let after_elapsed = returned_from(cell, elapsed_secs);
    let after_hold = returned_from(cell, elapsed_secs.saturating_add(hold_secs));
    let within_hold = after_elapsed.saturating_sub(after_hold);
    let prefix = prompt.prefix_tokens as f64;
    let expire =
        within_hold as f64 * prefix * prices.read_per_token + after_hold as f64 * prefix * prices.write_per_token;
    let fold = after_elapsed as f64 * (prefix - folded as f64) * prices.write_per_token;
    fold < expire
}

/// When a parked run's idle call is due: `lead_ms` before its prefix expires.
#[must_use]
pub const fn idle_call_due_ms(expires_ms: u64, lead_ms: u64) -> u64 {
    expires_ms.saturating_sub(lead_ms)
}

/// The idle call's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdleChoice {
    Fold,
    Expire,
}

/// The choice for a wait at `now_ms` whose prefix expires at `expires_ms`: Fold when the wait is still open, the
/// catalogue prices the cache, the run's marks fold something, an estimate can be read, and E+ finds Fold cheaper;
/// Expire otherwise. `cells` are the estimates; `offset_minutes` the owner's clock offset at the park.
#[must_use]
pub fn idle_choice(
    wait: &WaitRecord,
    offset_minutes: i16,
    cells: &BTreeMap<CellKey, ReturnCell>,
    now_ms: u64,
    expires_ms: u64,
    prompt: PromptAtHorizon,
    prices: Option<CachePrices>,
) -> IdleChoice {
    let Some(prices) = prices else { return IdleChoice::Expire };
    if !wait.is_open() || prompt.folded_tokens == 0 {
        return IdleChoice::Expire;
    }
    let elapsed_secs = now_ms.saturating_sub(wait.parked_at_ms) / 1_000;
    let hold_secs = expires_ms.saturating_sub(now_ms) / 1_000;
    let parked_secs = wait.parked_at_ms / 1_000;
    let Some(cell) = backed_off_cell(cells, (wait.kind, wait.class), band_of(parked_secs, offset_minutes), elapsed_secs)
    else {
        return IdleChoice::Expire;
    };
    if fold_beats_expire(&cell, elapsed_secs, hold_secs, prompt, prices) { IdleChoice::Fold } else { IdleChoice::Expire }
}

/// The four-hour band of the day, 0 to 5, and whether the day is a Saturday or a Sunday, at `at_secs` on a clock
/// `offset_minutes` east of UTC: the research's time key, `(hour // 4, weekend)`.
#[must_use]
pub fn band_of(at_secs: u64, offset_minutes: i16) -> (u8, bool) {
    let local = i64::try_from(at_secs).unwrap_or(i64::MAX).saturating_add(i64::from(offset_minutes) * 60);
    let hour = local.rem_euclid(86_400) / 3_600;
    // 1970-01-01 was a Thursday: counted from Monday as 0, Saturday is 5 and Sunday 6.
    let weekday = (local.div_euclid(86_400) + 3).rem_euclid(7);
    (u8::try_from(hour / 4).unwrap_or(0), weekday >= 5)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_MS: u64 = 86_400_000;

    fn cell(returns: &[u32], never: u32) -> ReturnCell {
        ReturnCell { returned_after_secs: returns.to_vec(), never }
    }

    fn wait(parked_at_ms: u64, returned_at_ms: Option<u64>) -> WaitRecord {
        WaitRecord { kind: SessionKind::Connected, class: WaitClass::User, parked_at_ms, returned_at_ms, never: false }
    }

    #[test]
    fn the_band_is_four_hours_on_the_owners_clock_and_the_weekend_is_saturday_and_sunday() {
        assert_eq!(band_of(0, 0), (0, false), "Thursday 1 Jan 1970, midnight");
        assert_eq!(band_of(2 * 86_400 + 13 * 3_600, 0), (3, true), "Saturday 13:00");
        assert_eq!(band_of(3 * 86_400 + 23 * 3_600, 120), (0, false), "Sunday 23:00 UTC is Monday 01:00 two hours east");
    }

    #[test]
    fn the_weekly_pass_deletes_old_waits_marks_a_day_open_as_never_and_skips_the_open() {
        let now_secs = 100 * 86_400;
        let now_ms = now_secs * 1_000;
        let waits = [
            (wait(0, Some(1_000)), 0),
            (wait(now_ms - 2 * DAY_MS, None), 0),
            (wait(now_ms - 1_000, None), 0),
            (wait(now_ms - 3_000_000, Some(now_ms - 2_000_000)), 0),
            (wait(now_ms - 3 * DAY_MS, Some(now_ms - DAY_MS)), 0),
        ];
        let (cells, fates) = rebuild_return_cells(&waits, now_secs);
        assert_eq!(fates, vec![WaitFate::Delete, WaitFate::MarkNever, WaitFate::Open, WaitFate::Counted, WaitFate::Counted]);
        let all: Vec<_> = cells.values().collect();
        let returns: Vec<u32> = all.iter().flat_map(|c| c.returned_after_secs.clone()).collect();
        assert_eq!(returns, vec![1_000], "a return after more than a day counts as never");
        assert_eq!(all.iter().map(|c| c.never).sum::<u32>(), 2);
    }

    #[test]
    fn the_estimates_are_made_again_after_a_week() {
        assert!(rebuild_due(None, 5));
        assert!(!rebuild_due(Some(10), 10 + REBUILD_EVERY_SECS - 1));
        assert!(rebuild_due(Some(10), 10 + REBUILD_EVERY_SECS));
    }

    #[test]
    fn a_thin_cell_backs_off_to_its_band_its_kind_then_every_wait_of_its_class() {
        let user = |kind, band, weekend| cell_key(kind, WaitClass::User, band, weekend);
        let mut cells = BTreeMap::new();
        cells.insert(user(SessionKind::Connected, 1, false), cell(&[5; 10], 0));
        cells.insert(user(SessionKind::Connected, 1, true), cell(&[7; 25], 0));
        cells.insert(cell_key(SessionKind::Connected, WaitClass::Tool, 1, false), cell(&[1; 100], 0));
        let read = backed_off_cell(&cells, (SessionKind::Connected, WaitClass::User), (1, false), 0).expect("its band");
        assert_eq!(read.returned_after_secs.len(), 35, "own cell (10) is thin; its band holds 35, tool waits are apart");
        assert_eq!(backed_off_cell(&cells, (SessionKind::Connected, WaitClass::User), (1, false), 6), None);
        let tool = backed_off_cell(&cells, (SessionKind::Hosted, WaitClass::Tool), (0, true), 0).expect("every tool wait");
        assert_eq!(tool.returned_after_secs.len(), 100);
    }

    #[test]
    fn fold_beats_expire_by_the_expected_cost_and_a_tie_or_nothing_to_fold_is_expire() {
        let prices = CachePrices { read_per_token: 0.1, write_per_token: 1.0 };
        let late = cell(&[1_000; 30], 0);
        let prompt = PromptAtHorizon { prefix_tokens: 1_000, folded_tokens: 400 };
        assert!(fold_beats_expire(&late, 0, 60, prompt, prices), "all return after the hold: Fold writes less");
        let soon = cell(&[30; 30], 0);
        assert!(!fold_beats_expire(&soon, 0, 60, prompt, prices), "all return within the hold: a warm read is cheaper");
        let nothing = PromptAtHorizon { prefix_tokens: 1_000, folded_tokens: 0 };
        assert!(!fold_beats_expire(&late, 0, 60, nothing, prices));
    }

    #[test]
    fn prices_read_only_as_finite_rates_of_zero_or_more() {
        assert_eq!(CachePrices::of(Some(" 0.3 "), Some("3.75")), Some(CachePrices { read_per_token: 0.3 / 1_000_000.0, write_per_token: 3.75 / 1_000_000.0 }));
        assert_eq!(CachePrices::of(Some("-1"), Some("3")), None);
        assert_eq!(CachePrices::of(Some("NaN"), Some("3")), None);
        assert_eq!(CachePrices::of(None, Some("3")), None);
    }

    #[test]
    fn the_idle_choice_is_expire_cold_unpriced_closed_or_with_no_mark_to_fold() {
        let mut cells = BTreeMap::new();
        let parked = 0;
        let (band, weekend) = band_of(0, 0);
        cells.insert(cell_key(SessionKind::Connected, WaitClass::User, band, weekend), cell(&[1_000; 30], 0));
        let prices = CachePrices::of(Some("0.3"), Some("3.75"));
        let prompt = PromptAtHorizon { prefix_tokens: 10_000, folded_tokens: 5_000 };
        let open = wait(parked, None);
        let choose = |w: &WaitRecord, cells: &BTreeMap<CellKey, ReturnCell>, p, prices| {
            idle_choice(w, 0, cells, 10_000, 70_000, p, prices)
        };
        assert_eq!(choose(&open, &cells, prompt, prices), IdleChoice::Fold);
        assert_eq!(choose(&open, &BTreeMap::new(), prompt, prices), IdleChoice::Expire, "cold start: RULING A");
        assert_eq!(choose(&open, &cells, prompt, None), IdleChoice::Expire);
        assert_eq!(choose(&wait(parked, Some(5)), &cells, prompt, prices), IdleChoice::Expire);
        let none = PromptAtHorizon { prefix_tokens: 10_000, folded_tokens: 0 };
        assert_eq!(choose(&open, &cells, none, prices), IdleChoice::Expire);
        assert_eq!(idle_call_due_ms(70_000, CALL_BEFORE_EXPIRY_MS), 10_000);
    }
}
