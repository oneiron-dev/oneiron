//! The `release` pack: one checked filing per request, and one local decision that it is ready.
//!
//! `release.file` keeps what a trusted checker found about one exact manifest, `release.read` shows the current filing
//! at its exact place, and `release.publish` marks that one revision ready for the publisher it names. The Gate alone
//! judges who may call each, asks, and runs a held act again. Ready is a row of this vault: nothing is sent.
//!
//! A well-formed filing need not carry a covering verdict: it can be read, and it cannot be made ready.
//!
//! A host adds the pack with two calls, [`declaration`] and [`body`], and reads its forms with [`forms()`].

pub mod admission;
mod body;
mod declaration;
pub mod filing;
pub mod forms;
pub mod inspection;
pub mod requirements;
pub mod rows;
#[cfg(test)]
mod tests;

pub use body::ReleaseBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("release");

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;

    /// The checker files one immutable revision of a request's manifest and verdict.
    pub const FILE: Name = Name::new("release.file");
    /// The current filing of a request at the call's exact place.
    pub const READ: Name = Name::new("release.read");
    /// The publisher's one decision: this revision is ready.
    pub const PUBLISH: Name = Name::new("release.publish");
}

/// Its effects: rows of this vault alone, none guarded and none outside.
pub mod effects {
    use core_pack_api::base::register::Name;

    pub const ROWS: Name = Name::new("release.rows");
}

/// The words its receipts and refusals end in.
pub mod words {
    use core_pack_api::base::register::Name;

    /// The end of the one receipt that made a request ready.
    pub const READY: Name = Name::new("release.ready");

    pub const INVALID: Name = Name::new("release.invalid");
    pub const POLICY: Name = Name::new("release.policy");
    pub const CLOSED: Name = Name::new("release.closed");
    pub const MISSING: Name = Name::new("release.missing");
    pub const STALE: Name = Name::new("release.stale");
    pub const PUBLISHER: Name = Name::new("release.publisher");
    pub const PARTS: Name = Name::new("release.parts");
    pub const VERDICT: Name = Name::new("release.verdict");

    /// Every word a refusal of this pack says.
    pub const ERRORS: &[Name] = &[
        INVALID, POLICY, CLOSED, MISSING, STALE, PUBLISHER, PARTS, VERDICT,
    ];
}

/// The compiled body, pinned to [`declaration`].
pub fn body() -> ReleaseBody {
    ReleaseBody::new()
}

/// Every form the declaration names, once each, with its Rust type: [`forms::walk`].
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
