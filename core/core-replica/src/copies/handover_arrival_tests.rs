//! Card T26: a record of a hand-over that arrives as a row is taken only as a later state of the
//! one this copy holds, by Replica's life table, each step proved by the signed word it carries.
//! Over every order of arrival, each record any number of times: no record that lacks a word is
//! ever taken, the record held never goes back, and never two machines that do home work.

use super::home::{PURPOSE_ADOPTED, PURPOSE_CANCEL_TAKEN, PURPOSE_HANDOVER, PURPOSE_HANDOVER_SEALED, PURPOSE_OFFER_LEFT};
use super::rows::{HandOverRecord, handover_draft, handovers};
use super::{HomeState, home_work_allowed};
use crate::MergeRule;
use crate::tests::{Copy, Vault, mid, row_by};
use crate::unit::{CarriedRow, Unit};
use core_base::fingerprint::{Id, Purpose};
use core_machine::{MachineClass, MachineId, MachinePart, MachineRecord, MachineStanding, Residence};
use core_rows::scope::Moment;
use core_rows::store::Row;
use core_secret::{KeyHandle, Keystore};
use std::collections::BTreeSet;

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
