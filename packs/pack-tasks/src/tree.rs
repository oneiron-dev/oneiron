//! The role tree and a habit's streak: which role may be a child of which, and the streak made from a habit's
//! check-in children. Pure: values in, values out.
// PORTED FROM crates/oneiron/src/habit.rs and crates/oneiron/src/memory/structural/productivity.rs @ fc850abbb26

use serde::{Deserialize, Serialize};

/// The role of a task's row. One kind of row, six roles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    Task,
    Goal,
    Milestone,
    Habit,
    /// One occurrence of a habit: a child done at once.
    Checkin,
    /// A question to people (or, as a consult, to an agent): a child task assigned to each one asked.
    Ask,
}

impl Role {
    /// The role's word, as a row's field and a refusal spell it (`task`, `goal`, `milestone`, `habit`, `checkin`, `ask`).
    pub fn word(self) -> &'static str {
        todo!("pure module A: the role tree")
    }
    /// The role a word spells; `None` for any other word.
    pub fn from_word(_word: &str) -> Option<Role> {
        todo!("pure module A: the role tree")
    }
}

/// True when a row of the role `child` may hang under a parent of the role `parent` (`None`: no parent).
pub fn may_be_child_of(_child: Role, _parent: Option<Role>) -> bool {
    todo!("pure module A: the role tree")
}

/// A habit's streak, in days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Streak {
    /// The run of days with a check-in that ends today or yesterday; 0 when it is broken.
    pub current: u32,
    /// The longest run of days with a check-in.
    pub longest: u32,
}

/// The streak of a habit whose check-in children fall on these days (days since 1 January 1970, in any order, a day
/// may repeat), read on the day `today`.
pub fn streak(_checkin_days: &[u64], _today: u64) -> Streak {
    todo!("pure module A: the streak")
}
