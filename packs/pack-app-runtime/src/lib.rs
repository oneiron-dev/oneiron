//! The **app** pack (`pack-app-runtime`): the server side of an agent-made page. A server side is off for each
//! artifact until a person turns it on; a request reaches the app's handler, run as a guest through the core's
//! runner port; the guest's way into the vault is its imports alone, answered by this body; the app keeps keys and
//! values of its own.
//!
//! A host adds it with [`declaration`] and [`body`]. Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod exchange;
pub mod forms;
pub mod request;

#[cfg(test)]
mod tests;

pub use body::{AppBody, app_prefix};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("app");

/// The file in an app's pinned tree that names its handler (old `BACKEND_MANIFEST_PATH`).
// NAMES[artifacts]: a pinned tree is not read today (`Pinned::Tree` answers `artifacts.form_refused`), so
// `app.enable` is handed the handler's path and code; the name of the manifest stays the old one.
pub const MANIFEST_PATH: &str = "oneiron.backend.json";

/// Its two kinds of row, each in a table of its own. Both are read by the readers of the artifact they were written
/// from and go with that artifact's erase (the erase takes a row that names it as a source).
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One artifact's server side: the handler's path, its code (large bytes the row uses), on or off. Key: the
    /// app's prefix ([`crate::body::app_prefix`]) then `/backend`.
    pub const BACKEND: Name = Name::new("app.backend");
    /// One key of one app's state: a value and its revision. Key: the app's prefix, `/s/`, then the key's bytes.
    pub const STATE: Name = Name::new("app.state");
}

/// Its verbs. The power of each is [`POWER_ADMIN`], except `app.handle`, whose power is its own name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Turn on the server side of one artifact (with a handler: set it; without: turn the one there back on).
    pub const ENABLE: Name = Name::new("app.enable");
    /// Turn it off; the handler and the state stay.
    pub const DISABLE: Name = Name::new("app.disable");
    /// One request to the app, answered by its handler run as a guest.
    pub const HANDLE: Name = Name::new("app.handle");
    /// The app's state, every key.
    pub const STATE_READ: Name = Name::new("app.state.read");
    /// Write one key if its revision is the one expected (the same rule as the guest's import).
    pub const STATE_COMPARE_AND_SET: Name = Name::new("app.state.compare_and_set");
    /// Delete every key of the app's state.
    pub const STATE_CLEAR: Name = Name::new("app.state.clear");
}

/// The power of every verb but `app.handle`: given by name, in no role preset. The brief's `app.admin`: the core
/// resolves a power only to a verb's name, so it is `app.enable`'s.
pub const POWER_ADMIN: Name = verbs::ENABLE;

/// The one effect its writes reach: the rows of apps change. Unguarded.
pub const EFFECT_APP_ROWS: Name = Name::new("app.rows");

/// The guest's imports: the only way a handler reaches the vault. Each is answered by this body inside the act of
/// `app.handle`; none is handed to the runner.
pub mod imports {
    use core_pack_api::base::register::Name;
    /// Read one key of the app's own state: args `StateKeyed`, answer `Option<StateSeen>`.
    pub const STATE_READ: Name = Name::new("app.import.state_read");
    /// Write one key of the app's own state: args `StateWrite`, answer `StateWritten`.
    pub const STATE_WRITE: Name = Name::new("app.import.state_write");
    /// Compare-and-set one key: args `StateSwap`, answer `StateWritten` or refused `app.state_changed`.
    pub const STATE_COMPARE_AND_SET: Name = Name::new("app.import.state_compare_and_set");
    /// Call a verb under the app's own Grant: args `VerbCalled`. Refused `app.no_app_grant` while G39 is open.
    pub const CALL_VERB: Name = Name::new("app.import.call_verb");
    /// All four, as `RunnerStart::imports` names them.
    pub const ALL: [Name; 4] = [STATE_READ, STATE_WRITE, STATE_COMPARE_AND_SET, CALL_VERB];
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. The pack that fills the core's runner port for an app's handler (default `sandbox`): the core keeps
    /// no default filler, the caller names it from a Setting of its own.
    pub const RUNNER: Name = Name::new("app.runner");
    /// RISKY. The fence an app's handler is asked to run behind, a name of the runner pack's.
    pub const RUNNER_FENCE: Name = Name::new("app.runner.fence");
}

/// The words of its refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The artifact has no server side, or it is off.
    pub const NO_BACKEND: Name = Name::new("app.no_backend");
    /// The handler trapped, ran out of budget, or answered no response.
    pub const HANDLER_FAILED: Name = Name::new("app.handler_failed");
    /// A compare-and-set that lost: the key's revision is not the one expected.
    pub const STATE_CHANGED: Name = Name::new("app.state_changed");
    /// The guest asked for a verb while the app holds no Grant of its own (need G39).
    pub const NO_APP_GRANT: Name = Name::new("app.no_app_grant");
    /// The artifact named is not shown to the act at the call's place.
    pub const NO_SUCH_ARTIFACT: Name = Name::new("app.no_such_artifact");
    /// The arguments do not read as the verb's input form, or a handler's path or code is empty.
    pub const INPUT_UNREADABLE: Name = Name::new("app.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("app.no_such_entry");
    pub const ERROR_ALL: &[Name] =
        &[NO_BACKEND, HANDLER_FAILED, STATE_CHANGED, NO_APP_GRANT, NO_SUCH_ARTIFACT, INPUT_UNREADABLE, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AppBody {
    AppBody::new()
}
