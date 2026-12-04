//! The pack in a real, rooted vault through the base host, in ONE test binary, beside the landed packs it calls
//! and hears: mail (its own harness with its mail service on loopback, used and not written again), compliance
//! and saved-query. `gate` holds one test per sentence of the gate that passes on the core as it stands; `owed`
//! what every pack owes and the copies of other packs' forms compared byte for byte.

#[path = "../../../pack-mail/tests/mail/harness.rs"]
mod mail;
mod gate;
mod owed;
mod set_up;
