//! The vault's own mail service (`nativemail`): a mailbox is made and read back on a mail server the vault names
//! (no close is known: `release` and `signals` answer `identity.not_offered`). It fills ONE port,
//! `identity.provider`, which the pack `identity` offers; it keeps one row per make whose outcome is not known yet
//! (`nativemail.make`: the journalled request and the server, no account, no address), offers no verb of its own and
//! runs no job. The fetch and the submission of mail on that server are `mail`'s (the brief, section 8).
//!
//! Names: every name the pack declares is a constant here.

pub mod body;
pub mod declaration;
pub mod forms;
pub mod report;
pub mod wire;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_body;

pub use body::{NativeMail, body};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;

/// The pack's name.
pub const PACK: Name = Name::new("nativemail");

/// The pack's Setting keys.
pub mod keys {
    use super::Name;
    /// The mail server the pack's requests go to: a host name, default empty. With it empty the pack offers no
    /// address. RISKY: the broker places the server's key into requests to the host this key names.
    pub const SERVER: Name = Name::new("nativemail.server");
    /// The mail domain the Owner bound for that server: Text, default empty. Set: a mailbox is made only on it, and
    /// only when the server's whole list holds it by name; empty: the server's one eligible domain. RISKY, the same
    /// places as `nativemail.server` (the lead's ruling on MED 5 of the third reading; old `native_mail.rs` 432-442).
    pub const DOMAIN: Name = Name::new("nativemail.domain");
    /// The server's kept login, as the Owner's `secret.put` answered it: Text, the hex of the login's stored id,
    /// default empty. Empty: `provision` and `prove` send nothing. The core gives a kept value its own id at the put,
    /// so the pack cannot derive it (NMAIL-LOGIN-HANDLE). RISKY, the same places as `nativemail.server`: the broker
    /// places this login's value into the pack's requests.
    pub const LOGIN: Name = Name::new("nativemail.login");
}

/// The entries that fill `identity.provider`: one per operation.
pub mod entries {
    use super::Name;
    pub const DESCRIBE: Name = Name::new("nativemail.describe");
    pub const PROVISION: Name = Name::new("nativemail.provision");
    pub const PROVE: Name = Name::new("nativemail.prove");
    pub const RELEASE: Name = Name::new("nativemail.release");
    pub const SIGNALS: Name = Name::new("nativemail.signals");
    /// The entry at which the core tells the make's outcome (only the core calls it): the far side's answer is read.
    pub const MAKE_OUTCOME: Name = Name::new("nativemail.make_outcome");
}

/// The effect the make declares: a mailbox made. It is not a row of the vault. And the outcome entry's: what the
/// server answered kept on the make's row, and told to the offerer.
pub mod effects {
    use super::Name;
    pub const MAILBOX_MADE: Name = Name::new("nativemail.mailbox_made");
    pub const MAKE_OUTCOME_KEPT: Name = Name::new("nativemail.make_outcome_kept");
}

/// The pack's one table: a row per make key (`forms::MakeRow`).
pub mod kinds {
    use super::Name;
    pub const MAKE: Name = Name::new("nativemail.make");
}

/// The key of the row kept for the make journalled under `key` (the offerer's `ProvisionRequest.key`).
pub fn make_row_key(key: Id) -> core_pack_api::rows::store::RowKey {
    core_pack_api::rows::store::RowKey::by_id(kinds::MAKE, key)
}

/// The port the server's requests leave through. The base host fills it; no pack calls it.
pub mod server_port {
    use super::Name;
    pub const PORT: Name = Name::new("nativemail.server_api");
    /// A read of the server: the session, and every JMAP get and query.
    pub const READ: Name = Name::new("nativemail.server_api.read");
    /// The make of an account: an effect; a lost answer is settled by `prove`, which reads the account back.
    pub const MAKE: Name = Name::new("nativemail.server_api.make");
}

/// Purposes of the ids this pack makes.
pub mod purposes {
    use super::Purpose;
    /// The handle of the server's kept login, and of its account at the server: made from the server's host.
    pub const SERVER_LOGIN: Purpose = Purpose::new("nativemail.server_login");
    /// The key of one observation of the server's host about one identity (`report::observation_key`).
    pub const OBSERVATION: Purpose = Purpose::new("nativemail.observation");
    pub const ALL: &[Purpose] = &[SERVER_LOGIN, OBSERVATION];
}

/// The handle of the kept login (the server's key) the Owner binds for the server at `server`: the broker places
/// the value at the send. The pack never holds it. Another tool makes the same id the same way.
pub fn server_login(server: &str) -> Id {
    Id::of(purposes::SERVER_LOGIN, &[server.trim().to_ascii_lowercase().as_bytes()])
}
