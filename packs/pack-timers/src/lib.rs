//! The `timers` pack: a resident's own alarm.
//!
//! A person or an agent arms a TIMER with words of its own: once at a moment, every period, or at a wall time in a
//! zone. When it is due the pack wakes the one who armed it, once, through `dispatch.wake`, and the wake names the
//! timer, whose own row holds the words. There is no clock here: each occurrence is one arming of the core's Schedule
//! ([`verbs::FIRE`], a job armed for one row and one moment), and a firing is the pack's own act under the pack's own
//! Grant.
//!
//! A host adds the pack with two calls, [`declaration`] and [`body`], and reads its forms with [`forms()`].

mod body;
mod declaration;
pub mod forms;
mod rows;
#[cfg(test)]
mod tests;
mod when;

pub use body::TimersBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("timers");

/// The kinds of its rows.
pub mod kinds {
    use core_pack_api::base::register::Name;

    /// A timer: an entity of Memory's whose label is its words.
    pub const TIMER: Name = Name::new("timers.timer");
    /// How a timer is set: who armed it, when it fires, its state. People's acts write it.
    pub const PLAN: Name = Name::new("timers.plan");
    /// One occurrence of a timer, still to come or fired: the row a firing is about, and the cause its wake names.
    pub const OCCURRENCE: Name = Name::new("timers.occurrence");
    /// A watch's carried state: the one value handed from firing to firing, its last answer, and its failure streak.
    pub const WATCH: Name = Name::new("timers.watch");
}

/// Its verbs, each also the power a caller's Grant must name, and its one job.
pub mod verbs {
    use core_pack_api::base::register::Name;

    pub const ARM: Name = Name::new("timers.arm");
    /// Arms a watch: a timer that runs a skill or kept program of its armer's at each firing.
    pub const ARM_WATCH: Name = Name::new("timers.arm_watch");
    /// New words, a new `when`, or both.
    pub const CHANGE: Name = Name::new("timers.change");
    pub const PAUSE: Name = Name::new("timers.pause");
    /// Sets a paused or a disarmed timer going again.
    pub const RESUME: Name = Name::new("timers.resume");
    pub const DISARM: Name = Name::new("timers.disarm");
    /// One timer of the caller's.
    pub const READ: Name = Name::new("timers.read");
    /// Every timer of a place.
    pub const LIST: Name = Name::new("timers.list");
    /// The job, armed for one occurrence at a time. No caller's: the core alone fires it.
    pub const FIRE: Name = Name::new("timers.fire");
    /// The watch job: runs its armer's pinned program as its armer at each firing; the pack's own
    /// code (its rows, its wake) stays under the pack's own Grant alone.
    pub const FIRE_WATCH: Name = Name::new("timers.fire_watch");
}

/// Its Settings: a place may bound its timers. None is bounded by default.
pub mod keys {
    use core_pack_api::base::register::Name;

    /// The most timers that may stand at one place.
    pub const COUNT_MAX: Name = Name::new("timers.count_max");
    /// The shortest time from one firing of a timer to its next, in milliseconds.
    pub const PERIOD_MIN_MS: Name = Name::new("timers.period_min_ms");
}

/// Its one effect: rows of this vault alone.
pub const EFFECT_ROWS: Name = Name::new("timers.rows");

/// The verb of `dispatch` a firing calls.
pub(crate) const DISPATCH_WAKE: Name = Name::new("dispatch.wake");

/// The words its refusals say.
pub mod words {
    use core_pack_api::base::register::Name;

    pub const INPUT_UNREADABLE: Name = Name::new("timers.input_unreadable");
    /// A `when` that can never come: an interval of zero, a wall time past 23:59, a zone nobody knows, a day twice.
    pub const NEVER_DUE: Name = Name::new("timers.never_due");
    pub const NO_SUCH_TIMER: Name = Name::new("timers.no_such_timer");
    pub const NOT_YOURS: Name = Name::new("timers.not_yours");
    /// The act that arms is nobody's: there is no one to wake.
    pub const NOBODY_TO_WAKE: Name = Name::new("timers.nobody_to_wake");
    pub const TOO_MANY: Name = Name::new("timers.too_many");
    pub const PERIOD_TOO_SHORT: Name = Name::new("timers.period_too_short");
    pub const NOT_BY_HAND: Name = Name::new("timers.not_by_hand");
    pub const WAKE_REFUSED: Name = Name::new("timers.wake_refused");
    pub const NO_SUCH_ENTRY: Name = Name::new("timers.no_such_entry");
    pub const NO_SUCH_PROGRAM: Name = Name::new("timers.no_such_program");
    pub const NOT_YOUR_PROGRAM: Name = Name::new("timers.not_your_program");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NEVER_DUE,
        NO_SUCH_TIMER,
        NOT_YOURS,
        NOBODY_TO_WAKE,
        TOO_MANY,
        PERIOD_TOO_SHORT,
        NOT_BY_HAND,
        WAKE_REFUSED,
        NO_SUCH_ENTRY,
        NO_SUCH_PROGRAM,
        NOT_YOUR_PROGRAM,
    ];
}

/// The compiled body, pinned to [`declaration`].
pub fn body() -> TimersBody {
    TimersBody::new()
}

/// Every form the declaration names, once each, with its Rust type.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
