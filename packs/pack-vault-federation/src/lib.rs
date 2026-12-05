//! The **vault-federation** pack (`fed`): two vaults that stay two. The pack PREPARES AND SHOWS: an offer of
//! terms, an invite, the link between one person in both vaults. It authorizes nothing: a pact with another vault
//! is Grant's (`core_pack_api::decls::grant::PactTerms`, signed by both Owners in Grant's own acts), and no row of
//! this pack makes one live, signs one or stands for one. In this build nothing leaves the vault.
//!
//! Every name the pack declares is a constant here. The pure rules ported from the old code sit in modules of
//! their own (`PORTED.md` says from where).

mod body;
mod declaration;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod delivery_ledger;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod diverged_copy_ask;
pub mod forms;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod guest_envelope;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod inquiry_edge;
pub(crate) mod pact_terms;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod person_link;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod received_place;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod relationship_label;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod unsend;

#[cfg(test)]
mod tests;

pub use body::FedBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("fed");

/// Its kinds.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// Terms prepared here for another vault, not signed by anyone: ids, key records, places and powers. A plain
    /// table of the pack's; it grants nothing.
    pub const OFFER: Name = Name::new("fed.offer");
    /// An invite: the hash of a link's token, who made it, its state. A plain table of the pack's.
    pub const INVITE: Name = Name::new("fed.invite");
    /// "This person here and that person in the other vault are one": a table of the pack's, keyed under the person
    /// here and written from that person's row, so an erase of the person takes it. Ids and a state.
    pub const PERSON_LINK: Name = Name::new("fed.person_link");
}

/// Its verbs. Each is also the power a caller's Grant must name. No role preset gives one: the Owner holds all.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const OFFER_MAKE: Name = Name::new("fed.offer.make");
    pub const OFFER_WITHDRAW: Name = Name::new("fed.offer.withdraw");
    pub const INVITE_MAKE: Name = Name::new("fed.invite.make");
    pub const INVITE_REVOKE: Name = Name::new("fed.invite.revoke");
    pub const INVITE_REDEEM: Name = Name::new("fed.invite.redeem");
    /// Closed until the Gate joins Grant's signed acts of a pact: a READ that refuses `fed.pact_act_not_joined`.
    pub const ACCEPT: Name = Name::new("fed.accept");
    /// Closed like [`ACCEPT`].
    pub const END: Name = Name::new("fed.end");
    pub const LINK_PUT: Name = Name::new("fed.link.put");
    pub const LINK_CONFIRM: Name = Name::new("fed.link.confirm");
    pub const LINK_REMOVE: Name = Name::new("fed.link.remove");
    pub const READ: Name = Name::new("fed.read");
}

/// Its Settings, all at the vault. Three are RISKY (a secret leaving, outside text steering an agent, data with
/// no copy); the rest are normal.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. What crosses to another vault holds no roster, Grant, log, count or shape of this vault and no
    /// secret in custody. Guards a secret leaving.
    pub const WRAPPER_STRIPS_VAULT_SHAPE: Name = Name::new("fed.wrapper.strips_vault_shape");
    /// RISKY. A received row is read and answered from; it is not proposed as this vault's own belief and is not
    /// delivered to a third vault. Guards a secret leaving and outside text steering an agent.
    pub const RECEIVED_STAYS_FOREIGN: Name = Name::new("fed.received.stays_foreign");
    /// RISKY. A delete that arrives from another vault is admitted only for a row that same vault delivered under
    /// the same Grant. Guards data with no copy.
    pub const PEER_DELETE_ONLY_OWN_DELIVERY: Name = Name::new("fed.peer_delete.only_own_delivery");
    /// `ask`, `honour` or `decline`: the standing reply to an ask to delete.
    pub const UNSEND_REPLY: Name = Name::new("fed.unsend.reply");
    /// Seconds an ask to delete is tried for; then its state is `unreachable`.
    pub const UNSEND_RETRY_UNTIL_S: Name = Name::new("fed.unsend.retry_until_s");
    /// What was received under an ended pact is left out of a read that names no place.
    pub const STALE_LEFT_OUT: Name = Name::new("fed.stale.left_out");
    /// When an invite ends: `when_revoked_or_ended`.
    pub const INVITE_ENDS: Name = Name::new("fed.invite.ends");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("fed.rows");

/// Names of the core it leans on, as the core publishes them.
pub mod others {
    use core_pack_api::base::register::Name;
    /// The core's kind of a person: a link is about one and goes with their erase.
    pub const PERSON: Name = Name::new("people.person");
    /// The fact of a shown `people.person` entity that says whether they are in the vault (`in`, `out`).
    pub const PERSON_STANDING: &str = "standing";
}

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form, or a stored row does not read as its form.
    pub const UNREADABLE: Name = Name::new("fed.unreadable");
    /// Offers, invites and links of another vault are the Owner's: the act was not started by an Owner.
    pub const OWNER_ONLY: Name = Name::new("fed.owner_only");
    /// The terms do not hold on their own: two different vaults with the lower id first, an epoch from 1.
    pub const TERMS_MALFORMED: Name = Name::new("fed.terms_malformed");
    /// The terms name more shares than this build reads (a ceiling in code, on what a caller hands in).
    pub const TOO_LARGE: Name = Name::new("fed.too_large");
    /// No open offer by that id at the call's place.
    pub const NO_SUCH_OFFER: Name = Name::new("fed.no_such_offer");
    /// No invite by that link at the call's place.
    pub const NO_SUCH_INVITE: Name = Name::new("fed.no_such_invite");
    /// The link redeemed is an invite this vault made itself, or one it revoked.
    pub const INVITE_NOT_REDEEMABLE: Name = Name::new("fed.invite_not_redeemable");
    /// No person by that id that the caller is shown and who is in the vault.
    pub const NO_SUCH_PERSON: Name = Name::new("fed.no_such_person");
    /// No link of that person to that person of the other vault.
    pub const NO_SUCH_LINK: Name = Name::new("fed.no_such_link");
    /// The act needs one of Grant's signed acts of a pact (match, narrow, re-sign, end), which the Gate does not
    /// offer to a pack yet. Nothing was written.
    pub const PACT_ACT_NOT_JOINED: Name = Name::new("fed.pact_act_not_joined");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("fed.no_such_entry");
    pub const ALL: &[Name] = &[UNREADABLE, OWNER_ONLY, TERMS_MALFORMED, TOO_LARGE, NO_SUCH_OFFER, NO_SUCH_INVITE, INVITE_NOT_REDEEMABLE, NO_SUCH_PERSON, NO_SUCH_LINK, PACT_ACT_NOT_JOINED, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> FedBody {
    FedBody::new()
}
