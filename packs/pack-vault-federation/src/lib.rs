//! The **vault-federation** pack (`fed`): two vaults that stay two. The pack PREPARES AND SHOWS: an offer of
//! terms, an invite, the link between one person in both vaults. It authorizes nothing: a pact with another vault
//! is Grant's (`core_pack_api::decls::grant::PactTerms`, signed by both Owners in Grant's own acts), and no row of
//! this pack makes one live, signs one or stands for one. In this build nothing leaves the vault.
//!
//! Every name the pack declares is a constant here. The pure rules ported from the old code sit in modules of
//! their own (`PORTED.md` says from where).

mod body;
mod declaration;
pub mod delivery_ledger;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod diverged_copy_ask;
pub mod forms;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod guest_envelope;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod inquiry_edge;
pub mod key_succession;
pub(crate) mod pact_terms;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod person_link;
pub mod received_place;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod relationship_label;
pub mod sync_merge;
#[allow(dead_code)] // no verb calls it yet: PORTED.md names its first caller
pub(crate) mod unsend;

#[cfg(test)]
mod tests;

pub use body::FedBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("fed");

/// Its kinds.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// Terms prepared here for another vault, not signed by anyone: ids, places and powers, no key record. A table of
    /// the pack's, written from the row of each project of this vault its shares name, so an erase of one takes the
    /// offer. Read by `fed`'s own verbs alone; it grants nothing.
    pub const OFFER: Name = Name::new("fed.offer");
    /// An invite: the hash of a link's token, who made it, its state. A plain table of the pack's.
    pub const INVITE: Name = Name::new("fed.invite");
    /// "This person here and that person in the other vault are one": a table of the pack's, keyed under the person
    /// here and written from that person's row, so an erase of the person takes it. Ids and a state. Read by `fed`'s
    /// own verbs alone: the kind declares no shared reader rule, so a pack that hears it is handed no link.
    pub const PERSON_LINK: Name = Name::new("fed.person_link");
    /// The actor of an admitted delivery, not a member of this vault.
    pub const GUEST_ACTOR: Name = Name::new("fed.guest_actor");
}

/// Purposes for ids derived by this pack.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    pub const GUEST_ACTOR: Purpose = Purpose::new("fed.guest_actor");
}

/// Each verb names its ordinary power. The nine live verbs also have distinct `fed.power.*` act powers.
/// The Owner holds all nine. The Admin preset grants `fed.power.read`, `fed.power.offer.withdraw`,
/// `fed.power.invite.revoke` and `fed.power.link.remove`.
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

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("fed.rows");

/// Names of the core it leans on, as the core publishes them.
pub mod others {
    use core_pack_api::base::register::Name;
    /// The core's kind of a person: a link is about one and goes with their erase.
    pub const PERSON: Name = Name::new("people.person");
    /// The core's kind of a project: an offer goes with the erase of each project of this vault its shares name.
    pub const PROJECT: Name = Name::new("project.project");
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
    /// The call's place holds as many open offers as this build keeps there (a ceiling in code): withdraw one first.
    pub const TOO_MANY_OPEN_OFFERS: Name = Name::new("fed.too_many_open_offers");
    /// No open offer by that id at the call's place.
    pub const NO_SUCH_OFFER: Name = Name::new("fed.no_such_offer");
    /// No invite by that link at the call's place.
    pub const NO_SUCH_INVITE: Name = Name::new("fed.no_such_invite");
    /// The link named is an invite this vault made itself, or one it revoked: no draft is prepared from it here.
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
    /// A share names a place that is not one project the act is shown: nothing of the terms is kept.
    pub const PLACE_NOT_RESOLVED: Name = Name::new("fed.place_not_resolved");
    /// The terms carry a party's key record: this build keeps no key bytes a caller chose.
    pub const KEY_RECORD_NOT_KEPT: Name = Name::new("fed.key_record_not_kept");
    /// The terms show nothing on either side: no place is named, so no erase would reach their row. Nothing kept.
    pub const TERMS_SHOW_NOTHING: Name = Name::new("fed.terms_show_nothing");
    /// An opening, a party's vault, a link, or a person link's other vault is the id of a project or a person of
    /// this vault the act is shown (or a link's person there is a row here that is no person): those ids name the
    /// pact, vaults and another vault's person, never a place here. Nothing kept.
    pub const ID_OF_THIS_VAULT: Name = Name::new("fed.id_of_this_vault");
    /// The row was written from a place, and Memory gave no answer for its sources: it is not written again
    /// without its lineage. Nothing changed.
    pub const SOURCES_NOT_ANSWERED: Name = Name::new("fed.sources_not_answered");
    pub const ALL: &[Name] = &[UNREADABLE, OWNER_ONLY, TERMS_MALFORMED, TOO_LARGE, PLACE_NOT_RESOLVED, KEY_RECORD_NOT_KEPT, TERMS_SHOW_NOTHING, ID_OF_THIS_VAULT, SOURCES_NOT_ANSWERED, TOO_MANY_OPEN_OFFERS, NO_SUCH_OFFER, NO_SUCH_INVITE, INVITE_NOT_REDEEMABLE, NO_SUCH_PERSON, NO_SUCH_LINK, PACT_ACT_NOT_JOINED, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> FedBody {
    FedBody::new()
}

/// Every form of the pack's verbs, for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
