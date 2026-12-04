//! The pack's forms (postcard, fields in the order written) and its stored rows. The terms of a pact, its id, its
//! state and how it ends are the CORE's own types (`core_pack_api::decls::grant`): the pack copies none of them.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{PactEndKind, PactId, PactTerms};
use core_pack_api::rows::scope::Moment;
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

/// What `fed.offer.make`, `fed.offer.withdraw` and `fed.invite.redeem` answer: ids, a number and a state.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfferAnswer {
    /// The offer's id: the fingerprint of its terms. The same terms are the same offer.
    pub offer: Id,
    /// The id the pact of these terms would have (`PactTerms::pact_id`): the same in both vaults.
    pub pact: PactId,
    pub epoch: u64,
    pub state: OfferState,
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
    /// An Owner of this vault redeemed another vault's invite, named by its link's hash (`fed.invite.redeem`).
    Invite(Id),
}

/// The stored row of `fed.offer`. Ids, key records, places, powers, a state and a moment: no word of content and
/// no person's id (who prepared it is in the Gate's receipt of the act), so no erase of a person leaves a mark here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    /// The offer's id: the fingerprint of the terms as they were prepared.
    pub offer: Id,
    /// The terms. A WITHDRAWN offer keeps the pact's opening, its epoch and the two vaults' ids and drops what each
    /// side shows and both key records: no id of a place and no bytes a caller chose stay in a withdrawn offer's row.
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
/// and the terms that Owner prepares in answer. It opens an offer whose origin names the invite.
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

/// What the three link verbs answer: a state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkAnswer {
    pub state: LinkStateSeen,
}

/// A link's state. `Proposed`: put, not yet confirmed by the Owner. `Confirmed`: by the Owner; nothing else
/// confirms a link. A link is shared with no vault in this build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LinkStateSeen {
    Proposed,
    Confirmed,
    Removed,
}

/// The stored row of `fed.person_link`, and a link as `fed.read` shows it: ids, a state and a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub persons: LinkArgs,
    pub state: LinkStateSeen,
    pub changed_at: Moment,
}

/// `fed.read` (input `fed.form.nothing`, the unit `()`): the offers, invites and links at the call's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadAnswer {
    pub offers: Vec<Offer>,
    pub invites: Vec<Invite>,
    pub links: Vec<Link>,
}
