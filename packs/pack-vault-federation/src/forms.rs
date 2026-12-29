//! The pack's forms (postcard, fields in the order written) and its stored rows. The terms of a pact, its id, its
//! state and how it ends are the CORE's own types (`core_pack_api::decls::grant`): the pack copies none of them.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{PactEndKind, PactId, PactTerms};
use core_pack_api::rows::memory::EntityId;
use core_pack_api::rows::scope::{Moment, Place};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const OFFER_ARGS: Name = Name::new("fed.form.offer_args");
    pub const OFFER_REF: Name = Name::new("fed.form.offer_ref");
    pub const OFFER_ANSWER: Name = Name::new("fed.form.offer_answer");
    pub const INVITE_REF: Name = Name::new("fed.form.invite_ref");
    pub const INVITE_ANSWER: Name = Name::new("fed.form.invite_answer");
    pub const REDEEM_ARGS: Name = Name::new("fed.form.redeem_args");
    pub const ACCEPT_ARGS: Name = Name::new("fed.form.accept_args");
    pub const END_ARGS: Name = Name::new("fed.form.end_args");
    pub const LINK_ARGS: Name = Name::new("fed.form.link_args");
    pub const LINK_ANSWER: Name = Name::new("fed.form.link_answer");
    pub const NOTHING: Name = Name::new("fed.form.nothing");
    pub const READ_ANSWER: Name = Name::new("fed.form.read_answer");
}

/// `fed.offer.make` (`fed.form.offer_args`): the terms to prepare for the other vault, as the core's own form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferArgs {
    pub terms: PactTerms,
}

/// `fed.offer.withdraw` (`fed.form.offer_ref`): an offer by the id [`OfferAnswer::offer`] gave.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferRef {
    pub offer: Id,
}

/// What `fed.offer.make`, `fed.offer.withdraw` and `fed.invite.redeem` answer: ids, a number, a state, where the
/// row's terms came from, and whether THIS call wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswer {
    /// The offer's id: the fingerprint of its terms. The same terms are the same offer.
    pub offer: Id,
    /// The id the pact of these terms would have (`PactTerms::pact_id`): the same in both vaults.
    pub pact: PactId,
    pub epoch: u64,
    pub state: OfferState,
    /// Where the terms of the row that stands came from. A redeem of terms that stood open answers the origin they
    /// had: the row is left as it was.
    pub origin: OfferOrigin,
    /// False: nothing changed. The row stood so already and this call wrote nothing, so there is nothing of this
    /// call to undo (no verb declares an undo; the Owner takes a row back by hand, and only a call that answers true wrote one).
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfferState {
    /// Prepared and shown. It grants nothing and nothing has left.
    Open,
    Withdrawn,
}

/// Where an offer's terms came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OfferOrigin {
    /// An Owner of this vault prepared them (`fed.offer.make`).
    MadeHere,
    /// A local draft an Owner of this vault PREPARED from a link he was handed, named by the hash of its token
    /// (`fed.invite.redeem`). NOTHING IS VERIFIED: neither that the link came from the other vault nor that its
    /// invite lives there (both wait for the way in for another vault's rows, the brief's need G59).
    UnverifiedLink(Id),
}

/// The stored row of `fed.offer`. Ids, places, powers, a state and a moment (both key records empty): no word of
/// content and no person's id (who prepared it is in the Gate's receipt of the act), so no erase of a person leaves a mark here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// The offer's id: the fingerprint of the terms as they were prepared.
    pub offer: Id,
    /// The terms. A WITHDRAWN offer keeps the pact's opening, its epoch and the two vaults' ids and drops what each
    /// side shows: no id of a place stays in a withdrawn offer's row.
    pub terms: PactTerms,
    pub origin: OfferOrigin,
    pub state: OfferState,
    pub changed_at: Moment,
}

/// `fed.invite.make` and `fed.invite.revoke` (`fed.form.invite_ref`): an invite by the HASH of its link's token.
/// The caller's own client makes the token and keeps it: the pack is never handed a token, only a fingerprint of
/// it that the client made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteRef {
    pub link: Id,
}

/// What `fed.invite.make` and `fed.invite.revoke` answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InviteAnswer {
    pub link: Id,
    pub state: InviteState,
    /// False: nothing changed (the invite stood in this state and this call wrote nothing; nothing to undo).
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InviteState {
    Open,
    Revoked,
}

/// The stored row of `fed.invite`: a hash, a state and a moment. Who invited is in the Gate's receipt of the act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub link: Id,
    pub state: InviteState,
    pub changed_at: Moment,
}

/// `fed.invite.redeem` (`fed.form.redeem_args`): in the vault of the Owner who was handed a link, the link's hash
/// and the terms that Owner prepares in answer. It PREPARES a local draft (an open offer whose origin names the
/// link, unverified) unless these terms stand open already.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RedeemArgs {
    pub link: Id,
    pub terms: PactTerms,
}

/// `fed.accept` (`fed.form.accept_args`): the offer whose terms the Owner would sign. CLOSED in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptArgs {
    pub offer: Id,
}

/// `fed.end` (`fed.form.end_args`): the pact to end and how, in the core's own forms. CLOSED in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndArgs {
    pub pact: PactId,
    pub kind: PactEndKind,
}

/// `fed.link.put`, `fed.link.confirm`, `fed.link.remove` (`fed.form.link_args`): a person of this vault and the
/// person of the other vault they are said to be. Ids only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LinkArgs {
    /// A person of this vault (the id of their `people.person` row).
    pub here: Id,
    /// The other vault.
    pub vault: Id,
    /// That vault's id of the person.
    pub there: Id,
}

/// What the three link verbs answer: a state, and whether THIS call wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkAnswer {
    pub state: LinkStateSeen,
    /// False: nothing changed (the link stood in this state and this call wrote nothing; nothing to undo).
    pub changed: bool,
}

/// A link's state. EVERY state of this build is PROVISIONAL: the far end (the other vault's person) is proved by
/// nothing, so no state here says the two are a linked pair that may be used. `Proposed`: put. `ConfirmedHere`:
/// the Owner of THIS vault said yes; it records this side's yes alone. A link is shared with no vault in
/// this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkStateSeen {
    Proposed,
    ConfirmedHere,
    Removed,
}

impl LinkStateSeen {
    /// Whether a link in this state is a LINKED PAIR, usable across a pact: never, in this build. OWED BY THE RUN
    /// THAT JOINS G59 (the old `crates/oneiron/src/federation/coreference.rs`, lines 78 to 96 and 331 to 339, and
    /// `crates/oneiron/src/note/coreference/access.rs`, lines 30 to 45 and 72 to 89): a missing endpoint or one
    /// that is no person is refused on BOTH sides; the two who say yes are distinct authors; both Owners say yes to
    /// this exact pair. Only a state written with the peer's VERIFIED yes may answer true here, and no verb of
    /// this build writes one.
    #[must_use]
    pub const fn is_linked_pair(self) -> bool {
        match self {
            LinkStateSeen::Proposed | LinkStateSeen::ConfirmedHere | LinkStateSeen::Removed => false,
        }
    }
}

/// The stored row of `fed.person_link`, and a link as `fed.read` shows it: ids, a state and a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub persons: LinkArgs,
    pub state: LinkStateSeen,
    pub changed_at: Moment,
}

/// Delivery provenance returned for one vault-resident guest actor in `fed.read`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct GuestOrigin {
    pub origin_vault: [u8; 32],
    pub pact: [u8; 32],
    pub grant: Id,
    pub grant_epoch: u64,
}

/// One vault-resident guest actor and its recorded delivery provenance (`fed.read`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestActorSeen {
    pub actor_id: EntityId,
    pub external_name: String,
    pub place: Place,
    pub record: Id,
    pub origin: GuestOrigin,
    /// The actor id to which replicated foreign claims from this delivery are attributed.
    pub attributed_to: EntityId,
}

/// `fed.read` (input `()`): offers, invites, links and guest actors inside the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAnswer {
    pub offers: Vec<Offer>,
    pub invites: Vec<Invite>,
    pub links: Vec<Link>,
    #[serde(default)]
    pub guests: Vec<GuestActorSeen>,
}

/// Every form the pack's verbs name, once each, including the closed pact verbs.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<OfferArgs>(names::OFFER_ARGS);
    w.form::<OfferRef>(names::OFFER_REF);
    w.form::<OfferAnswer>(names::OFFER_ANSWER);
    w.form::<InviteRef>(names::INVITE_REF);
    w.form::<InviteAnswer>(names::INVITE_ANSWER);
    w.form::<RedeemArgs>(names::REDEEM_ARGS);
    w.form::<AcceptArgs>(names::ACCEPT_ARGS);
    w.form::<EndArgs>(names::END_ARGS);
    w.form::<LinkArgs>(names::LINK_ARGS);
    w.form::<LinkAnswer>(names::LINK_ANSWER);
    w.form::<()>(names::NOTHING);
    w.form::<ReadAnswer>(names::READ_ANSWER);
}
