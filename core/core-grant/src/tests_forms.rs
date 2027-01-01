use super::*;
use crate::pass::{Pass, PassId};
use crate::replay::{KIND_NONCE, SpentNonce, TABLE_NONCE, nonce_key};
use crate::rows::{GrantRow, KIND_GRANT, KIND_GUEST, KIND_PASS, TABLE_GRANT, TABLE_GUEST, TABLE_PASS, read_body};
use core_rows::store::{Draft, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(crate) fn reads_back<T>(key: RowKey, kind: Name, value: &T)
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let named = Draft::in_form(key.clone(), kind, vault_place(), value).unwrap();
    let (source, mut writer) = Store::open_in_memory();
    apply(&mut writer, Batch::new().put(named));
    let view = source.snapshot();
    let row = view.get(&key).expect("named row");
    assert_eq!(read_body::<T>(&row).as_ref(), Some(value));

    let (target, mut writer) = Store::open_in_memory();
    let batch = if key.table == TABLE_NONCE {
        let spent = read_body::<SpentNonce>(&row).unwrap();
        crate::replay::spend_nonce(&target.snapshot(), &spent, vault_place()).unwrap()
    } else {
        let (part, bad) = rows::part_from_rows(&view);
        assert!(bad.is_empty(), "{bad:?}");
        rows::rewrite_rows(&target.snapshot(), &part, &vault_place())
    };
    apply(&mut writer, batch);
    let emitted = target.snapshot().get(&key).expect("projected row");
    assert_eq!(read_body::<T>(&emitted).as_ref(), Some(value));
    if key.table != TABLE_GUEST {
        assert_eq!(emitted.body, postcard::to_allocvec(value).unwrap());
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
