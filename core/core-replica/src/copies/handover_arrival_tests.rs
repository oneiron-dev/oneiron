//! Card T26: a record of a hand-over that arrives as a row is taken only as a later state of the
//! one this copy holds, by Replica's life table, each step proved by the signed word it carries.
//! Over every order of arrival, each record any number of times: no record that lacks a word is
//! ever taken, the record held never goes back, and never two machines that do home work.

use super::home::{PURPOSE_ADOPTED, PURPOSE_CANCEL_TAKEN, PURPOSE_HANDOVER, PURPOSE_HANDOVER_SEALED, PURPOSE_OFFER_LEFT};
use super::rows::{
    HandOverRecord, HandOverTermEvidence, TABLE_BROUGHT_BACK, handover_draft, handover_key, handovers,
};
use super::tests::{OpenHere, SealFor};
use super::{
    CompareRecord, HandOverOnCompare, HandedOver, HomeState, KeyCustody, RestoreFacts, adopt,
    cancel_handover, compare_with_home, countersign_compare, hand_over_on_compare, home_work_allowed,
    keep_compare, offer_leaves, pick_another, point_at_home,
};
use crate::MergeRule;
use crate::tests::{Copy, Vault, mid, row_by};
use crate::unit::{CarriedRow, Unit};
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence};
use core_rows::scope::Moment;
use core_rows::store::{KindDecl, Row, RowKey, View};
use core_secret::{FileKey, KeyHandle, Keystore};
use std::collections::{BTreeMap, BTreeSet};

/// One hand-over from a to b, as each machine signs it on its way: the vault knows both keys and
/// names a as the home.
pub(crate) struct Signed {
    pub(crate) v: Vault,
    pub(crate) sealed: HandOverRecord,
    pub(crate) left: HandOverRecord,
    pub(crate) adopted: HandOverRecord,
    pub(crate) cancel_taken: HandOverRecord,
    /// The old home's own cancel before the offer left: no word, it stays on the old home.
    pub(crate) cancelled_on_a: HandOverRecord,
}

pub(crate) fn signed() -> Signed {
    let mut v = Vault::of(&["a", "b"]);
    let mut ks = Keystore::in_memory();
    let (ka, kb) = (ks.generate(), ks.generate());
    let mut machines = MachinePart::default();
    for (m, k) in [("a", &ka), ("b", &kb)] {
        let key = ks.public(k).expect("held");
        machines.admit(MachineRecord { id: mid(m), key, class: MachineClass::Yours, residence: Residence(6), standing: MachineStanding::In });
    }
    machines.set_home(mid("a"));
    v.machines = machines;
    let (from, to, at) = (mid("a"), mid("b"), Moment(7));
    let id = Id::of(PURPOSE_HANDOVER, &[&from.0.to_stored(), &to.0.to_stored(), &at.0.to_le_bytes()]);
    let image = Id::of(Purpose::new("test.replica_handover_image"), &[b"image"]);
    let sign = |k: &KeyHandle, p: Purpose, statement: &[u8]| Some(ks.sign(k, p, statement).expect("held"));
    let sealed = HandOverRecord {
        id,
        from,
        to,
        state: HomeState::SealedNotYetAdopted,
        compare: id,
        image: Some(image),
        at,
        sealed_by_from: sign(&ka, PURPOSE_HANDOVER_SEALED, &super::home::sealed_statement(id, id, image)),
        adopted_by_to: None,
        left_by_from: None,
        cancel_taken_by_to: None,
        picked_by_to: None,
        term_evidence: None,
    };
    let left = HandOverRecord { left_by_from: sign(&ka, PURPOSE_OFFER_LEFT, &id.to_stored()), ..sealed.clone() };
    let adopted = HandOverRecord { state: HomeState::HomeIsB, adopted_by_to: sign(&kb, PURPOSE_ADOPTED, &id.to_stored()), ..left.clone() };
    let cancel_taken =
        HandOverRecord { state: HomeState::HomeIsA, cancel_taken_by_to: sign(&kb, PURPOSE_CANCEL_TAKEN, &id.to_stored()), ..left.clone() };
    let cancelled_on_a = HandOverRecord { state: HomeState::HomeIsA, ..sealed.clone() };
    Signed { v, sealed, left, adopted, cancel_taken, cancelled_on_a }
}

/// The record as a row that arrives, stamped by `machine` at `at`.
pub(crate) fn arrives(machine: &str, at: u64, record: &HandOverRecord) -> Unit {
    let d = handover_draft(record);
    Unit::Row(CarriedRow::new(d.key.clone(), Row { body: d.body, ..row_by(machine, at, d.kind, d.place, "") }, MergeRule::LaterStamp, Vec::new()))
}

fn held(c: &Copy) -> Option<HandOverRecord> {
    handovers(&c.view()).into_iter().next()
}

/// How far a held record has gone along the life table: none, sealed, left, decided.
fn reach(r: &Option<HandOverRecord>) -> u8 {
    match r {
        None => 0,
        Some(h) if h.state != HomeState::SealedNotYetAdopted => 3,
        Some(h) => 1 + u8::from(h.left_by_from.is_some()),
    }
}

/// Records that claim a step without the word that proves it, or a step the life table has not.
fn forged(s: &Signed) -> Vec<HandOverRecord> {
    let other_word = s.cancel_taken.cancel_taken_by_to.clone();
    vec![
        // Decided without the next home's word, or with the word of another step.
        HandOverRecord { adopted_by_to: None, ..s.adopted.clone() },
        HandOverRecord { adopted_by_to: other_word.clone(), ..s.adopted.clone() },
        HandOverRecord { cancel_taken_by_to: None, ..s.cancel_taken.clone() },
        // Adopted though the offer never left: a step skipped.
        HandOverRecord { left_by_from: None, ..s.adopted.clone() },
        // The old home's own cancel before the offer left: it never travels.
        s.cancelled_on_a.clone(),
        // A pick that Machine's part does not name, and an offer with no seal.
        HandOverRecord { state: HomeState::HomeIsBAndAByItsOwnCopy, image: None, sealed_by_from: None, left_by_from: None, ..s.sealed.clone() },
        HandOverRecord { sealed_by_from: None, ..s.left.clone() },
        // Another offer under the same key.
        HandOverRecord { compare: Id::of(Purpose::new("test.replica_other_compare"), &[b"x"]), ..s.left.clone() },
    ]
}

/// Every order of the three records, then each again: an arrival in any order, and twice.
fn orders() -> Vec<Vec<usize>> {
    let perms = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    perms.iter().map(|p| p.iter().chain(p.iter()).copied().collect()).collect()
}

/// The property of card T26 at the door of the receive. For each decision of the next home
/// (adopted, cancel taken), the old home's copy (which wrote "sealed" itself) and the next home's
/// copy (which starts with nothing) take the legal records of that decision in every order, each
/// twice, and each record held meets every forged one: a forged record is always
/// refused and changes nothing, the record held never goes back, and over every state both copies
/// reach, at most one machine ever does home work.
#[test]
fn in_every_order_of_arrival_a_hand_over_row_is_taken_only_as_its_next_proved_state() {
    let s = signed();
    let forged = forged(&s);
    for decided in [&s.adopted, &s.cancel_taken] {
        let legal = [&s.sealed, &s.left, decided];
        let mut serving: BTreeSet<MachineId> = BTreeSet::new();
        let mut tried: Vec<(&str, Option<HandOverRecord>)> = Vec::new();
        for path in orders() {
            for (me, starts_with) in [("a", Some(&s.sealed)), ("b", None)] {
                let mut c = Copy::new(me, true, false);
                if let Some(r) = starts_with {
                    c.take(&s.v, mid("a"), &arrives("a", 1, r)).expect("the old home's own freeze");
                }
                let mut before = reach(&held(&c));
                for (n, &i) in path.iter().enumerate() {
                    let stamp = 100 - n as u64;
                    c.take(&s.v, mid("a"), &arrives("a", stamp, legal[i])).expect("a proved record is taken or kept");
                    // Each held record meets every forged one once: the refusal depends on what is held.
                    let first_time = !tried.contains(&(me, held(&c)));
                    if first_time {
                        tried.push((me, held(&c)));
                    }
                    for f in forged.iter().filter(|_| first_time) {
                        let was = held(&c);
                        assert!(c.take(&s.v, mid("a"), &arrives("a", 1_000, f)).is_err(), "{me}: a forged record is refused: {:?}", f.state);
                        assert_eq!(held(&c), was, "a refused record changes nothing");
                    }
                    let now = reach(&held(&c));
                    assert!(now >= before, "{me} after {path:?}: the record held never goes back");
                    assert!(held(&c).is_none_or(|h| legal.contains(&&h)), "{me}: only a record of the legal chain is held");
                    before = now;
                    if home_work_allowed(&c.view(), &s.v.machines, mid(me)) {
                        serving.insert(mid(me));
                    }
                }
            }
        }
        assert!(serving.len() <= 1, "never two homes that serve: {serving:?} after {:?}", decided.state);
    }
}

struct Homes {
    vault: Vault,
    keys: BTreeMap<MachineId, KeyHandle>,
    ks: Keystore,
    kinds: Vec<KindDecl>,
}

impl Homes {
    fn new() -> (Self, [Copy; 4]) {
        let names = ["a", "b", "c", "late"];
        let mut vault = Vault::of(&names);
        let mut ks = Keystore::in_memory();
        let mut keys = BTreeMap::new();
        let id = core_vault::VaultId::of(&[b"home"]);
        let copies = names.map(|name| {
            let mut copy = Copy::new(name, true, false);
            let key = ks.generate();
            let mut machine = vault.machines.record(&copy.me).unwrap().clone();
            machine.key = ks.public(&key).unwrap();
            vault.machines.admit(machine);
            keys.insert(copy.me, key);
            copy.write(1, core_vault::log::pin(&copy.view(), id).unwrap());
            copy
        });
        vault.machines.set_home(copies[0].me);
        let kinds = copies[0].kinds.iter().map(|d| d.what.clone()).collect();
        (
            Self {
                vault,
                keys,
                ks,
                kinds,
            },
            copies,
        )
    }

    fn compare(&self, home: &Copy, copy: &mut Copy, at: u64) -> CompareRecord {
        // The previous adoption's restore receipt travels and is part of the next compare.
        for (key, row) in home.view().scan(&TABLE_BROUGHT_BACK, b"") {
            let key = RowKey::new(TABLE_BROUGHT_BACK, key);
            let unit = Unit::Row(CarriedRow::new(key, row, MergeRule::LaterStamp, Vec::new()));
            copy.take(&self.vault, home.me, &unit).unwrap();
        }
        let point = point_at_home(&home.view(), &self.kinds, home.me, Moment(at));
        let signed = compare_with_home(
            &copy.view(),
            &self.kinds,
            &point,
            copy.me,
            &self.ks,
            &self.keys[&copy.me],
        )
        .unwrap();
        countersign_compare(
            &point,
            &signed,
            &self.vault.machines,
            &self.ks,
            &self.keys[&home.me],
        )
        .unwrap()
    }

    fn seal(&self, from: &Copy, to: &mut Copy, at: u64) -> (HandedOver, FileKey) {
        let compare = self.compare(from, to, at);
        let facts = HandOverOnCompare {
            kinds: &self.kinds,
            local: &[],
            machines: &self.vault.machines,
            me: from.me,
            to: to.me,
            compare: &compare,
        };
        let key = FileKey::generate();
        let seal = SealFor(vec![(to.me, &key)]);
        let old = &self.keys[&from.me];
        let handed =
            hand_over_on_compare(&from.view(), &facts, &seal, &self.ks, old, Moment(at)).unwrap();
        (handed, key)
    }

    fn hand_over(&mut self, from: &mut Copy, to: &mut Copy, at: u64) -> HandOverRecord {
        let (handed, key) = self.seal(from, to, at);
        from.write(at, handed.batch);
        let old = &self.keys[&from.me];
        let (offer, left) = offer_leaves(&from.view(), &handed.record, &self.ks, old).unwrap();
        from.write(at + 1, left);
        let restore = RestoreFacts {
            kinds: &self.kinds,
            custody: &KeyCustody::default(),
            now: Moment(at + 2),
            by: crate::tests::id("owner"),
            zones: &core_schedule::NO_ZONE,
        };
        let (adopted, restored) = adopt(
            &to.view(),
            &offer,
            &handed.image,
            &OpenHere(&key),
            &restore,
            &self.vault.machines,
            to.me,
            &self.ks,
            &self.keys[&to.me],
        )
        .unwrap();
        to.handle
            .apply(restored.into_change(&to.stamp(at + 2)))
            .unwrap();
        self.vault.machines.set_home(to.me);
        adopted
    }

    fn pick(&self, home: &Copy, to: &mut Copy, at: u64) -> HandOverRecord {
        let compare = self.compare(home, to, at);
        to.write(at, keep_compare(&compare));
        let facts = HandOverOnCompare {
            kinds: &self.kinds,
            local: &[],
            machines: &self.vault.machines,
            me: to.me,
            to: to.me,
            compare: &compare,
        };
        let (picked, batch) = pick_another(
            &to.view(),
            &facts,
            home.me,
            Moment(at + 1),
            &self.ks,
            &self.keys[&to.me],
        )
        .unwrap();
        to.write(at + 1, batch);
        picked
    }

    fn deliver(&self, sender: &Copy, receiver: &mut Copy, record: &HandOverRecord) {
        let key = handover_key(record.id);
        let row = sender.view().get(&key).unwrap();
        let unit = Unit::Row(CarriedRow::new(key, row, MergeRule::LaterStamp, Vec::new()));
        receiver.take(&self.vault, sender.me, &unit).unwrap();
        assert!(handovers(&receiver.view()).contains(record));
    }
}

fn head(copy: &Copy) -> HandOverTermEvidence {
    HandOverTermEvidence::current(&copy.view())
        .unwrap()
        .unwrap()
}

#[test]
fn handover_a_to_b_then_back_to_a_and_to_c_via_production_arrival() {
    let (mut h, [mut a, mut b, mut c, mut late]) = Homes::new();
    let first = h.hand_over(&mut a, &mut b, 10);
    h.deliver(&b, &mut a, &first);
    h.deliver(&b, &mut c, &first);
    for copy in [&a, &b, &c] {
        assert_eq!((head(copy).term, head(copy).successor), (1, b.me));
    }
    let second = h.hand_over(&mut b, &mut a, 20);
    h.deliver(&a, &mut b, &second);
    h.deliver(&a, &mut c, &second);
    for copy in [&a, &b, &c] {
        assert_eq!((head(copy).term, head(copy).successor), (2, a.me));
    }
    let third = h.hand_over(&mut a, &mut c, 30);
    h.deliver(&c, &mut a, &third);
    h.deliver(&c, &mut b, &third);
    h.deliver(&c, &mut late, &third);
    h.deliver(&b, &mut late, &first);
    for copy in [&a, &b, &c, &late] {
        assert_eq!((head(copy).term, head(copy).successor), (3, c.me));
        assert_eq!(
            home_work_allowed(&copy.view(), &h.vault.machines, copy.me),
            copy.me == c.me
        );
    }
}

#[test]
fn pick_after_handover_advances_term_and_stops_returning_old_home_via_production_arrival() {
    let (mut h, [mut a, mut b, mut c, _]) = Homes::new();
    let first = h.hand_over(&mut a, &mut b, 10);
    h.deliver(&b, &mut a, &first);
    let picked = h.pick(&b, &mut a, 20);
    let proof = picked.term_evidence.as_ref().unwrap();
    assert_eq!((proof.previous_term, proof.term), (1, 2));

    // C knows B by Machine's fold, but missed B's decision before the partition.
    let rival = h.pick(&b, &mut c, 20);
    assert_eq!(head(&c).term, 1);
    h.vault.machines.set_home(c.me);
    assert!(home_work_allowed(&c.view(), &h.vault.machines, c.me));
    h.deliver(&b, &mut c, &first);
    assert_eq!(Some(head(&c)), rival.term_evidence);
    assert!(!home_work_allowed(&c.view(), &h.vault.machines, c.me));

    h.vault.machines.set_home(a.me);
    h.deliver(&a, &mut b, &picked);
    assert_eq!(head(&b), *proof);
    assert!(!home_work_allowed(&b.view(), &h.vault.machines, b.me));
    assert!(home_work_allowed(&a.view(), &h.vault.machines, a.me));
}

#[test]
fn p01_cancelled_same_term_sealed_offer_does_not_stop_adopted_home() {
    for to_b in [true, false] {
        let (mut h, [mut a, mut b, mut c, mut late]) = Homes::new();
        let (first, _) = h.seal(&a, &mut b, 10);
        a.write(10, first.batch);
        let next = if to_b { &mut b } else { &mut c };
        h.deliver(&a, next, &first.record);
        a.write(11, cancel_handover(&a.view(), &first.record).unwrap());

        let rival = h.pick(&a, &mut late, 15);
        h.hand_over(&mut a, next, 20);
        let adopted = head(next);
        assert_eq!(adopted.term, 1);
        assert_eq!(first.record.term_evidence.as_ref().unwrap().term, adopted.term);
        assert!(handovers(&next.view()).contains(&first.record));
        assert!(home_work_allowed(&next.view(), &h.vault.machines, next.me));

        // Run may_hand_over without committing a new freeze before the rival arrives.
        let (onward, _) = h.seal(next, &mut a, 30);
        assert_eq!(onward.record.term_evidence.unwrap().term, 2);

        h.vault.machines.set_home(late.me);
        h.deliver(&late, next, &rival);
        h.vault.machines.set_home(next.me);
        assert_eq!(rival.term_evidence.unwrap().term, adopted.term);
        assert_eq!(head(next), adopted);
        assert!(!home_work_allowed(&next.view(), &h.vault.machines, next.me));
    }
}

#[test]
fn p01_decision_arriving_before_valid_from_still_lands_and_stops_old_home() {
    let (mut h, [mut a, mut b, _, _]) = Homes::new();
    let first = h.hand_over(&mut a, &mut b, 10);
    h.deliver(&b, &mut a, &first);
    let before = head(&b);
    assert_eq!(before.term, 1);

    // Copy::take ticks B's clock once. A signs the pick one tick after the compare.
    let arrival = Moment(1_000_000 + b.clock + 1);
    let picked = h.pick(&b, &mut a, arrival.0);
    let proof = picked.term_evidence.as_ref().unwrap();
    assert_eq!(proof.term, 2);
    assert!(arrival < proof.valid_from);
    h.vault.machines.set_home(a.me);
    assert!(home_work_allowed(&b.view(), &h.vault.machines, b.me));

    h.deliver(&a, &mut b, &picked);
    assert_eq!(head(&b), before);
    assert!(!home_work_allowed(&b.view(), &h.vault.machines, b.me));
}

#[test]
fn a_copy_with_only_the_signed_history_uses_it_for_adoption_and_for_picking() {
    let (mut h, [mut a, mut b, mut c, _]) = Homes::new();
    // Model the on-disk state before arrival wrote a local term. Keep every signed row.
    let old = |copy: &mut Copy| {
        let drop_term = core_rows::store::Batch::new().delete(super::home::term_key());
        copy.write(15, drop_term);
    };
    let first = h.hand_over(&mut a, &mut b, 10);
    h.deliver(&b, &mut a, &first);
    h.deliver(&b, &mut c, &first);
    old(&mut a);
    let second = h.hand_over(&mut b, &mut a, 20);
    assert_eq!(head(&a).term, 2);
    h.deliver(&a, &mut c, &second);
    old(&mut c);
    let picked = h.pick(&a, &mut c, 30);
    assert_eq!(picked.term_evidence.unwrap().term, 3);
}

#[test]
fn relink_cannot_install_a_hand_over_without_its_arrival_proof() {
    let s = signed();
    let mut a = Copy::new("a", true, false);
    let Unit::Row(mut bad) = arrives("b", 10, &s.adopted) else {
        unreachable!()
    };
    bad.digest = s.adopted.id;
    a.take(&s.v, mid("b"), &Unit::Row(bad)).unwrap();
    let (key, _) = crate::tests::set_aside_rows(&a.view()).remove(0);
    assert_eq!(
        crate::relink(&a.view(), &key).unwrap_err().word,
        crate::words::LOCAL_AUTHORITY
    );
}
