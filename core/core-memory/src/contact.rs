//! The contact: a party outside the vault, kept by Memory as an entity of its own kind with
//! claims about it (step 2, seam 4, mend 2: "Memory keeps the contact, as claims about a party
//! outside the vault"; ARCH-0057 retires the stored contact kind as "a second authority"). A
//! contact is not a person: People keeps the people of the vault. The scope the owner gave a
//! contact is Scope's, keyed by the contact's id.

use crate::index::Upkeep;
use crate::life::{ApprovalState, BeliefState, PresenceState};
use crate::marks::presence;
use crate::moves::put_entity_in;
use crate::moves::{NewClaim, claim_row};
use crate::shapes::{
    ClaimBody, Source, Stake, TABLE_CLAIM, WriteContext, claim_id, claim_key, entity_id, entity_key,
};
use crate::stored::Body;
use crate::{EntityBody, EntityId, read_entity};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Place, Window};
use core_rows::store::{Batch, KindDecl, RowKey, View};

// CHOICE[C9]: a reader outside the vault is a contact; Memory keeps it, Scope keeps the scope the owner gave it.

/// The kind of a contact entity.
pub const KIND_CONTACT: Name = Name::new("memory.contact");
/// The predicate of the claim that an address reaches a contact.
pub const PREDICATE_ADDRESS: Name = Name::new("memory.contact.address");

/// The id of a contact from its origin: what makes it one of its own (the vault person whose
/// counterparty it is and the counterparty's first address, as ARCH-0002 type 82 keys it). It is
/// `crate::shapes::entity_id` for the contact's kind.
pub fn contact_id(origin: &[u8]) -> EntityId {
    entity_id(&KIND_CONTACT, origin)
}

/// The origin of a contact's first address claim: the contact's own id. Not the contact's origin,
/// which holds the address, the claim's own value (the rule of ids in `crate::shapes`).
// TRIAL[memory-16]: ARCH-0002 keys a contact by its first address; the address claim's id is made from the contact's id so that no id holds its own value.
fn first_address_origin(contact: EntityId) -> Vec<u8> {
    contact.0.to_stored().to_vec()
}

/// A contact to add.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewContact {
    pub place: Place,
    pub label: String,
    pub address: String,
    pub source: Source,
    pub level: u8,
    pub origin: Vec<u8>,
}

/// Adds a contact: the entity and the claim of its first address, in one batch. `contact_kind` is
/// this crate's [`KIND_CONTACT`] declaration; `claim_kind` the claim kind the address is stated in.
pub fn add_contact(
    view: &dyn View,
    contact_kind: &KindDecl,
    claim_kind: &KindDecl,
    cx: &WriteContext,
    new: NewContact,
) -> Result<(EntityId, Batch), Refusal> {
    let id = contact_id(&new.origin);
    let mut body = EntityBody::new(KIND_CONTACT, new.label);
    body.level = new.level;
    let mut ix = Upkeep::new(view);
    let entity = put_entity_in(
        view,
        &mut ix,
        contact_kind,
        cx,
        id,
        new.place,
        &body,
        &[],
        None,
    )?;
    let claim = NewClaim {
        subject: id,
        predicate: PREDICATE_ADDRESS,
        value: new.address,
        holds: Window::ALWAYS,
        place: new.place,
        source: new.source,
        stake: Stake::Ordinary,
        level: new.level,
        written_from: Vec::new(),
        origin: first_address_origin(id),
    };
    // The entity is in the same batch, so the claim does not ask the view for its subject. One
    // upkeep indexes both.
    let (_, _, claim_batch) = crate::moves::claim_batch_for_new_subject(
        view,
        &mut ix,
        claim_kind,
        cx,
        claim,
        &crate::moves::admits_none,
        false,
        &std::collections::BTreeSet::new(),
    )?;
    Ok((id, entity.and(claim_batch).and(ix.finish())))
}

/// The contacts an address reaches: the subjects of believed, approved claims of
/// [`PREDICATE_ADDRESS`] with exactly this value, whose entity is a shown contact. The core does
/// this lookup when it binds an act's audience; a pack cannot hand in the answer. It is not
/// narrowed by a reader's scope: it runs for the Gate, on the Gate's view. Several answers are
/// all given; an empty answer is an unknown contact, which sees what is public.
pub fn contacts_for_address(view: &dyn View, address: &str) -> Vec<EntityId> {
    let mut out: Vec<EntityId> = view
        .scan(&TABLE_CLAIM, b"")
        .into_iter()
        .filter_map(|(k, row)| {
            let c = row.body::<ClaimBody>()?;
            let key = RowKey::new(TABLE_CLAIM, k);
            let stands = c.predicate == PREDICATE_ADDRESS
                && c.value == address
                && c.belief == BeliefState::Believed
                && c.approval == ApprovalState::Approved
                && presence(view, &key) == Some(PresenceState::Shown);
            if !stands {
                return None;
            }
            let (_, entity) = read_entity(view, &c.subject)?;
            let shown = presence(view, &entity_key(c.subject)) == Some(PresenceState::Shown);
            (entity.kind == KIND_CONTACT && shown).then_some(c.subject)
        })
        .collect();
    out.dedup();
    out
}

/// The first address claim of a contact, by the contact's origin as handed to [`add_contact`]
/// (for a test or a host that keeps the origin). `None` when the origin is not this contact's.
pub fn address_claim(view: &dyn View, contact: EntityId, origin: &[u8]) -> Option<ClaimBody> {
    if contact_id(origin) != contact {
        return None;
    }
    claim_row(
        view,
        &claim_key(
            contact,
            claim_id(contact, &PREDICATE_ADDRESS, &first_address_origin(contact)),
        ),
    )
    .map(|(_, b)| b)
}
