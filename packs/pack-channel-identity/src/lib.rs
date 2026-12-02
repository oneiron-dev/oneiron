//! The **identity** pack (`pack-channel-identity`): which outside address or number speaks for whom.
//!
//! It keeps how someone of the vault comes to hold an address, which one stands on a thread (the passport), and
//! how a binding ends. An identity is a mask and gives no power: the Grant is the person's, and getting an address
//! from a vendor is behind the port [`port::PROVIDER`], which a pack per kind of address fills.
//!
//! A host adds the pack with [`declaration`] (data) and [`body`] (code). The pure rules are modules of their own
//! (values in, values out; `PORTED.md` says where each came from); `body` reads rows and calls them.

pub mod address_form;
pub mod address_life;
pub mod alias;
pub mod assignment;
mod body;
mod declaration;
pub mod forms;
pub mod passport;
pub mod rule_rows;
pub mod selection;
pub mod standing;

#[cfg(test)]
mod tests;

pub use body::{IdentityBody, address_id, address_key, passport_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("identity");

/// The compiled body.
pub fn body() -> IdentityBody {
    IdentityBody::new()
}

/// Its kinds of row. Each is a table of its own under the same name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per platform and address: who it speaks for, its shape, its life, its standing.
    pub const ADDRESS: Name = Name::new("identity.address");
    /// One row per thread: the address that speaks on it. Written from the thread's row, so it goes with it.
    pub const PASSPORT: Name = Name::new("identity.passport");
    /// One row per delivery, bounce, complaint or reply seen for an address. Ids, a sort and a moment.
    pub const SIGNAL: Name = Name::new("identity.signal");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SELECT: Name = Name::new("identity.select");
    pub const READ: Name = Name::new("identity.read");
    /// The passport of a thread, at the first send: it never changes one that stands.
    pub const PIN: Name = Name::new("identity.pin");
    /// The owner's change of a thread's passport. In no role's preset.
    pub const REPIN: Name = Name::new("identity.repin");
    pub const BIND: Name = Name::new("identity.bind");
    pub const UNBIND: Name = Name::new("identity.unbind");
    pub const REQUEST: Name = Name::new("identity.request");
    pub const RELEASE: Name = Name::new("identity.release");
    pub const ROTATE: Name = Name::new("identity.rotate");
    /// The job armed for one requested address: it asks the provider's `prove` and settles the row.
    pub const SETTLE: Name = Name::new("identity.settle");
    /// A signal seen for an address, written by the one who saw it (a platform pack, the entry that hears).
    pub const SIGNAL: Name = Name::new("identity.signal.note");
    /// The entry that fills [`crate::port::MAKE_TOLD`]: a provider's own act tells what became of a make.
    pub const MAKE_TOLD: Name = Name::new("identity.make_told");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The rule rows: which face speaks for which relationship.
    pub const SELECT_RULES: Name = Name::new("identity.select.rules");
    /// Seconds in which a released address of the vault's own is given to nobody else. RISKY.
    pub const RELEASE_HOLD: Name = Name::new("identity.release.hold");
    /// The mode a newly bound account of the owner's starts at for sends. RISKY.
    pub const DELEGATED_START_MODE: Name = Name::new("identity.delegated.start_mode");
    /// Per mille of an address's sends at which its standing is constrained or degraded.
    pub const STANDING_MARKS: Name = Name::new("identity.standing.marks");
    /// Counts of an address's signals from which it is warming or good.
    pub const STANDING_WARMUP: Name = Name::new("identity.standing.warmup");
    /// After how long a request with no known outcome is looked up through the provider's `prove`.
    pub const SETTLE_AFTER_MS: Name = Name::new("identity.settle.after_ms");
}

/// The port a provider of addresses fills, and its five operations. Every one answers inside the vault.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const PROVIDER: Name = Name::new("identity.provider");
    pub const DESCRIBE: Name = Name::new("identity.provider.describe");
    pub const PROVISION: Name = Name::new("identity.provider.provision");
    pub const PROVE: Name = Name::new("identity.provider.prove");
    pub const RELEASE: Name = Name::new("identity.provider.release");
    pub const SIGNALS: Name = Name::new("identity.provider.signals");
    /// The one operation the identity pack fills ITSELF: a provider's own act (the outcome entry of its make)
    /// tells what became of a make it journalled. A fill inside a pack's own work is asked of nobody.
    pub const MAKE_TOLD: Name = Name::new("identity.provider.make_told");
}

/// The effects its writes reach. Unguarded: rows of its own change; a request to a vendor is the filler's.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ADDRESS_ROWS: Name = Name::new("identity.address_rows");
    pub const PASSPORT_ROWS: Name = Name::new("identity.passport_rows");
    pub const SIGNAL_ROWS: Name = Name::new("identity.signal_rows");
    /// An address is asked of, or given back to, its provider through the port.
    pub const PROVISION: Name = Name::new("identity.provision");
}

/// The words its refusals and its receipts end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// No address fits: no passport, no rule's face with a live address. No other face is offered.
    pub const NONE_FITS: Name = Name::new("identity.none_fits");
    /// The address is held back after a release: `identity.release.hold` says for how long.
    pub const HELD_BACK: Name = Name::new("identity.held_back");
    /// The address has a live holder already.
    pub const ADDRESS_TAKEN: Name = Name::new("identity.address_taken");
    /// No address stands under that id for this reader.
    pub const NO_SUCH_ADDRESS: Name = Name::new("identity.no_such_address");
    /// The shape or the provider does not offer the step (a rotate or a hold of a delegated account).
    pub const NOT_OFFERED: Name = Name::new("identity.not_offered");
    /// The step is not an edge of the address's life from the state it is in.
    pub const NO_SUCH_STEP: Name = Name::new("identity.no_such_step");
    /// The thread's passport names another address; only a replacing pin changes it.
    pub const THREAD_PINNED: Name = Name::new("identity.thread_pinned");
    /// The address is not live: it cannot be pinned on a thread.
    pub const NOT_LIVE: Name = Name::new("identity.not_live");
    /// The provider answered that it could not do it.
    pub const PROVIDER_FAILED: Name = Name::new("identity.provider_failed");
    /// An address of the vault's own is asked for an agent; this one would speak for a human (who binds an account).
    pub const NOT_AN_AGENTS: Name = Name::new("identity.not_an_agents");
    /// The row does not hold the address its own key is made from: nothing is asked of a provider for it.
    pub const NOT_ITS_ROWS: Name = Name::new("identity.address_not_its_rows");
    pub const UNREADABLE: Name = Name::new("identity.unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("identity.no_such_entry");
    pub const ERRORS: &[Name] =
        &[NONE_FITS, HELD_BACK, ADDRESS_TAKEN, NO_SUCH_ADDRESS, NOT_OFFERED, NO_SUCH_STEP, THREAD_PINNED, NOT_LIVE, PROVIDER_FAILED, NOT_AN_AGENTS, NOT_ITS_ROWS, UNREADABLE, NO_SUCH_ENTRY];

    pub const REQUESTED: Name = Name::new("identity.requested");
    pub const PROVISIONED: Name = Name::new("identity.provisioned");
    pub const BOUND: Name = Name::new("identity.bound");
    pub const UNBOUND: Name = Name::new("identity.unbound");
    pub const ROTATED: Name = Name::new("identity.rotated");
    pub const HELD_BACK_NOW: Name = Name::new("identity.held_back_now");
    /// Held back in the vault alone: the provider offers no release, and its account still stands there.
    pub const HELD_BACK_HERE: Name = Name::new("identity.held_back_here");
    /// A requested address whose make made nothing is no more.
    pub const NOT_MADE: Name = Name::new("identity.not_made");
    pub const PINNED: Name = Name::new("identity.pinned");
    pub const RECEIPTS: &[Name] = &[REQUESTED, PROVISIONED, BOUND, UNBOUND, ROTATED, HELD_BACK_NOW, HELD_BACK_HERE, NOT_MADE, PINNED];
}
