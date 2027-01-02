//! The **feedback** pack: built-in, configurable, grant-based local vault feedback and
//! global anonymous Oneiron feedback with native Check-In approval.
//!
//! A host links this pack with [`declaration`], [`body`], and [`forms`].

mod body;
pub mod check;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::FeedbackBody;
pub use declaration::{PACK_TEXT, VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("feedback");

/// The kinds of row declared by this pack.
pub mod kinds {
    use core_pack_api::base::register::Name;

    /// An indexed local feedback entity stored in Memory's entity table (`TABLE_ENTITY`).
    pub const ITEM: Name = Name::new("feedback.item");
    /// An audit row recording one global feedback submission, keyed by `cx.act`.
    pub const GLOBAL_SENT: Name = Name::new("feedback.global_sent");
}

/// The pack's outside HTTP port and operation.
pub mod ports {
    use core_pack_api::base::register::Name;

    /// Outside port through which global anonymous feedback requests leave.
    pub const ENDPOINT: Name = Name::new("feedback.endpoint");
    /// Journaled outside send operation (`POST /feedback`).
    pub const SEND: Name = Name::new("feedback.endpoint.send");
}

/// The vault-only risky Settings declared by this pack.
pub mod keys {
    use core_pack_api::base::register::Name;

    /// Optional custom bare ASCII hostname override; empty routes to `oneiron.dev`.
    pub const GLOBAL_HOST: Name = Name::new("feedback.global_host");
    /// Global feedback kill switch; when `false`, `feedback.global` refuses before any send.
    pub const GLOBAL_ENABLED: Name = Name::new("feedback.global_enabled");
}

/// The verbs declared by this pack.
pub mod verbs {
    use core_pack_api::base::register::Name;

    /// Write: file local vault-scoped feedback at `cx.place`.
    pub const LOCAL: Name = Name::new("feedback.local");
    /// Write: submit anonymous global feedback to Oneiron (or `feedback.global_host`).
    pub const GLOBAL: Name = Name::new("feedback.global");
    /// Read: paginated listing of local and/or global feedback visible at `cx.place`.
    pub const LIST: Name = Name::new("feedback.list");
    /// Read: inspect one local feedback item or global sent audit record at `cx.place`.
    pub const READ: Name = Name::new("feedback.read");
}

/// Effect for local feedback writes (unguarded).
pub const EFFECT_LOCAL: Name = Name::new("feedback.local_rows");
/// Effect for global feedback writes (unguarded).
pub const EFFECT_GLOBAL: Name = Name::new("feedback.global_rows");

/// The error words this pack's acts can refuse with.
pub mod words {
    use core_pack_api::base::register::Name;

    /// Input failed validation or could not decode as the verb's input form.
    pub const INVALID_INPUT: Name = Name::new("feedback.invalid_input");
    /// `feedback.global_host` is not a valid bare ASCII hostname.
    pub const INVALID_HOST: Name = Name::new("feedback.invalid_host");
    /// `feedback.global_enabled` is `false` or unreadable.
    pub const GLOBAL_DISABLED: Name = Name::new("feedback.global_disabled");
    /// Requested feedback item does not exist or is not visible inside `cx.place`.
    pub const NOT_FOUND: Name = Name::new("feedback.not_found");
    /// The outside send did not journal cleanly.
    pub const SEND_NOT_CONFIRMED: Name = Name::new("feedback.send_not_confirmed");

    pub const ERRORS: &[Name] = &[
        INVALID_INPUT,
        INVALID_HOST,
        GLOBAL_DISABLED,
        NOT_FOUND,
        SEND_NOT_CONFIRMED,
    ];
}

/// The compiled body a host links beside [`declaration`].
pub fn body() -> FeedbackBody {
    FeedbackBody::new()
}

/// Registers every input, output, and port form declared by this pack.
pub fn forms(walk: &mut impl FormWalker) {
    forms::forms(walk);
}
