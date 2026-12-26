// PORTED FROM crates/oneiron-server/src/models/worker_host/session/prepare.rs (lines 118-178) @ fc850abbb26
// and crates/oneiron-server/src/models/worker_host/session/park.rs (lines 55-118, 166-232, 276)
//! When a session's next tail is prepared ahead, and when an idle session is parked into a snapshot.
//!
//! The learned planner prepares a conversation's next tail until its tails have been judged (a few forks), and then
//! only while turns reuse enough of them; it keeps evidence for a bounded number of conversations and, past it, the
//! one with the fewest forks goes. A published session unused for the idle time, or on a device under pressure, is
//! parked; a checkpoint shorter than the snapshot floor restores slower than it recomputes and is neither parked nor
//! restored.
//!
//! Not kept: the process-wide map of evidence (a value the spine holds, here [`TailPlanner`]), the sweep timer and
//! its interval (a job of the pack), the reads of the clock (an idle time is an argument) and of the machine's memory.

use std::collections::{BTreeMap, BTreeSet};

/// The planner's numbers, each a Setting of the pack (`local.session.planner_bindings`, and the three others as
/// values of the same Map if the spine prefers); `Default` is today's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannerSettings {
    /// The weight of each new fork's report in the reuse, in permille.
    pub weight_permille: u32,
    /// The forks a conversation's tails are prepared for before the planner judges them.
    pub min_forks: u32,
    /// The reused share under which the planner stops preparing a conversation's tails, in permille.
    pub min_reuse_permille: u32,
    /// The conversations the planner keeps evidence for.
    pub bindings: usize,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self { weight_permille: 300, min_forks: 3, min_reuse_permille: 250, bindings: 4096 }
    }
}

/// Ceiling on the conversations kept whatever the Setting says: it only keeps the process alive.
pub const PLANNER_BINDINGS_AT_MOST: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Evidence {
    reuse: f64,
    forks: u32,
}

/// The planner's evidence, by conversation binding `B`. Every step is a lookup in an ordered map; the eviction finds
/// the binding of the fewest forks (the smallest binding among equals, as the old scan did) by an ordered index.
#[derive(Clone, Debug)]
pub struct TailPlanner<B> {
    evidence: BTreeMap<B, Evidence>,
    by_forks: BTreeSet<(u32, B)>,
}

impl<B> Default for TailPlanner<B> {
    fn default() -> Self {
        Self { evidence: BTreeMap::new(), by_forks: BTreeSet::new() }
    }
}

impl<B: Ord + Clone> TailPlanner<B> {
    /// Whether the planner prepares `binding`'s next tail: until its tails have been judged, and then only while
    /// turns reuse enough of them.
    pub fn prepares(&self, binding: &B, settings: PlannerSettings) -> bool {
        let min_reuse = f64::from(settings.min_reuse_permille) / 1000.0;
        self.evidence.get(binding).is_none_or(|seen| seen.forks < settings.min_forks || seen.reuse >= min_reuse)
    }

    /// Takes one fork's report into `binding`'s evidence: the share of its prepared tail the turn reused (nothing
    /// for a prepare that prepared no token).
    pub fn learn(&mut self, binding: &B, prepared_tokens: u64, reused_tokens: u64, settings: PlannerSettings) {
        let room = settings.bindings.min(PLANNER_BINDINGS_AT_MOST);
        if room == 0 {
            self.evidence.clear();
            self.by_forks.clear();
            return;
        }

        let share = if prepared_tokens == 0 {
            0.0
        } else {
            reused_tokens as f64 / prepared_tokens as f64
        };
        // Keep this binding out of the eviction index until the other bindings fit.
        let forks = if let Some(seen) = self.evidence.get_mut(binding) {
            self.by_forks.remove(&(seen.forks, binding.clone()));
            let weight = f64::from(settings.weight_permille) / 1000.0;
            seen.reuse += weight * (share - seen.reuse);
            seen.forks = seen.forks.saturating_add(1);
            let forks = seen.forks;
            while self.evidence.len() > room {
                self.evict_least();
            }
            forks
        } else {
            while self.evidence.len() >= room {
                self.evict_least();
            }
            self.evidence.insert(binding.clone(), Evidence { reuse: share, forks: 1 });
            1
        };
        self.by_forks.insert((forks, binding.clone()));
    }

    fn evict_least(&mut self) {
        let (_, least) = self.by_forks.pop_first().expect("at least one other binding is indexed");
        self.evidence.remove(&least);
    }

    /// The reuse learned for `binding` and its forks.
    pub fn evidence_of(&self, binding: &B) -> Option<(f64, u32)> {
        self.evidence.get(binding).map(|seen| (seen.reuse, seen.forks))
    }
}

/// The park numbers, each a Setting of the pack (`local.session.park_idle_after_secs`,
/// `local.session.snapshot_min_frontier_tokens`); `Default` is today's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParkSettings {
    pub idle_after_secs: u64,
    pub snapshot_min_frontier_tokens: u64,
}

impl Default for ParkSettings {
    fn default() -> Self {
        Self { idle_after_secs: 300, snapshot_min_frontier_tokens: 1700 }
    }
}

/// Pressure: a device with less than this many headrooms free past its rows and holds parks its candidates at once.
// CHOICE[recipe-constants]
pub const PARK_PRESSURE_HEADROOMS: u64 = 2;
const MIB: u64 = 1024 * 1024;

/// `bytes` in MiB, rounded up.
pub fn mib(bytes: u64) -> u64 {
    bytes.div_ceil(MIB)
}

/// Whether a device is under pressure: the room it has past [`PARK_PRESSURE_HEADROOMS`] headrooms is none.
/// `room_past_pressure_mib` is `None` when no ledger knows it.
pub fn device_pressed(room_past_pressure_mib: Option<u64>) -> bool {
    room_past_pressure_mib == Some(0)
}

/// Whether the device room past one headroom leaves room for `bytes`: `true` when no room is known, the worker's own
/// answer then deciding.
pub fn device_has_room(room_past_headroom_mib: Option<u64>, bytes: u64) -> bool {
    room_past_headroom_mib.is_none_or(|room| room >= mib(bytes))
}

/// Whether a candidate session is due to park: idle long enough, or on a device under pressure.
pub fn park_due(idle_secs: u64, pressed: bool, settings: ParkSettings) -> bool {
    idle_secs >= settings.idle_after_secs || pressed
}

/// Whether a checkpoint is worth a snapshot (parked, or restored from one): at least the frontier floor.
pub fn worth_a_snapshot(frontier_tokens: u64, settings: ParkSettings) -> bool {
    frontier_tokens >= settings.snapshot_min_frontier_tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tails_are_prepared_until_judged_then_only_while_reused() {
        let settings = PlannerSettings::default();
        let mut planner = TailPlanner::default();
        for _ in 0..3 {
            assert!(planner.prepares(&1_u32, settings));
            planner.learn(&1, 100, 0, settings);
        }
        assert!(!planner.prepares(&1, settings), "three forks, nothing reused");
        planner.learn(&2, 100, 100, settings);
        planner.learn(&2, 100, 0, settings);
        let (reuse, forks) = planner.evidence_of(&2).unwrap();
        assert_eq!(forks, 2);
        assert!((reuse - 0.7).abs() < 1e-12, "the first report is taken whole, the next at weight 0.3");
        planner.learn(&3, 0, 0, settings);
        assert_eq!(planner.evidence_of(&3), Some((0.0, 1)));
    }

    #[test]
    fn tail_planner_enforces_zero_room_and_shrinking_binding_cap() {
        let mut settings = PlannerSettings::default();
        let mut planner = TailPlanner::default();
        for binding in [1, 2, 2, 3, 3, 4, 4, 5, 5, 5] {
            planner.learn(&binding, 1, 1, settings);
        }

        settings.bindings = 3;
        planner.learn(&1, 1, 1, settings);
        assert_eq!(planner.evidence.len(), 3);
        assert_eq!(planner.evidence_of(&1), Some((1.0, 2)));
        assert_eq!(planner.by_forks, BTreeSet::from([(2, 1), (2, 4), (3, 5)]));

        settings.bindings = 2;
        planner.learn(&6, 1, 0, settings);
        assert_eq!(planner.evidence.len(), 2);
        assert_eq!(planner.evidence_of(&6), Some((0.0, 1)));
        assert_eq!(planner.by_forks, BTreeSet::from([(1, 6), (3, 5)]));

        settings.bindings = 0;
        planner.learn(&5, 1, 1, settings);
        assert!(planner.evidence.is_empty());
        assert!(planner.by_forks.is_empty());
    }

    #[test]
    fn a_session_parks_when_idle_or_pressed_and_only_above_the_frontier_floor() {
        let settings = ParkSettings::default();
        assert!(!park_due(299, false, settings));
        assert!(park_due(300, false, settings));
        assert!(park_due(0, device_pressed(Some(0)), settings));
        assert!(!device_pressed(None) && !device_pressed(Some(1)));
        assert!(!worth_a_snapshot(1699, settings) && worth_a_snapshot(1700, settings));
        assert!(device_has_room(None, u64::MAX));
        assert!(device_has_room(Some(2), 2 * MIB) && !device_has_room(Some(2), 2 * MIB + 1));
    }
}
