//! Replica invariants across live peers, images and archives.

use crate::behind::{eviction, units_for_peer};
use crate::copies::{
    ImageForm, KIND_ACT_NO_OTHER_MACHINE_LEFT, KeyCustody, NoOtherMachineLeft, RestoreFacts,
    copy_state, join_on_owners_word, land_into_empty, seal_image,
};
use crate::holding::{carry_erase, confirm_here, confirmations, who_else_holds};
use crate::tests::*;
use crate::unit::Unit;
use core_memory::index;
use core_memory::shapes::{KIND_RECORD, TABLE_MARK};
use core_rows::memory::{NewRecord, Source, record_key};
use core_memory::{Mark, erase_begin, lineage_of, mark_of, purge, put_record};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::{FileKey, Keystore};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, View};
use core_vault::{ActBody, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

fn record_kind() -> KindDecl {
    core_memory::kinds().into_iter().find(|k| k.name == KIND_RECORD).expect("Memory declares its record")
}

fn derived(c: &Copy, at: u64, origin: &str, text: &str, from: &RowKey, kind: &KindDecl) -> (RowKey, Batch) {
    let new = NewRecord {
        place: world("w1"),
        text: text.into(),
        fields: BTreeMap::new(),
        source: Source::Inferred,
        level: 0,
        written_from: vec![from.clone()],
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let (rid, batch) = put_record(&c.view(), kind, &c.cx(at), new).expect("the derived record is put");
    (record_key(rid), batch)
}

fn erase_on(a: &mut Copy, v: &Vault, key: &RowKey, at: u64) -> Vec<Unit> {
    let (_, first) = erase_begin(&a.view(), &a.cx(at), key).expect("the erase begins");
    a.write(at, first);
    let second = purge(&a.view(), &a.cx(at + 1), key).expect("the purge");
    a.write(at + 1, second);
    let carry = a.store.markers(&core_memory::words::WORK_ERASE_CARRY);
    let marker = carry.iter().find(|m| m.key == postcard::to_allocvec(key).expect("a key encodes")).expect("the carry is owed");
    let who = who_else_holds(&a.view(), a.me, &v.machines, &world("w1"), &BTreeSet::new(), 0);
    let (units, batch) = carry_erase(&a.view(), &marker.key, &who, a.me, Moment(at + 2)).expect("carried on");
    a.write(at + 2, batch);
    units
}

fn marked_keys(units: &[Unit]) -> BTreeSet<RowKey> {
    units
        .iter()
        .filter_map(|u| match u {
            Unit::EraseMark(m) | Unit::DeleteMark(m) => m.marked(),
            _ => None,
        })
        .collect()
}

fn index_rows(c: &Copy, table: &Name) -> usize {
    c.view().scan(table, b"").len()
}

fn has_entries(c: &Copy, key: &RowKey) -> bool {
    c.view().get(&RowKey::new(index::TABLE_ROW, index::encode_row_key(key))).is_some()
}

fn landed_from(of: &Copy) -> Copy {
    let key = FileKey::generate();
    let kinds = of.declared_kinds();
    let image = seal_image(&of.view(), ImageForm::Backup, &kinds, &key, None, Moment(500)).expect("an image");
    let mut x = Copy::new("x", true, true);
    let custody = KeyCustody::default();
    let here = x.declared_kinds();
    let facts = RestoreFacts { kinds: &here, custody: &custody, now: Moment(600), by: id("owner"), zones: &core_schedule::NO_ZONE };
    let restored = land_into_empty(&x.view(), &image, &key, &facts).expect("the image lands");
    let stamp = x.stamp(600);
    x.handle.apply(restored.into_change(&stamp)).expect("the restore applies");
    x
}

fn join_on_word(x: &mut Copy, at: u64) {
    let mut ks = Keystore::in_memory();
    let owner = ks.generate();
    let storage = copy_state(&x.view()).storage;
    let vault = VaultId(id("vault"));
    let payload = postcard::to_allocvec(&NoOtherMachineLeft { storage, vault }).expect("encodes");
    let signer = ks.public(&owner).expect("held");
    let body = ActBody { vault: Some(vault), kind: KIND_ACT_NO_OTHER_MACHINE_LEFT, payload, signer, seq: 1, parents: vec![], at: Moment(at), actor: None };
    let act = SignedAct::sign(body, &ks, &owner).expect("signed");
    let joined = join_on_owners_word(&x.view(), &act, &BTreeSet::from([signer])).expect("joins on the owner's word");
    x.write(at, joined);
}

#[test]
fn an_eviction_takes_the_shared_counts_back_once_for_all_its_rows() {
    let v = Vault::of(&["a", "b"]);
    let mut a = Copy::new("a", true, true);
    let mut keys = Vec::new();
    for (origin, text) in [("m1", "first words"), ("m2", "second words")] {
        let (k, batch) = memo(&a, 10, origin, text);
        a.write(10, batch);
        keys.push(k);
    }
    let mut before = Copy::new("b", true, true);
    let mut after = Copy::new("b", true, true);
    exchange(&v, &a, &mut before);
    exchange(&v, &a, &mut after);
    assert_eq!(index_rows(&before, &index::TABLE_COUNT), 0, "no shared count row is written");
    assert_eq!(index_rows(&before, &index::TABLE_DOCUMENT), 2, "both records are counted, each by its own document");

    let view = before.view();
    let mut joined = Batch::new();
    for k in &keys {
        let row = view.get(k).expect("held");
        joined = joined.expect(k.clone(), core_rows::store::Expected::Version(row.version())).delete(k.clone());
        joined = joined.and(index::remove_entries(&view, k));
    }
    before.write(20, joined);
    assert_eq!(index_rows(&before, &index::TABLE_DOCUMENT), 0, "no count is left behind, whichever way the entries are taken out");

    let evicted = eviction(&after.view(), &keys);
    after.write(20, evicted);
    assert_eq!(index_rows(&after, &index::TABLE_COUNT), 0, "no count is left");
    assert_eq!(index_rows(&after, &index::TABLE_ROW), 0);
    assert!(after.view().scan(&TABLE_MARK, b"").is_empty(), "and no mark is written (RP-7)");
}

fn erase_on_receiving_peer(b_knows_pack: bool) {
    let v = Vault::of(&["a", "b", "c"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "the words to be erased");
    a.write(10, batch);
    let mut b = Copy::new("b", b_knows_pack, true);
    let mut c = Copy::new("c", true, true);
    exchange(&v, &a, &mut b);
    exchange(&v, &a, &mut c);
    assert_eq!(has_entries(&b, &r), b_knows_pack, "B indexes A's row only when it knows its kind");

    let (d, batch) = derived(&b, 20, "d1", "what B derived", &r, &record_kind());
    b.write(20, batch);
    assert!(has_entries(&b, &d), "B indexes its own derived row");
    exchange(&v, &b, &mut c);
    let (d2, batch) = derived(&c, 21, "d2", "what C derived", &r, &memo_kind());
    c.write(21, batch);
    exchange(&v, &c, &mut b);
    assert!(b.view().get(&d2).is_some() && lineage_of(&b.view(), &d2).is_some());

    // A erases its row. A has never seen D or D2: its units do not name them.
    let units = erase_on(&mut a, &v, &r, 30);
    let named = marked_keys(&units);
    assert!(named.contains(&r) && !named.contains(&d) && !named.contains(&d2), "the sender's reach is the sender's");

    let (_, then) = b.take(&v, a.me, &units[0]).expect("the erase lands on B");
    let view = b.view();
    for k in [&r, &d, &d2] {
        assert!(view.get(k).is_none(), "{k:?} is gone on B");
        assert!(lineage_of(&view, k).is_none(), "and its lineage");
        assert!(!has_entries(&b, k), "and its index entries");
        assert!(matches!(mark_of(&view, k), Some(Mark::Erased { .. })), "and an erase mark keeps it out");
    }
    assert_eq!(index_rows(&b, &index::TABLE_ROW), 0);
    assert_eq!(index_rows(&b, &index::TABLE_COUNT), 0, "no count is left behind");
    assert!(index_rows(&b, &index::TABLE_POSTING) == 0 && index_rows(&b, &index::TABLE_TEXT) == 0);
    assert!(!confirmations(&view, &r).contains(&b.me), "no confirmation in the arriving commit");
    assert_eq!(b.store.markers(&core_memory::words::WORK_ERASE_SWEEP_ARRIVED).len(), 1, "B owes the sweep of its carriers");
    assert!(then.contains(&crate::Then::RetireKeys(d.clone())) && then.contains(&crate::Then::RetireKeys(d2.clone())));
    b.take_all(&v, a.me, &units[1..]);
    assert_eq!(b.sweep_arrived(36), 1);
    assert!(confirmations(&b.view(), &r).contains(&b.me), "B's confirmation, once it swept, covers R, D and D2");

    let late = units_for_peer(&c.view(), &v.machines, &v.full(mid("b")), None);
    let replay = |peer: &mut Copy| {
        for key in [&r, &d, &d2] {
            let refusal = peer.take(&v, c.me, unit_of(&late, key)).unwrap_err();
            assert_eq!(refusal.word, core_memory::words::ROW_ERASED, "{key:?}");
        }
    };
    replay(&mut b);
    exchange(&v, &b, &mut a);
    replay(&mut a);
    c.take_all(&v, a.me, &units);
    assert!(c.view().get(&d).is_none() && c.view().get(&d2).is_none());
}

#[test]
fn the_first_proof_rows_derived_on_the_receiving_machine_go_also_when_it_does_not_know_the_kind() {
    for known in [false, true] {
        erase_on_receiving_peer(known);
    }
}

#[test]
fn a_restored_copy_that_has_not_joined_sends_nothing_and_confirms_no_erase() {
    let v = Vault::of(&["a", "x"]);
    let mut a = Copy::new("a", true, true);
    let (r, batch) = memo(&a, 10, "r1", "words");
    a.write(10, batch);
    a.write(11, Batch::new().put(Draft::of(note_key("n1"), NOTE, world("w1"), &"a note".to_string())));
    let mut x = landed_from(&a);
    assert!(!copy_state(&x.view()).joined, "restored, not joined");
    assert!(x.view().get(&r).is_some(), "the image row is here as a bound");
    assert!(units_for_peer(&x.view(), &v.machines, &v.full(a.me), None).is_empty(), "an unjoined copy sends nothing to a peer");
    assert!(confirm_here(&x.view(), &r, x.me, Moment(701)).is_empty(), "an unjoined copy confirms no erase");
    join_on_word(&mut x, 800);
    assert!(copy_state(&x.view()).joined, "joined on the owner's word");
    assert!(!units_for_peer(&x.view(), &v.machines, &v.full(a.me), None).is_empty(), "once joined, it sends");
    assert!(!confirm_here(&x.view(), &r, x.me, Moment(801)).is_empty(), "once joined, it confirms");
}
