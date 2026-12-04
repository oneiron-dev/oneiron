//! GR29 and GR30: every body of Grant's rows, written by Grant's own writer (`rows::draft`) or in the
//! stored form, reads back by the one reader (`rows::read_body`) as the value written.

use super::*;
use crate::pass::{Pass, PassId};
use crate::replay::{KIND_NONCE, SpentNonce, TABLE_NONCE, nonce_key};
use crate::rows::{GrantRow, KIND_GRANT, KIND_GUEST, KIND_PASS, TABLE_GRANT, TABLE_GUEST, TABLE_PASS, read_body};
use core_rows::store::{Draft, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// Writes `value` under `key` by both writers in turn and reads it back by the one reader.
fn reads_back<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(key: RowKey, kind: Name, value: &T) {
    let drafts = [crate::rows::draft(key.clone(), kind.clone(), vault_place(), value), Draft::in_form(key.clone(), kind.clone(), vault_place(), value).expect("a stored form")];
    for (n, draft) in drafts.into_iter().enumerate() {
        let (store, mut write) = Store::open_in_memory();
        apply(&mut write, Batch::new().put(draft));
        let row = store.snapshot().get(&key).expect("the row landed");
        assert_eq!(read_body::<T>(&row).as_ref(), Some(value), "{kind}, writer {n}: read back as written");
    }
}

#[test]
fn gr29_every_body_of_grants_rows_reads_back_from_either_writer_by_the_one_reader() {
    let alice = PersonId::of(&[b"alice"]);
    let bob = Holder::person(PersonId::of(&[b"bob"]));
    let grant = Grant::new(GrantId::of(&[b"g"]), bob, None, set(&[crate::role_table::powers::READ]), Reach::Vault, Giver::Person(alice), None, GrantKind::Ordinary);
    reads_back(RowKey::by_id(TABLE_GRANT, grant.id.0), KIND_GRANT, &GrantRow::vault(grant.clone(), GrantState::Standing));
    let own = OwnDataGrant { id: GrantId::of(&[b"o"]), about: alice, holder: bob, powers: grant.powers.clone(), reach: Reach::Vault };
    reads_back(RowKey::by_id(TABLE_GRANT, own.id.0), KIND_GRANT, &GrantRow::OwnData { grant: own, state: GrantState::Ended });
    let pass = Pass::make(PassId::of(&[b"p"]), bob, crate::role_table::powers::READ, Reach::Vault, id("effect"), id("machine"), None, None).expect("a pass");
    reads_back(RowKey::by_id(TABLE_PASS, pass.id.0), KIND_PASS, &pass);
    let pact = Pact { id: PactId::of(&[b"pact"]), peer_vault: id("another vault"), made_by: alice, standing: true, guests: BTreeMap::new(), moves: Default::default() };
    reads_back(RowKey::by_id(TABLE_GUEST, pact.id.0), KIND_GUEST, &pact);
    let nonce = SpentNonce { proof: id("proof"), nonce: id("nonce"), request: id("request"), machine: id("machine") };
    let key = nonce_key(nonce.proof, nonce.nonce);
    assert_eq!(key.table, TABLE_NONCE);
    reads_back(key, KIND_NONCE, &nonce);
}

/// A pact's row as the base wrote it: positionally, before the field `moves`.
#[derive(Serialize)]
struct BasePact {
    id: PactId,
    peer_vault: Id,
    made_by: PersonId,
    standing: bool,
    guests: BTreeMap<GrantId, GuestGrant>,
}

/// Door (the second MED of the third reading; the lead's rule 2): a pact row written by the base, positionally
/// and without `moves`, still reads on one machine as the pact it was, with no two-Owner moves; it is not dropped
/// as unreadable with its guests.
#[test]
fn a_pact_row_written_by_the_base_still_reads() {
    let guest = GuestGrant { id: GrantId::of(&[b"g"]), guest: id("guest"), powers: [GuestPower::Read].into(), place: vault_place(), state: GrantState::Standing };
    let base = BasePact { id: PactId::of(&[b"pact"]), peer_vault: id("another vault"), made_by: PersonId::of(&[b"alice"]), standing: true, guests: [(guest.id, guest)].into() };
    let key = RowKey::by_id(TABLE_GUEST, base.id.0);
    let (store, mut write) = Store::open_in_memory();
    apply(&mut write, Batch::new().put(Draft::of(key, KIND_GUEST, vault_place(), &base)));
    let (part, unreadable) = crate::rows::part_from_rows(&store.snapshot());
    assert!(unreadable.is_empty(), "the base's pact row reads: {unreadable:?}");
    let pact = Pact { id: base.id, peer_vault: base.peer_vault, made_by: base.made_by, standing: true, guests: base.guests, moves: Default::default() };
    assert_eq!(part.pact(&base.id), Some(&pact));
}
