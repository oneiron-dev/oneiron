//! The role tree and a habit's streak: which role may be a child of which, and the streak made from a habit's
//! check-in children. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/habit.rs, crates/oneiron/src/memory/structural/productivity.rs and
// crates/oneiron-store/src/write_envelope/task_body.rs (the nesting matrix, the streak's fold) @ fc850abbb26

use serde::{Deserialize, Serialize};
pub use forms_tasks::Role;

/// True when a row of the role `child` may hang under a parent of the role `parent` (`None`: no parent). The
/// nesting matrix: a milestone under a goal, a task under a milestone, a check-in under a habit; a root of any role
/// is legal. An ask is a question for a piece of work of any role, so it hangs under any role.
pub fn may_be_child_of(child: Role, parent: Option<Role>) -> bool {
    match (parent, child) {
        (None, _) | (Some(_), Role::Ask) => true,
        (Some(parent), child) => matches!((parent, child), (Role::Goal, Role::Milestone) | (Role::Milestone, Role::Task) | (Role::Habit, Role::Checkin)),
    }
}

/// A habit's streak, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Streak {
    /// The run of days in a row that ends at the last day with a check-in.
    pub current: u32,
    /// The longest run of days with a check-in.
    pub longest: u32,
}

/// The streak of a habit whose check-in children fall on these days (days since 1 January 1970, in any order; a
/// day may repeat and counts once). The same days give the same streak in any order.
pub fn streak(checkin_days: &[u64]) -> Streak {
    let mut days = checkin_days.to_vec();
    days.sort_unstable();
    days.dedup();
    let mut streak = Streak::default();
    let mut previous: Option<u64> = None;
    for day in days {
        // Ascending and without repeats, so the difference cannot underflow.
        streak.current = match previous {
            Some(previous) if day - previous == 1 => streak.current.saturating_add(1),
            _ => 1,
        };
        streak.longest = streak.longest.max(streak.current);
        previous = Some(day);
    }
    streak
}
