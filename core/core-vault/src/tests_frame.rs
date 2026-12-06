//! Tests of the frame, the order, Vault's kinds, the starts, the checkpoint and the end, each
//! named after the invariant it shows where there is one.

use crate::checkpoint::{self, PairingPin, QuorumPolicy};
use crate::end::{self, EndAct};
use crate::life::*;
use crate::log::{self, Arrival, Verdict, WORK_RETRY_HELD};
use crate::part::{self, BranchesJoined, RootAppointed, RootHandedOn, RootedBy, VaultPart};
use crate::start::{self, Chain};
use crate::*;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::Moment;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_rows::store::{Batch, Change, Stamp};
use core_store::{Store, WriteHandle};
use std::collections::BTreeSet;

mod pins_among_ancestors;
mod pins_in_log;
mod proof;
mod refusal_words;
mod root_hand_over;
mod root_pins;

const P: Purpose = Purpose::new("test.vault");
const OTHER_KIND: Name = Name::new("people.key_bound");

struct Machine {
    store: Store,
    write: WriteHandle,
}

impl Machine {
    fn new() -> Machine {
        let (store, write) = Store::open_in_memory();
        Machine { store, write }
    }
    fn view(&self) -> core_store::Snapshot {
        self.store.snapshot()
    }
    fn apply(&mut self, batch: Batch) {
        let x = Id::of(P, &[b"gate"]);
        let stamp = Stamp { who: x, when: Moment(1), basis: x, machine: x };
        self.write.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
    }
    /// The Gate's part, cut short: append, apply, and retry every held act a marker names.
    fn receive(&mut self, act: &SignedAct) -> Result<Arrival, core_base::register::Refusal> {
        let a = log::append(&self.view(), act)?;
        self.apply(a.batch);
        loop {
            let markers = self.store.markers(&WORK_RETRY_HELD);
            let Some(m) = markers.first() else { break };
            let id = ActId(Id::from_stored(&m.key).unwrap());
            let r = log::retry(&self.view(), &id).unwrap();
            let clear = core_rows::store::Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token };
            let mut change = Change::from_batch(r.batch, &Stamp { who: id.0, when: Moment(2), basis: id.0, machine: id.0 });
            change.ops.push(clear);
            self.write.apply(change).unwrap();
        }
        Ok(a.arrival)
    }
}

fn key(ks: &mut Keystore) -> (KeyHandle, PublicKey) {
    let h = ks.generate();
    let p = ks.public(&h).unwrap();
    (h, p)
}

fn signed(ks: &Keystore, h: &KeyHandle, vault: VaultId, kind: Name, payload: &impl serde::Serialize, seq: u64, mut parents: Vec<ActId>) -> SignedAct {
    parents.sort();
    let body = ActBody {
        vault: Some(vault),
        kind,
        payload: postcard::to_allocvec(payload).unwrap(),
        signer: ks.public(h).unwrap(),
        seq,
        parents,
        at: Moment(seq),
        actor: None,
    };
    SignedAct::sign(body, ks, h).unwrap()
}

/// A hand-over of the root by `h` to `to` as a root whose keys are pinned signs one (the switch's piece 11): in
/// format 2 under the root's rule, naming the incoming root's pins with that root's proof (`to` is a key of `ks`).
fn handed_on(ks: &Keystore, h: &KeyHandle, vault: VaultId, to: PublicKey, seq: u64, mut parents: Vec<ActId>) -> SignedAct {
    parents.sort();
    let pinned = part::PinnedRootHandedOn { handed: RootHandedOn { to }, pinned: signer_pinned(ks, &KeyHandle(to.id()), vault).unwrap() };
    let body = ActBody { vault: Some(vault), kind: part::KIND_ROOT_HANDED_ON, payload: postcard::to_allocvec(&pinned).unwrap(), signer: ks.public(h).unwrap(), seq, parents, at: Moment(seq), actor: None };
    SignedAct::sign_for_use(body, ks, h, core_secret::SignatureUse::Root).unwrap()
}

/// A rooted vault on one machine: the owner's key `k` signed the first act.
fn rooted() -> (Keystore, KeyHandle, Chain, Machine) {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [1; 32], Moment(1)).unwrap();
    let mut m = Machine::new();
    m.apply(chain.rooting_batch(&m.view()).unwrap());
    (ks, k, chain, m)
}

/// Folds acts the way the Gate does, in the frame's order: frame, then Vault's rule for its kinds.
fn fold(acts: &[SignedAct], kit_anchor: Option<PublicKey>) -> (VaultPart, Vec<(ActId, Result<(), core_base::register::Refusal>)>) {
    let ancestry = Ancestry::of(acts);
    let order = ancestry.order(&BTreeSet::new());
    let by_id: std::collections::BTreeMap<ActId, &SignedAct> = acts.iter().map(|a| (a.id(), a)).collect();
    let mut part = VaultPart::made();
    let mut verdicts = Vec::new();
    let handed = Handed { ancestry: &ancestry, kit_anchor };
    for id in order.acts {
        let a = by_id[&id];
        let r = fold_frame(&mut part, a).and_then(|_| {
            if ACT_KINDS.contains(&a.body.kind) { fold_act(&mut part, a, &handed) } else { Ok(()) }
        });
        verdicts.push((id, r));
    }
    (part, verdicts)
}

// ---------------------------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------------------------

#[test]
fn the_tables_have_no_faults_and_the_names_are_declared_once() {
    assert!(ROOT_LIFE.faults(INVARIANTS).is_empty());
    assert!(ACT_LIFE.faults(INVARIANTS).is_empty());
    assert!(WAY_BACK_LIFE.faults(INVARIANTS).is_empty());
    assert!(END_LIFE.faults(INVARIANTS).is_empty());
    let ids: BTreeSet<_> = INVARIANTS.iter().map(|i| i.id).collect();
    assert_eq!(ids.len(), 13);
    let w = words();
    assert_eq!(w.iter().collect::<BTreeSet<_>>().len(), w.len());
    assert!(w.iter().all(|n| n.first_segment() == "vault"));
    let owned: Vec<(&str, Purpose)> = purposes().into_iter().map(|p| ("vault", p)).collect();
    assert!(core_base::fingerprint::check_purposes_distinct(&owned).is_ok());
    let ks = kinds();
    assert_eq!(ks.iter().map(|k| &k.name).collect::<BTreeSet<_>>().len(), ks.len());
    assert!(ks.iter().all(|k| k.name.first_segment() == "vault" && k.table.first_segment() == "vault"));
    assert!(ACT_KINDS.iter().all(|k| k.first_segment() == "vault"));
}

#[test]
fn va_4_once_an_owner_key_is_enrolled_the_vault_never_falls_back_to_the_account_alone() {
    for row in ROOT_LIFE.rows {
        if row.to == RootState::RootedNoOwnerKey {
            assert_eq!(row.from, RootState::MadeNotRooted, "only the rooting on our host leads to 'no owner key yet'");
        }
    }
    assert!(!WAY_BACK_LIFE.allows(WayBackState::Landed, WayBackMove::Start));
}

#[test]
fn va_5_a_cancel_of_the_way_back_in_is_final() {
    assert!(WAY_BACK_LIFE.is_end(WayBackState::Cancelled));
    assert_eq!(WAY_BACK_LIFE.only(WayBackState::Waiting, WayBackMove::Cancel).unwrap(), WayBackState::Cancelled);
}

// ---------------------------------------------------------------------------------------------
// The frame
// ---------------------------------------------------------------------------------------------

#[test]
fn va_1_a_vaults_id_is_fixed_by_its_first_act_and_one_key_makes_two_vaults() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let a = start::start_a(&ks, &k, [1; 32], Moment(1)).unwrap();
    let b = start::start_a(&ks, &k, [2; 32], Moment(1)).unwrap();
    assert_ne!(a.vault(), b.vault(), "the nonce keeps two first acts of one key apart");
    // Apart by what they sign, not by the signature's hedge alone: the signed bodies bind the two nonces.
    let nonce = |chain: &Chain| chain.first().read::<part::FirstAct>().map(|first| first.nonce);
    assert_eq!((nonce(&a), nonce(&b)), (Some([1; 32]), Some([2; 32])));
    assert_ne!(a.first().body.canonical(), b.first().body.canonical());
    assert_eq!(a.vault(), vault_id_of(a.first()));
    let mut m = Machine::new();
    m.apply(a.rooting_batch(&m.view()).unwrap());
    assert_eq!(log::identity(&m.view()).unwrap().vault, a.vault());
    // A second first act never lands, even one the root key signs with a new nonce.
    let err = log::append(&m.view(), b.first()).unwrap_err();
    assert_eq!(err.word, words::SECOND_FIRST_ACT);
}

/// Old fix VA3, Vault's share: a replay of an act already in the log writes nothing, so the row's first-seen stamp
/// stays (a refold writes verdict rows only, never the act's row).
#[test]
fn a_replay_of_an_act_in_the_log_changes_nothing() {
    let (_, _, chain, m) = rooted();
    let again = log::append(&m.view(), chain.first()).unwrap();
    assert_eq!(again.arrival, Arrival::AlreadyInLog);
    assert!(again.batch.is_empty() && again.batch.expects.is_empty());
}

#[test]
fn the_frame_refuses_what_is_not_a_well_formed_act_of_this_vault() {
    let (mut ks, k, chain, mut m) = rooted();
    let v = chain.vault();
    let f = chain.first().id();
    let view = m.view();
    // A changed act no longer verifies.
    let mut forged = signed(&ks, &k, v, OTHER_KIND, &1u8, 2, vec![f]);
    forged.body.payload = vec![9];
    assert_eq!(log::append(&view, &forged).unwrap_err().word, words::BAD_SIGNATURE);
    // Another vault.
    let other = VaultId::of(&[b"another"]);
    assert_eq!(log::append(&view, &signed(&ks, &k, other, OTHER_KIND, &1u8, 2, vec![f])).unwrap_err().word, words::WRONG_VAULT);
    // An act after the first that builds on nothing.
    assert_eq!(log::append(&view, &signed(&ks, &k, v, OTHER_KIND, &1u8, 2, vec![])).unwrap_err().word, words::NO_PARENTS);
    // A number already used, and a number that skips.
    assert_eq!(log::append(&view, &signed(&ks, &k, v, OTHER_KIND, &1u8, 1, vec![f])).unwrap_err().word, words::SEQUENCE_REUSED);
    assert_eq!(log::append(&view, &signed(&ks, &k, v, OTHER_KIND, &1u8, 3, vec![f])).unwrap_err().word, words::SEQUENCE_GAP);
    // Parents out of order.
    let a2 = signed(&ks, &k, v, OTHER_KIND, &2u8, 2, vec![f]);
    m.apply(log::append(&view, &a2).unwrap().batch);
    let (mk, _) = key(&mut ks);
    let m1 = signed(&ks, &mk, v, OTHER_KIND, &3u8, 1, vec![f]);
    m.apply(log::append(&m.view(), &m1).unwrap().batch);
    let mut parents = vec![a2.id(), m1.id()];
    parents.sort();
    parents.reverse();
    let body = ActBody { vault: Some(v), kind: OTHER_KIND, payload: vec![], signer: ks.public(&k).unwrap(), seq: 3, parents, at: Moment(3), actor: None };
    let unsorted = SignedAct::sign(body, &ks, &k).unwrap();
    assert_eq!(log::append(&m.view(), &unsorted).unwrap_err().word, words::PARENTS_NOT_CANONICAL);
    // The signer's next act must build on its own last act.
    let off = signed(&ks, &mk, v, OTHER_KIND, &4u8, 2, vec![a2.id()]);
    assert_eq!(log::append(&m.view(), &off).unwrap_err().word, words::SEQUENCE_OFF_CHAIN);
    // A first act that names a vault, and an act that names none, are refused.
    let mut no_vault = signed(&ks, &mk, v, OTHER_KIND, &5u8, 2, vec![m1.id()]).body;
    no_vault.vault = None;
    let no_vault = SignedAct::sign(no_vault, &ks, &mk).unwrap();
    assert_eq!(log::append(&m.view(), &no_vault).unwrap_err().word, words::VAULT_MISSING);
}

#[test]
fn va_10_an_act_held_aside_is_not_in_the_log_and_lands_when_what_it_waits_for_arrives() {
    let (ks, k, chain, mut m) = rooted();
    let v = chain.vault();
    let a = signed(&ks, &k, v, OTHER_KIND, &1u8, 2, vec![chain.first().id()]);
    let b = signed(&ks, &k, v, OTHER_KIND, &2u8, 3, vec![a.id()]);
    let held = log::append(&m.view(), &b).unwrap();
    assert_eq!(held.arrival, Arrival::HeldAside(vec![log::HeldReason::MissingParents(vec![a.id()])]));
    m.apply(held.batch);
    assert!(!log::in_log(&m.view(), &b.id()), "held aside: not applied");
    assert_eq!(log::waiting_for(&m.view(), a.id().0), vec![b.id()]);
    let landed = log::append(&m.view(), &a).unwrap();
    assert!(landed.batch.wants.iter().any(|w| matches!(w, core_rows::store::Want::Owe { work, .. } if *work == WORK_RETRY_HELD)));
    m.apply(landed.batch);
    let retried = log::retry(&m.view(), &b.id()).unwrap();
    assert_eq!(retried.arrival, Arrival::Framed);
    m.apply(retried.batch);
    assert!(log::in_log(&m.view(), &b.id()));
    assert!(log::held(&m.view(), &b.id()).is_none());
    assert!(log::waiting_for(&m.view(), a.id().0).is_empty());
    assert_eq!(log::heads(&m.view()), vec![b.id()]);
    assert_eq!(log::signer_seq(&m.view(), &ks.public(&k).unwrap()).unwrap().last, 3);
}

#[test]
fn an_act_whose_signer_the_fold_does_not_know_is_held_until_it_is_known() {
    let (mut ks, _, chain, mut m) = rooted();
    let (stranger, sp) = key(&mut ks);
    let s = signed(&ks, &stranger, chain.vault(), OTHER_KIND, &1u8, 1, vec![chain.first().id()]);
    assert_eq!(log::append(&m.view(), &s).unwrap().arrival, Arrival::Framed, "the frame judges no standing");
    // The Gate learns from People and Machine that the signer is not known: it holds instead.
    m.apply(log::hold_signer_not_known(&m.view(), &s).unwrap());
    assert!(!log::in_log(&m.view(), &s.id()));
    let wake = log::wake_for_signer(&m.view(), &sp);
    assert_eq!(wake.wants.len(), 1);
    m.apply(wake);
    let r = log::retry(&m.view(), &s.id()).unwrap();
    assert_eq!(r.arrival, Arrival::Framed);
    m.apply(r.batch);
    assert!(log::in_log(&m.view(), &s.id()) && log::held_all(&m.view()).is_empty());
}

/// Old fix VA15: a first act of another issuer is refused with nothing written and the pin kept; old fix VA14, second
/// half: a later act waits until the pinned first act is there.
#[test]
fn a_joining_machine_takes_the_first_act_only_if_it_fingerprints_to_the_pin() {
    let (ks, k, chain, _) = rooted();
    let v = chain.vault();
    let pin = PairingPin { vault: v, checkpoint: None, quorum: QuorumPolicy::owner_roots([ks.public(&k).unwrap()]) };
    assert!(checkpoint::check_first_act(chain.first(), &pin).is_ok());
    let mut other_ks = Keystore::in_memory();
    let (ok, _) = key(&mut other_ks);
    let foreign = start::start_a(&other_ks, &ok, [7; 32], Moment(1)).unwrap();
    assert_eq!(checkpoint::check_first_act(foreign.first(), &pin).unwrap_err().word, words::FIRST_ACT_NOT_PINNED);

    let mut joiner = Machine::new();
    joiner.apply(log::pin(&joiner.view(), v).unwrap());
    let later = signed(&ks, &k, v, OTHER_KIND, &1u8, 2, vec![chain.first().id()]);
    let r = joiner.receive(&later).unwrap();
    assert!(matches!(r, Arrival::HeldAside(ref rs) if rs.contains(&log::HeldReason::FirstActMissing)));
    assert_eq!(log::append(&joiner.view(), foreign.first()).unwrap_err().word, words::FIRST_ACT_NOT_PINNED);
    assert_eq!(joiner.receive(chain.first()).unwrap(), Arrival::Framed);
    assert!(log::in_log(&joiner.view(), &later.id()), "the held act landed once the first act arrived");
    assert_eq!(log::pin(&joiner.view(), foreign.vault()).unwrap_err().word, words::WRONG_VAULT);
}

#[test]
fn va_12_a_vault_with_no_root_takes_nothing_in() {
    let (ks, k, chain, _) = rooted();
    let m = Machine::new();
    assert_eq!(log::may_take_in(&m.view()).unwrap_err().word, words::NOT_ROOTED);
    let later = signed(&ks, &k, chain.vault(), OTHER_KIND, &1u8, 2, vec![chain.first().id()]);
    assert_eq!(log::append(&m.view(), &later).unwrap_err().word, words::NOT_ROOTED);
    let part = start::start_c();
    assert_eq!(part.state(), RootState::MadeNotRooted);
    assert!(!part.is_rooted() && part.vault().is_none());
}

#[test]
fn a_verdict_is_written_once_and_changes_only_by_a_refold() {
    let (_, _, chain, m) = rooted();
    let id = chain.first().id();
    let b = log::record_verdict(&m.view(), &id, Verdict::Counted).unwrap();
    assert_eq!(b.wants.len(), 1);
    let mut m = m;
    m.apply(b);
    assert!(log::record_verdict(&m.view(), &id, Verdict::Counted).unwrap().is_empty());
    let refold = log::record_verdict(&m.view(), &id, Verdict::CountsForNothing(words::NOT_THE_ROOT)).unwrap();
    assert!(!refold.is_empty());
}

// ---------------------------------------------------------------------------------------------
// The order
// ---------------------------------------------------------------------------------------------

/// A log with two branches signed by two keys and a join: f; a1 <- a2 (key k); b1 <- b2 (key m); j joins a2, b2.
fn branches() -> (Keystore, Vec<SignedAct>) {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (mk, _) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [3; 32], Moment(1)).unwrap();
    let v = chain.vault();
    let f = chain.first().clone();
    let a1 = signed(&ks, &k, v, OTHER_KIND, &1u8, 2, vec![f.id()]);
    let a2 = signed(&ks, &k, v, OTHER_KIND, &2u8, 3, vec![a1.id()]);
    let b1 = signed(&ks, &mk, v, OTHER_KIND, &3u8, 1, vec![f.id()]);
    let b2 = signed(&ks, &mk, v, OTHER_KIND, &4u8, 2, vec![b1.id()]);
    let j = signed(&ks, &mk, v, part::KIND_BRANCHES_JOINED, &BranchesJoined, 3, vec![a2.id(), b2.id()]);
    (ks, vec![f, a1, a2, b1, b2, j])
}

fn respects_parents(order: &[ActId], acts: &[SignedAct]) -> bool {
    let pos = |id: &ActId| order.iter().position(|x| x == id);
    acts.iter().all(|a| a.body.parents.iter().all(|p| pos(p) < pos(&a.id())))
}

#[test]
fn va_9_two_machines_that_received_the_same_acts_in_different_orders_fold_in_the_same_order() {
    let (_, acts) = branches();
    let forward = fold_order(&acts, &BTreeSet::new());
    let mut backward_input = acts.clone();
    backward_input.reverse();
    let backward = fold_order(&backward_input, &BTreeSet::new());
    let mut twice = acts.clone();
    twice.extend(acts.iter().cloned());
    assert_eq!(forward, backward);
    assert_eq!(forward, fold_order(&twice, &BTreeSet::new()), "an act given twice counts once");
    assert!(forward.unresolved.is_empty() && forward.acts.len() == acts.len());
    assert!(respects_parents(&forward.acts, &acts));

    // Two machines take the acts in two arrival orders, holding aside what comes early.
    let mut one = Machine::new();
    let mut two = Machine::new();
    one.receive(&acts[0]).unwrap();
    two.receive(&acts[0]).unwrap();
    for a in &acts[1..] {
        one.receive(a).unwrap();
    }
    for a in acts[1..].iter().rev() {
        two.receive(a).unwrap();
    }
    let log_one = log::acts(&one.view());
    let log_two = log::acts(&two.view());
    assert_eq!(log_one, log_two);
    assert!(log::held_all(&two.view()).is_empty());
    assert_eq!(fold(&log_one, None), fold(&log_two, None));
    assert_eq!(log::heads(&one.view()), log::heads(&two.view()));
}

#[test]
fn an_act_that_arrives_late_does_not_change_the_order_of_acts_that_do_not_depend_on_it() {
    let (mut ks, acts) = branches();
    let before = fold_order(&acts, &BTreeSet::new());
    let v = acts[1].body.vault.unwrap();
    let (late_key, _) = key(&mut ks);
    // A late act on an old branch, and one more on top of it.
    let x = signed(&ks, &late_key, v, OTHER_KIND, &9u8, 1, vec![acts[1].id()]);
    let y = signed(&ks, &late_key, v, OTHER_KIND, &10u8, 2, vec![x.id()]);
    let mut all = acts.clone();
    all.push(y.clone());
    all.push(x.clone());
    let after = fold_order(&all, &BTreeSet::new());
    let old: Vec<ActId> = after.acts.iter().filter(|id| **id != x.id() && **id != y.id()).copied().collect();
    assert_eq!(old, before.acts);
    let from = refold_from(&before.acts, &after.acts);
    assert!(after.acts[..from].iter().all(|id| *id != x.id()));
    assert!(after.acts[from] == x.id() || after.acts[from..].contains(&x.id()));
    assert_eq!(refold_from(&before.acts, &before.acts), before.acts.len());
}

#[test]
fn the_order_leaves_out_what_it_cannot_place_and_skips_what_a_checkpoint_covers() {
    let (_, acts) = branches();
    let without_a1: Vec<SignedAct> = acts.iter().filter(|a| a.id() != acts[1].id()).cloned().collect();
    let o = fold_order(&without_a1, &BTreeSet::new());
    let mut unresolved = vec![acts[2].id(), acts[5].id()];
    unresolved.sort();
    assert_eq!(o.unresolved, unresolved, "a2 and the join wait on a1");
    let covered: BTreeSet<ActId> = [acts[0].id(), acts[1].id()].into();
    let c = fold_order(&acts, &covered);
    assert_eq!(c.acts.len(), acts.len() - 2);
    assert!(c.unresolved.is_empty());
    let ancestry = Ancestry::of(&acts);
    assert!(ancestry.is_ancestor(&acts[0].id(), &acts[5].id()));
    assert!(ancestry.concurrent(&acts[2].id(), &acts[4].id()));
    assert_eq!(ancestry.ancestors(&acts[5].id()).len(), 5);
}

// ---------------------------------------------------------------------------------------------
// Vault's kinds and the starts
// ---------------------------------------------------------------------------------------------

#[test]
fn start_a_roots_the_vault_with_the_owners_key_in_one_batch() {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let mut chain = start::start_a(&ks, &k, [4; 32], Moment(1)).unwrap();
    // The other notions' acts of the rooting commit hang on the same chain (their payloads are theirs).
    chain.sign_next(&ks, &k, OTHER_KIND, &"the first person bound to this key", Moment(1)).unwrap();
    chain.sign_next(&ks, &k, Name::new("grant.default_batch"), &"the default Grants", Moment(1)).unwrap();
    let mut m = Machine::new();
    m.apply(chain.rooting_batch(&m.view()).unwrap());
    assert_eq!(log::acts(&m.view()).len(), 3);
    assert_eq!(log::heads(&m.view()), vec![chain.acts()[2].id()]);
    let (part, verdicts) = fold(chain.acts(), None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()));
    assert_eq!(part.state(), RootState::Rooted);
    assert_eq!(part.rooted_by(), Some(RootedBy::OwnerKey));
    assert_eq!(part.vault(), Some(chain.vault()));
    assert_eq!(part.root().unwrap().key, kp);
    assert_eq!(part.seq_of(&kp).unwrap().0, 3);
    let handed = Handed { ancestry: &Ancestry::of(chain.acts()), kit_anchor: None };
    let mut p = part.clone();
    assert_eq!(fold_act(&mut p, &chain.acts()[1], &handed).unwrap_err().word, words::NOT_VAULT_KIND);
    // A rooting commit replayed is not a new rooting.
    assert_eq!(chain.rooting_batch(&m.view()).unwrap_err().word, words::ALREADY_IN_LOG);
}

#[test]
fn start_b_roots_on_our_host_and_the_owners_first_key_makes_it_rooted() {
    let mut ks = Keystore::in_memory();
    let (host, hp) = key(&mut ks);
    let chain = start::start_b(&ks, &host, [5; 32], Moment(1)).unwrap();
    let (mut part, verdicts) = fold(chain.acts(), None);
    assert!(verdicts[0].1.is_ok());
    assert_eq!(part.state(), RootState::RootedNoOwnerKey);
    assert_eq!(part.rooted_by(), Some(RootedBy::OurHost));
    part.owner_key_enrolled().unwrap();
    assert_eq!(part.state(), RootState::Rooted);
    assert_eq!(part.root().unwrap().key, hp, "the root key stays our host's");
    assert!(part.owner_key_enrolled().is_err(), "once only");
}

#[test]
fn a_first_act_with_no_vault_and_the_vault_id_as_its_fingerprint_serves_all_three_starts() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let a = start::start_a(&ks, &k, [6; 32], Moment(1)).unwrap();
    let b = start::start_b(&ks, &k, [6; 32], Moment(1)).unwrap();
    assert_ne!(a.vault(), b.vault(), "how it is rooted is part of the first act");
    // Apart by what they sign, not by the signature's hedge alone: the signed bodies bind the two ways of rooting.
    let rooted_by = |chain: &Chain| chain.first().read::<part::FirstAct>().map(|first| first.rooted_by);
    assert_eq!((rooted_by(&a), rooted_by(&b)), (Some(RootedBy::OwnerKey), Some(RootedBy::OurHost)));
    assert_ne!(a.first().body.canonical(), b.first().body.canonical());
    // Start C: made, not rooted; later rooted as in start A over the rows it holds.
    let mut part = start::start_c();
    let mut c = start::start_a(&ks, &k, [8; 32], Moment(50)).unwrap();
    c.sign_next(&ks, &k, Name::new("setting.travelling_batch"), &"the Setting rows it holds", Moment(50)).unwrap();
    let ancestry = Ancestry::of(c.acts());
    let handed = Handed { ancestry: &ancestry, kit_anchor: None };
    for act in c.acts() {
        fold_frame(&mut part, act).unwrap();
        if ACT_KINDS.contains(&act.body.kind) {
            fold_act(&mut part, act, &handed).unwrap();
        }
    }
    assert_eq!(part.vault(), Some(vault_id_of(c.first())));
    assert!(c.acts()[1..].iter().all(|x| x.body.vault == Some(c.vault())));
}

/// Old fix VA14, first half: the root is handed on only by the root, on a chain of hand-overs (the second half, the
/// chain back to the pin, is `a_joining_machine_takes_the_first_act_only_if_it_fingerprints_to_the_pin`).
#[test]
fn the_root_is_handed_on_by_the_root_alone() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (l, lp) = key(&mut ks);
    let (n, np) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [9; 32], Moment(1)).unwrap();
    let v = chain.vault();
    let f = chain.first().id();
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f]);
    let not_root = handed_on(&ks, &n, v, np, 1, vec![h1.id()]);
    let h2 = handed_on(&ks, &l, v, np, 1, vec![h1.id()]);
    let acts = vec![chain.first().clone(), h1.clone(), not_root.clone(), h2.clone()];
    let (part, verdicts) = fold(&acts, None);
    let verdict = |id: ActId| verdicts.iter().find(|(x, _)| *x == id).unwrap().1.clone();
    assert!(verdict(h1.id()).is_ok() && verdict(h2.id()).is_ok());
    // Before or after h2 in the fold order, N's act counts for nothing: N is not the root, or
    // its act does not build on the act that made N the root.
    assert!(verdict(not_root.id()).is_err());
    assert_eq!(part.root().unwrap().key, np);
    assert_eq!(part.succession().len(), 2);
}

#[test]
fn va_11_an_act_of_the_root_counts_only_when_the_act_that_made_it_the_root_is_among_its_ancestors() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (l, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    let (chain, mut m) = {
        let c = start::start_a(&ks, &k, [10; 32], Moment(1)).unwrap();
        let mut m = Machine::new();
        m.apply(c.rooting_batch(&m.view()).unwrap());
        (c, m)
    };
    let v = chain.vault();
    let f = chain.first().id();
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f]);
    // L hands on as if it were the root, on parents that leave out the act that made it the root.
    let early = handed_on(&ks, &l, v, np, 1, vec![f]);
    m.receive(&h1).unwrap();
    assert_eq!(m.receive(&early).unwrap(), Arrival::Framed, "the frame judges no standing; the fold does");
    let all = log::acts(&m.view());
    let ancestry = Ancestry::of(&all);
    let handed = Handed { ancestry: &ancestry, kit_anchor: None };
    let mut part = VaultPart::made();
    for a in [chain.first(), &h1] {
        fold_frame(&mut part, a).unwrap();
        fold_act(&mut part, a, &handed).unwrap();
    }
    assert_eq!(part.root().unwrap().key, lp);
    assert_eq!(fold_act(&mut part, &early, &handed).unwrap_err().word, words::NOT_ON_ROOT_CHAIN);
    assert_eq!(part.root().unwrap().key, lp, "an act that counts for nothing changes nothing");
    // Folded whole, in either place the order gives it, it counts for nothing.
    let (whole, verdicts) = fold(&all, None);
    assert!(verdicts.iter().find(|(x, _)| *x == early.id()).unwrap().1.is_err());
    assert_eq!(whole.root().unwrap().key, lp);
}

#[test]
fn va_6_two_hand_overs_of_the_root_that_shut_each_other_out_install_neither() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (_, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [11; 32], Moment(1)).unwrap();
    let v = chain.vault();
    let f = chain.first().clone();
    // One root key on two copies signs two hand-overs that do not see each other. The frame
    // never lets both into one log (the second reuses the number: TRIAL[vault-8]), so the rule
    // is shown at the fold, on the whole set the two copies hold together.
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f.id()]);
    let h2 = handed_on(&ks, &k, v, np, 2, vec![f.id()]);
    for set in [vec![f.clone(), h1.clone(), h2.clone()], vec![h2.clone(), f.clone(), h1.clone()]] {
        let ancestry = Ancestry::of(&set);
        let handed = Handed { ancestry: &ancestry, kit_anchor: None };
        let mut part = VaultPart::made();
        let order = ancestry.order(&BTreeSet::new());
        for id in &order.acts {
            let a = set.iter().find(|a| a.id() == *id).unwrap();
            let _ = fold_act(&mut part, a, &handed);
        }
        assert_eq!(part.state(), RootState::RootedNoRootKey);
        assert!(part.root().is_none(), "neither successor is installed");
        assert_eq!(part.fenced().len(), 2);
    }
    let mut m = Machine::new();
    m.receive(&f).unwrap();
    m.receive(&h1).unwrap();
    assert_eq!(log::append(&m.view(), &h2).unwrap_err().word, words::SEQUENCE_REUSED);
}

/// TRIAL[vault-8], the case of card T2's "a hand-over of the root settles by VA-6", as the code holds it today: one
/// root key on two copies signs two hand-overs that do not see each other. When the copies meet, each frame refuses
/// the other's hand-over (the signer's number is used already), so the two never meet in one log: each copy keeps
/// its own successor, an act of that successor waits for ever on the other copy, and VA-6's fence is never reached.
/// The fold's rule for VA-6 is shown on the whole set in `va_6_two_hand_overs_of_the_root_that_shut_each_other_out_install_neither`.
#[test]
fn vault_8_two_hand_overs_by_one_root_key_on_two_copies_split_the_log_today() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (l, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [12; 32], Moment(1)).unwrap();
    let (v, f) = (chain.vault(), chain.first().id());
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f]);
    let h2 = handed_on(&ks, &k, v, np, 2, vec![f]);
    let by_l = signed(&ks, &l, v, OTHER_KIND, &1u8, 1, vec![h1.id()]);
    let (mut one, mut two) = (Machine::new(), Machine::new());
    for m in [&mut one, &mut two] {
        m.apply(chain.rooting_batch(&m.view()).unwrap());
    }
    one.receive(&h1).unwrap();
    one.receive(&by_l).unwrap();
    two.receive(&h2).unwrap();
    // The copies meet: each refuses the other's hand-over, and the act built on it waits.
    assert_eq!(log::append(&one.view(), &h2).unwrap_err().word, words::SEQUENCE_REUSED);
    assert!(matches!(two.receive(&by_l).unwrap(), Arrival::HeldAside(_)));
    assert_eq!(two.receive(&h1).unwrap_err().word, words::SEQUENCE_REUSED);
    assert!(log::held(&two.view(), &by_l.id()).is_some(), "the successor's act on the other copy never lands");
    // Each copy folds its own successor in: neither reads VA-6's fence, and they read two roots.
    let (p1, _) = fold(&log::acts(&one.view()), None);
    let (p2, _) = fold(&log::acts(&two.view()), None);
    assert_eq!(p1.root().unwrap().key, lp);
    assert_eq!(p2.root().unwrap().key, np);
    assert!(p1.fenced().is_empty() && p2.fenced().is_empty());
    assert_eq!(p1.state(), RootState::Rooted);
}

/// Card T1 and b07-9: Vault's rule is a `FoldRule` on an act's parts, which carry the signer by key id; the root is
/// kept by key id, and the rule gives the same part as the fold of the whole signed act.
#[test]
fn t1_vaults_rule_reads_an_acts_parts_and_keeps_the_root_by_key_id() {
    use core_rows::act::FoldRule;
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let (_, lp) = key(&mut ks);
    let (m, _) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [13; 32], Moment(1)).unwrap();
    let (v, f) = (chain.vault(), chain.first().clone());
    let h = handed_on(&ks, &k, v, lp, 2, vec![f.id()]);
    let not_root = signed(&ks, &m, v, part::KIND_ROOT_HANDED_ON, &RootHandedOn { to: kp }, 1, vec![h.id()]);
    let acts = [f.clone(), h.clone()];
    let ancestry = Ancestry::of(&[f.clone(), h.clone(), not_root.clone()]);
    let handed = Handed { ancestry: &ancestry, kit_anchor: None };
    let mut by_parts = VaultPart::made();
    for a in &acts {
        let parts = fold_frame(&mut by_parts, a).unwrap();
        assert_eq!(parts, a.parts_as_framed(), "the frame hands on the parts it verified (a format-2 act has none without its signer's pins)");
        assert!(VaultRule.kinds().contains(&a.body.kind));
        VaultRule.fold_act(&mut by_parts, &parts, &handed).unwrap();
    }
    assert_eq!(by_parts.root_key(), Some(part::RootKey { key: lp.id(), since: h.id() }));
    assert_eq!(by_parts.root().map(|r| r.key), Some(lp), "the join still gives the Gate the root's public key");
    let before = by_parts.clone();
    let refused = VaultRule.fold_act(&mut by_parts, &not_root.parts().unwrap(), &handed).unwrap_err();
    assert_eq!(refused.word, words::NOT_THE_ROOT);
    assert_eq!(by_parts, before, "a refusal leaves the part as it was");
    let (by_act, _) = fold(&acts, None);
    assert_eq!(by_act.root_key(), by_parts.root_key());
    assert_eq!(by_act.succession(), by_parts.succession());
}

#[test]
fn va_7_a_root_is_appointed_only_by_the_owners_kit_on_a_vault_he_roots_and_never_by_our_host() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (anchor, ap) = key(&mut ks);
    let (_, newp) = key(&mut ks);
    let (_, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    // An owner-rooted vault whose root forked away.
    let chain = start::start_a(&ks, &k, [12; 32], Moment(1)).unwrap();
    let v = chain.vault();
    let f = chain.first().clone();
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f.id()]);
    let h2 = handed_on(&ks, &k, v, np, 2, vec![f.id()]);
    let set = vec![f.clone(), h1.clone(), h2.clone()];
    let ancestry = Ancestry::of(&set);
    let handed = Handed { ancestry: &ancestry, kit_anchor: Some(ap) };
    let mut part = VaultPart::made();
    for a in &set {
        let _ = fold_act(&mut part, a, &handed);
    }
    assert_eq!(part.state(), RootState::RootedNoRootKey);
    let by_k = signed(&ks, &k, v, part::KIND_ROOT_APPOINTED, &RootAppointed { to: newp }, 3, vec![h1.id(), h2.id()]);
    assert_eq!(fold_act(&mut part.clone(), &by_k, &handed).unwrap_err().word, words::NOT_THE_ANCHOR);
    let by_anchor = signed(&ks, &anchor, v, part::KIND_ROOT_APPOINTED, &RootAppointed { to: newp }, 1, vec![h1.id(), h2.id()]);
    let mut appointed = part.clone();
    fold_act(&mut appointed, &by_anchor, &handed).unwrap();
    assert_eq!(appointed.root().unwrap().key, newp);

    // On a vault rooted on our host there is no appointment, by anyone.
    let (host, _) = key(&mut ks);
    let hosted = start::start_b(&ks, &host, [13; 32], Moment(1)).unwrap();
    let (mut hp, _) = fold(hosted.acts(), Some(ap));
    let appoint = signed(&ks, &anchor, hosted.vault(), part::KIND_ROOT_APPOINTED, &RootAppointed { to: newp }, 1, vec![hosted.first().id()]);
    let hosted_ancestry = Ancestry::of([hosted.first(), &appoint]);
    let h = Handed { ancestry: &hosted_ancestry, kit_anchor: Some(ap) };
    assert!(fold_act(&mut hp, &appoint, &h).is_err());
    // A hosted root cannot hand itself on: the table has no such row.
    let hand = handed_on(&ks, &host, hosted.vault(), newp, 2, vec![hosted.first().id()]);
    let hand_ancestry = Ancestry::of([hosted.first(), &hand]);
    let h = Handed { ancestry: &hand_ancestry, kit_anchor: None };
    assert_eq!(fold_act(&mut hp, &hand, &h).unwrap_err().word, core_base::register::WORD_NO_SUCH_MOVE);
}

#[test]
fn a_join_of_branches_needs_two_parents() {
    let (ks, acts) = branches();
    let ancestry = Ancestry::of(&acts);
    let handed = Handed { ancestry: &ancestry, kit_anchor: None };
    let (mut part, verdicts) = fold(&acts, None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "the join counts");
    let _ = ks;
    let mut one_parent = acts[5].clone();
    one_parent.body.parents.truncate(1);
    assert_eq!(fold_act(&mut part, &one_parent, &handed).unwrap_err().word, words::JOIN_MALFORMED);
}

// ---------------------------------------------------------------------------------------------
// The checkpoint
// ---------------------------------------------------------------------------------------------

/// Old fix VA1: a checkpoint is taken only when every part is there, it is the pinned one, and its attestations meet
/// the pinned quorum of distinct roots (one root twice is one).
#[test]
fn a_checkpoint_is_taken_only_as_pinned_and_with_the_pinned_quorum() {
    let mut ks = Keystore::in_memory();
    let roots: Vec<(KeyHandle, PublicKey)> = (0..3).map(|_| key(&mut ks)).collect();
    assert_eq!(QuorumPolicy::owner_roots([roots[0].1]).required, 1);
    assert_eq!(QuorumPolicy::owner_roots([roots[0].1, roots[1].1]).required, 1);
    let policy = QuorumPolicy::owner_roots(roots.iter().map(|r| r.1));
    assert_eq!(policy.required, 2, "two distinct signatures from three roots on");
    assert_eq!(policy.clone().at_least(1).required, 2, "a count only rises");

    let (_, acts) = branches();
    let covered: BTreeSet<ActId> = acts.iter().map(|a| a.id()).collect();
    let vault = acts[1].body.vault.unwrap();
    let mut sealed = checkpoint::seal(vault, vec![acts[5].id()], covered, policy.clone(), b"the folded state".to_vec());
    let mut pin = PairingPin { vault, checkpoint: Some(sealed.header.id()), quorum: policy.clone() };
    sealed.attestations.push(checkpoint::attest(&ks, &roots[0].0, &sealed.header).unwrap());
    assert_eq!(checkpoint::check_checkpoint(&sealed, &pin).unwrap_err().word, words::CHECKPOINT_QUORUM);
    // The same root twice is one root.
    sealed.attestations.push(checkpoint::attest(&ks, &roots[0].0, &sealed.header).unwrap());
    assert_eq!(checkpoint::check_checkpoint(&sealed, &pin).unwrap_err().word, words::CHECKPOINT_QUORUM);
    sealed.attestations.push(checkpoint::attest(&ks, &roots[2].0, &sealed.header).unwrap());
    assert!(checkpoint::check_checkpoint(&sealed, &pin).is_ok());

    let mut tampered = sealed.clone();
    tampered.image.push(0);
    assert_eq!(checkpoint::check_checkpoint(&tampered, &pin).unwrap_err().word, words::CHECKPOINT_CONTENT);
    let mut short = sealed.clone();
    short.covered.pop();
    assert_eq!(checkpoint::check_checkpoint(&short, &pin).unwrap_err().word, words::CHECKPOINT_CONTENT);
    // A checkpoint cannot choose its own signers: one that names another policy is refused.
    let (stranger, sp) = key(&mut ks);
    let own_choice = checkpoint::seal(vault, vec![acts[5].id()], acts.iter().map(|a| a.id()).collect(), QuorumPolicy::our_host(sp), b"x".to_vec());
    let mut own_choice = own_choice;
    own_choice.attestations.push(checkpoint::attest(&ks, &stranger, &own_choice.header).unwrap());
    pin.checkpoint = None;
    assert_eq!(checkpoint::check_checkpoint(&own_choice, &pin).unwrap_err().word, words::CHECKPOINT_NOT_PINNED);
    pin.checkpoint = Some(own_choice.header.id());
    pin.vault = VaultId::of(&[b"another"]);
    assert_eq!(checkpoint::check_checkpoint(&sealed, &pin).unwrap_err().word, words::WRONG_VAULT);
}

/// The checkpoint a pairing pins (identity hub `#checkpoints`, finding F33): made from the history alone, so the same
/// history read in any order makes the same checkpoint, which the pin's check takes once its quorum attests it; a
/// history with one act fewer makes another, which the same pin refuses.
#[test]
fn the_checkpoint_of_a_history_is_made_again_from_that_history_and_from_no_other() {
    let mut ks = Keystore::in_memory();
    let (root, public) = key(&mut ks);
    let policy = QuorumPolicy::owner_roots([public]);
    let (_, acts) = branches();
    let vault = acts[1].body.vault.unwrap();
    let mut held = checkpoint::of_history(vault, &acts, policy.clone());
    let pin = PairingPin { vault, checkpoint: Some(held.header.id()), quorum: policy.clone() };
    let mut reversed = acts.clone();
    reversed.reverse();
    assert_eq!(checkpoint::of_history(vault, &reversed, policy.clone()), held, "the same history, read in another order");
    assert_eq!(held.covered.len(), acts.len());
    assert!(!held.header.heads.is_empty() && held.header.heads.iter().all(|head| acts.iter().all(|act| !act.body.parents.contains(head))));
    held.attestations.push(checkpoint::attest(&ks, &root, &held.header).unwrap());
    assert!(checkpoint::check_checkpoint(&held, &pin).is_ok());
    let mut fewer = checkpoint::of_history(vault, &acts[..acts.len() - 1], policy.clone());
    fewer.attestations.push(checkpoint::attest(&ks, &root, &fewer.header).unwrap());
    assert_eq!(checkpoint::check_checkpoint(&fewer, &pin).unwrap_err().word, words::CHECKPOINT_NOT_PINNED);
}

// ---------------------------------------------------------------------------------------------
// The end of the vault
// ---------------------------------------------------------------------------------------------

#[test]
fn va_13_a_deleted_vault_can_be_returned_and_an_erased_one_cannot() {
    let mut m = Machine::new();
    let owner = Id::of(P, &[b"second owner"]);
    m.apply(end::ask(&m.view(), EndAct::Delete, Moment(100)).unwrap());
    assert_eq!(end::ask(&m.view(), EndAct::Erase, Moment(100)).unwrap_err().word, core_base::register::WORD_NO_SUCH_MOVE);
    m.apply(end::object(&m.view(), owner).unwrap());
    assert_eq!(end::end(&m.view()).unwrap().state, EndState::Held);
    assert_eq!(end::land(&m.view(), Moment(200)).unwrap_err().word, core_base::register::WORD_NO_SUCH_MOVE);
    m.apply(end::objections_end(&m.view(), &[owner]).unwrap());
    assert_eq!(end::land(&m.view(), Moment(99)).unwrap_err().word, words::WAIT_NOT_OVER);
    m.apply(end::land(&m.view(), Moment(100)).unwrap());
    assert_eq!(end::end(&m.view()).unwrap().state, EndState::Deleted);
    m.apply(end::return_deleted(&m.view()).unwrap());
    assert!(end::end(&m.view()).is_none(), "returned: rooted again");

    m.apply(end::ask(&m.view(), EndAct::Erase, Moment(0)).unwrap());
    m.apply(end::land(&m.view(), Moment(0)).unwrap());
    assert_eq!(end::end(&m.view()).unwrap().state, EndState::Erased);
    assert_eq!(end::return_deleted(&m.view()).unwrap_err().word, core_base::register::WORD_NO_SUCH_MOVE);
    assert!(END_LIFE.is_end(EndState::Erased));
    assert!(END_LIFE.is_end(EndState::Gone));
}

#[test]
fn va_8_a_restore_never_rolls_back_the_log() {
    use core_rows::store::OverLive;
    for k in kinds() {
        assert_ne!(k.over_live, OverLive::Content, "{} must not be taken from an image over the live vault", k.name);
    }
    let act = kinds().into_iter().find(|k| k.name == log::KIND_SIGNED_ACT).unwrap();
    assert!(act.travels());
    assert_eq!(act.over_live, OverLive::Live);
}

// ---------------------------------------------------------------------------------------------
// Card T2: an end of standing, proved on its own branch
// ---------------------------------------------------------------------------------------------

const KIND_KEY_REMOVED: Name = Name::new("people.key_removed");

fn every_order(n: usize) -> Vec<Vec<usize>> {
    if n == 0 {
        return vec![vec![]];
    }
    let mut out = Vec::new();
    for rest in every_order(n - 1) {
        for at in 0..=rest.len() {
            let mut o = rest.clone();
            o.insert(at, n - 1);
            out.push(o);
        }
    }
    out
}

/// A small log: the first act f (root key k); u, an act of key u on f; e1, an end signed by k on f; e2, an end signed
/// by k on e1 (it waits on its parent when it comes first); e3, an end signed by key j on f (e1 and e3 are two ends
/// of one moment).
fn a_log_with_ends() -> (Chain, [SignedAct; 4], [PublicKey; 3]) {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let (u, up) = key(&mut ks);
    let (j, jp) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [7; 32], Moment(1)).unwrap();
    let (v, f) = (chain.vault(), chain.first().id());
    let act_u = signed(&ks, &u, v, OTHER_KIND, &1u8, 1, vec![f]);
    let e1 = signed(&ks, &k, v, KIND_KEY_REMOVED, &up, 2, vec![f]);
    let e2 = signed(&ks, &k, v, KIND_KEY_REMOVED, &jp, 3, vec![e1.id()]);
    let e3 = signed(&ks, &j, v, KIND_KEY_REMOVED, &kp, 1, vec![f]);
    (chain, [act_u, e1, e2, e3], [kp, up, jp])
}

/// Old fix VA6: an act waits for its parents and then lands, and every arrival order gives the same order and ancestry.
/// Old fix VA13, Vault's share: an end's branch (`Ancestry::branch_of`) is its ancestors alone, the parent state the
/// Gate checks its standing against.
#[test]
fn t2_every_arrival_order_of_a_small_log_gives_the_same_ends_and_the_same_reach() {
    let (chain, acts, _) = a_log_with_ends();
    let [u, e1, e2, e3] = acts.clone().map(|a| a.id());
    let mut seen: Option<(Vec<ActId>, Ancestry)> = None;
    for order in every_order(acts.len()) {
        let mut m = Machine::new();
        m.apply(chain.rooting_batch(&m.view()).unwrap());
        for &i in &order {
            let arrival = m.receive(&acts[i]).unwrap();
            if i == 2 && !log::in_log(&m.view(), &e1) {
                assert!(matches!(arrival, Arrival::HeldAside(_)), "an end that comes before its parent waits for it");
            }
        }
        let view = m.view();
        assert!(log::held_all(&view).is_empty(), "nothing stays held once every parent is here ({order:?})");
        let held = log::acts(&view);
        let ancestry = Ancestry::of(&held);
        let fold = ancestry.order(&BTreeSet::new()).acts;
        match &seen {
            None => seen = Some((fold, ancestry)),
            Some((f0, a0)) => {
                assert_eq!(&fold, f0, "Vault's order is the same in every arrival order ({order:?})");
                assert_eq!(&ancestry, a0, "the ancestry is the same in every arrival order ({order:?})");
            }
        }
    }
    let (_, a) = seen.unwrap();
    // An end reaches the act of its moment it had not seen; two ends of one moment reach each other, in both id orders.
    assert!(a.reaches(&e1, &u) && a.reaches(&e3, &u));
    assert!(a.reaches(&e1, &e3) && a.reaches(&e3, &e1));
    // An end does not reach what it had seen, nor itself.
    assert!(!a.reaches(&e2, &e1) && !a.reaches(&e1, &e1) && !a.reaches(&e1, &chain.first().id()));
    // Each end is proved on its own branch: its ancestors, and nothing of the other branches.
    let b2 = a.branch_of(&e2);
    assert!(b2.contains(&e1) && b2.contains(&chain.first().id()));
    assert!(!b2.contains(&u) && !b2.contains(&e3) && !b2.contains(&e2));
    assert_eq!(a.branch_of(&e3).len(), 1, "e3's branch is the first act alone");
    assert_eq!(a.reached_by(&e1), { let mut v = vec![u, e2, e3]; v.sort(); v });
}

#[test]
fn t2_a_counted_act_a_proved_end_had_not_seen_stays_in_the_log_as_a_proposal() {
    let (chain, acts, _) = a_log_with_ends();
    let mut m = Machine::new();
    m.apply(chain.rooting_batch(&m.view()).unwrap());
    for a in &acts {
        m.receive(a).unwrap();
    }
    let (u, e1) = (acts[0].id(), acts[1].id());
    let b = log::record_verdict(&m.view(), &u, Verdict::Counted).unwrap();
    m.apply(b);
    let b = log::record_proof(&m.view(), &e1, Verdict::Counted).unwrap();
    m.apply(b);
    let b = log::record_reached(&m.view(), &u, KIND_KEY_REMOVED).unwrap();
    m.apply(b);
    assert_eq!(log::verdict(&m.view(), &u), Some(Verdict::CountsForNothing(KIND_KEY_REMOVED)));
    assert!(log::in_log(&m.view(), &u), "the act is kept, as a proposal its writer can make again");
    assert!(log::record_reached(&m.view(), &u, KIND_KEY_REMOVED).unwrap().is_empty(), "a second end changes nothing more");
    assert_eq!(log::verdict(&m.view(), &e1), Some(Verdict::Proved), "a proved end has a verdict of its own");
    assert!(log::record_proof(&m.view(), &e1, Verdict::Counted).unwrap().is_empty());
    // A proved end holds: neither a fold made again nor a concurrent proved end that had not seen it takes it away.
    let e3 = acts[3].id();
    m.apply(log::record_proof(&m.view(), &e3, Verdict::Counted).unwrap());
    assert!(log::record_reached(&m.view(), &e1, KIND_KEY_REMOVED).unwrap().is_empty());
    assert!(log::record_verdict(&m.view(), &e1, Verdict::CountsForNothing(words::NOT_THE_ROOT)).unwrap().is_empty());
    assert!(log::record_verdict(&m.view(), &e1, Verdict::Counted).unwrap().is_empty());
    assert!(log::record_proof(&m.view(), &e1, Verdict::CountsForNothing(words::NOT_THE_ROOT)).unwrap().is_empty());
    assert_eq!(log::verdict(&m.view(), &e1), Some(Verdict::Proved));
    assert_eq!(log::verdict(&m.view(), &e3), Some(Verdict::Proved));
}

#[test]
fn the_holder_of_the_root_always_stays_when_two_owners_remove_each_other() {
    let mut ks = Keystore::in_memory();
    let (k, kp) = key(&mut ks);
    let (j, jp) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [9; 32], Moment(1)).unwrap();
    let (v, f) = (chain.vault(), chain.first().clone());
    // Two Owners of one moment: k (the root's holder) puts j out, j puts k out.
    let k_takes_j = signed(&ks, &k, v, KIND_KEY_REMOVED, &jp, 2, vec![f.id()]);
    let j_takes_k = signed(&ks, &j, v, KIND_KEY_REMOVED, &kp, 1, vec![f.id()]);
    let takes = |id: ActId| if id == k_takes_j.id() { jp } else { kp };
    for order in every_order(2) {
        let two = [&k_takes_j, &j_takes_k];
        let mut log = vec![f.clone()];
        log.extend(order.iter().map(|&i| two[i].clone()));
        let (part, verdicts) = fold(&log, None);
        assert!(verdicts.iter().all(|(_, r)| r.is_ok()));
        assert_eq!(part.root().map(|r| r.key), Some(kp));
        for (id, _) in verdicts.iter().skip(1) {
            let r = end_spares_root(&part, &[takes(*id)]);
            if takes(*id) == kp {
                assert_eq!(r.unwrap_err().word, words::ROOT_STAYS, "the root's holder stays ({order:?})");
            } else {
                assert!(r.is_ok(), "the other Owner's end holds ({order:?})");
            }
        }
    }
    // Once the root is handed on to j, the root's holder is j.
    let handed = handed_on(&ks, &k, v, jp, 2, vec![f.id()]);
    let (part, _) = fold(&[f, handed], None);
    assert_eq!(end_spares_root(&part, &[jp]).unwrap_err().word, words::ROOT_STAYS);
    assert!(end_spares_root(&part, &[kp]).is_ok());
}

#[test]
fn t1_vault_hands_on_the_parts_of_a_verified_act_only() {
    let (chain, acts, _) = a_log_with_ends();
    let parts = acts[1].parts().expect("a verified act has parts");
    assert_eq!(parts.id, acts[1].id().0);
    assert_eq!(parts.vault.map(|v| v.0), Some(chain.vault().0));
    assert_eq!(parts.signer, acts[1].body.signer.id());
    assert_eq!(parts.parents.iter().map(|p| ActId(p.0)).collect::<Vec<_>>(), acts[1].body.parents);
    assert_eq!((parts.seq, &parts.kind, &parts.payload), (2, &KIND_KEY_REMOVED, &acts[1].body.payload));
    let mut forged = acts[1].clone();
    forged.body.seq = 9;
    assert!(forged.parts().is_none());
}

// ---------------------------------------------------------------------------------------------
// The old engine's fixes, as properties (brief 07's table: VA2, VA7, VA10, VA12, VA18)
// ---------------------------------------------------------------------------------------------

#[test]
fn va12_an_act_writes_only_its_own_row_its_parents_heads_and_its_signers_number() {
    let (mut ks, k, chain, m) = rooted();
    let (u, up) = key(&mut ks);
    let f = chain.first().id();
    let act = signed(&ks, &u, chain.vault(), OTHER_KIND, &1u8, 1, vec![f]);
    let a = log::append(&m.view(), &act).unwrap();
    let mut touched: Vec<(Name, Vec<u8>)> = a
        .batch
        .wants
        .iter()
        .filter_map(|w| match w {
            core_rows::store::Want::Put(d) => Some((d.key.table.clone(), d.key.key.clone())),
            core_rows::store::Want::Delete(k) => Some((k.table.clone(), k.key.clone())),
            core_rows::store::Want::Owe { .. } => None,
        })
        .collect();
    touched.sort();
    let mut want = vec![
        (log::TABLE_ACT, act.id().0.to_stored().to_vec()),
        (log::TABLE_HEAD, f.0.to_stored().to_vec()),
        (log::TABLE_HEAD, act.id().0.to_stored().to_vec()),
        (log::TABLE_SIGNER_SEQ, up.id().to_stored().to_vec()),
    ];
    want.sort();
    assert_eq!(touched, want, "no other row, and no other signer's number, is touched");
    let kp = ks.public(&k).unwrap();
    let mut m = m;
    m.apply(a.batch);
    assert_eq!(log::signer_seq(&m.view(), &kp).map(|s| s.last), Some(1), "the root's number is unchanged");
}

#[test]
fn va18_an_act_names_as_many_parents_as_there_are_heads_and_a_join_keeps_every_ancestor() {
    let (mut ks, k, chain, mut m) = rooted();
    let f = chain.first().id();
    let mut heads = Vec::new();
    for n in 0..40u8 {
        let (h, _) = key(&mut ks);
        let a = signed(&ks, &h, chain.vault(), OTHER_KIND, &n, 1, vec![f]);
        assert_eq!(m.receive(&a).unwrap(), Arrival::Framed);
        heads.push(a.id());
    }
    assert_eq!(log::heads(&m.view()).len(), 40, "no head is dropped for their count");
    let join = signed(&ks, &k, chain.vault(), part::KIND_BRANCHES_JOINED, &BranchesJoined, 2, heads.clone());
    assert_eq!(m.receive(&join).unwrap(), Arrival::Framed, "no bound on the parents beyond the act's own bytes");
    assert_eq!(log::heads(&m.view()), vec![join.id()]);
    let ancestry = Ancestry::of(&log::acts(&m.view()));
    assert_eq!(ancestry.ancestors(&join.id()).len(), 41, "the join keeps every branch and the first act");
}

#[test]
fn va7_the_same_act_is_the_same_bytes_on_every_machine_and_reads_back_whole() {
    let (mut ks, _, chain, m1) = rooted();
    let mut m2 = Machine::new();
    m2.apply(chain.rooting_batch(&m2.view()).unwrap());
    let (u, _) = key(&mut ks);
    let act = signed(&ks, &u, chain.vault(), OTHER_KIND, &5u8, 1, vec![chain.first().id()]);
    let mut m1 = m1;
    m1.receive(&act).unwrap();
    m2.receive(&act).unwrap();
    let key = core_rows::store::RowKey::by_id(log::TABLE_ACT, act.id().0);
    use core_rows::store::View;
    assert_eq!(m1.view().get(&key).unwrap().body, m2.view().get(&key).unwrap().body);
    let back = log::act(&m1.view(), &act.id()).unwrap();
    assert_eq!((back.id(), &back), (act.id(), &act));
    assert!(back.verify());
}

/// b07-1: the act's row is in the stored form, and the bytes an act is signed over are what they were: the postcard
/// bytes of its body, with the payload as a plain run of numbers. Card T23: for an act that names no actor, those
/// bytes are the frame's as it was before it could name one.
#[test]
fn va7_the_act_row_is_in_the_stored_form_and_the_signed_bytes_are_unchanged() {
    #[derive(serde::Serialize)]
    struct BodyAsSigned<'a> {
        vault: Option<VaultId>,
        kind: &'a Name,
        payload: &'a Vec<u8>,
        signer: PublicKey,
        seq: u64,
        parents: &'a Vec<ActId>,
        at: Moment,
    }
    let (ks, k, chain, _) = rooted();
    let a = signed(&ks, &k, chain.vault(), OTHER_KIND, &[200u8, 7, 255], 2, vec![chain.first().id()]);
    let b = &a.body;
    let plain = BodyAsSigned { vault: b.vault, kind: &b.kind, payload: &b.payload, signer: b.signer, seq: b.seq, parents: &b.parents, at: b.at };
    assert_eq!(b.canonical(), postcard::to_allocvec(&plain).unwrap());
    assert!(a.verify());
    let body = log::act_row_body(&a);
    assert_eq!(body.first(), Some(&core_rows::form::FORM_V1));
    let row = core_rows::store::Row { kind: log::KIND_SIGNED_ACT, place: log::log_place(), stamp: Stamp { who: a.id().0, when: Moment(1), basis: a.id().0, machine: a.id().0 }, body, readers: None };
    assert_eq!(log::read_act(&row), Some(a.clone()));
    let mut moved = row.clone();
    moved.body = postcard::to_allocvec(&a).unwrap();
    assert_eq!(log::read_act(&moved), None, "a row in another form is not read as an act");
}

#[test]
fn va2_a_join_of_branches_changes_nothing_but_its_signers_number() {
    let (_, acts) = branches();
    let (before, _) = fold(&acts[..5], None);
    let (after, verdicts) = fold(&acts, None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()));
    assert_eq!((before.state(), before.root(), before.succession(), before.fenced()), (after.state(), after.root(), after.succession(), after.fenced()));
    let joiner = acts[5].body.signer;
    assert_eq!(after.seq_of(&joiner).map(|(n, _)| n), Some(3));
}

#[test]
fn va10_the_order_from_a_checkpoint_of_a_prefix_is_the_tail_of_the_full_order() {
    let (_, acts) = branches();
    let full = fold_order(&acts, &BTreeSet::new()).acts;
    let ancestry = Ancestry::of(&acts);
    for p in 0..=full.len() {
        let covered: BTreeSet<ActId> = full[..p].iter().copied().collect();
        assert_eq!(fold_order(&acts, &covered).acts, full[p..].to_vec(), "prefix of {p}");
        assert!(ancestry.covers_a_prefix(&covered), "prefix of {p}");
    }
    // Every set closed under ancestry: where Vault says it is a prefix, going on from it is the full replay's order.
    let mut not_prefixes = 0;
    let ids: Vec<ActId> = acts.iter().map(|a| a.id()).collect();
    for bits in 0u32..(1 << ids.len()) {
        let covered: BTreeSet<ActId> = (0..ids.len()).filter(|i| bits & (1 << i) != 0).map(|i| ids[i]).collect();
        if !covered.iter().all(|c| ancestry.ancestors(c).is_subset(&covered)) {
            continue;
        }
        let tail: Vec<ActId> = full.iter().filter(|a| !covered.contains(a)).copied().collect();
        if ancestry.covers_a_prefix(&covered) {
            assert_eq!(fold_order(&acts, &covered).acts, tail);
        } else {
            not_prefixes += 1;
        }
    }
    assert!(not_prefixes > 0, "a checkpoint that a late act sorting before it makes no prefix is told apart");
}

/// Old fix VA4: a deleted vault serves nothing, and an end row that does not read fails closed.
#[test]
fn va4_a_deleted_vault_serves_nothing_and_an_unreadable_end_fails_closed() {
    let mut m = Machine::new();
    assert!(end::serves(end::read_end(&m.view()).unwrap().as_ref()).is_ok());
    m.apply(end::ask(&m.view(), EndAct::Delete, Moment(10)).unwrap());
    assert!(end::serves(end::read_end(&m.view()).unwrap().as_ref()).is_ok(), "while the end waits, the vault serves");
    m.apply(end::land(&m.view(), Moment(10)).unwrap());
    assert_eq!(end::serves(end::read_end(&m.view()).unwrap().as_ref()).unwrap_err().word, words::DELETED);
    let mut broken = Machine::new();
    let key = core_rows::store::RowKey::new(end::TABLE_END, b"vault".as_slice());
    let row = core_rows::store::Draft { key, kind: end::KIND_END, place: log::log_place(), body: vec![9, 9, 9], readers: None };
    broken.apply(Batch::new().put(row));
    assert_eq!(end::read_end(&broken.view()).unwrap_err().word, words::END_UNREADABLE);
    assert_eq!(end::ask(&broken.view(), EndAct::Delete, Moment(1)).unwrap_err().word, words::END_UNREADABLE, "no move over a row that does not read");
}

#[test]
fn own_open_a_root_key_or_a_way_to_appoint_one_remains_after_a_change() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (_, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    let (_, anchor) = key(&mut ks);
    for start_b in [false, true] {
        let chain = if start_b { start::start_b(&ks, &k, [12; 32], Moment(1)) } else { start::start_a(&ks, &k, [12; 32], Moment(1)) }.unwrap();
        let (v, f) = (chain.vault(), chain.first().clone());
        let (made, _) = fold(&[f.clone()], None);
        assert!(made.root_way_remains(None).is_ok(), "a rooted vault with its root key");
        // Two hand-overs of one moment fence each other (VA-6): no root key is left.
        let h1 = handed_on(&ks, &k, v, lp, 2, vec![f.id()]);
        let h2 = handed_on(&ks, &k, v, np, 2, vec![f.id()]);
        let set = [f.clone(), h1, h2];
        let ancestry = Ancestry::of(&set);
        let handed = Handed { ancestry: &ancestry, kit_anchor: None };
        let mut part = VaultPart::made();
        for id in ancestry.order(&BTreeSet::new()).acts {
            let _ = fold_act(&mut part, set.iter().find(|a| a.id() == id).unwrap(), &handed); // the rival counts for nothing
            if start_b && id == f.id() {
                part.owner_key_enrolled().unwrap();
            }
        }
        assert!(part.root().is_none());
        assert_eq!(part.root_way_remains(None).unwrap_err().word, words::NO_ROOT_WAY, "no root key and no kit");
        let with_kit = part.root_way_remains(Some(anchor));
        if start_b {
            assert_eq!(with_kit.unwrap_err().word, words::NO_ROOT_WAY, "our host's root is never appointed by a kit");
        } else {
            assert!(with_kit.is_ok(), "the owner's kit can appoint a root");
        }
    }
    assert!(VaultPart::made().root_way_remains(None).is_ok(), "a vault not yet rooted is one machine");
}

/// Old fix VA8: the same folded state seals to the same header, and a moved root policy seals anew.
#[test]
fn va8_the_same_folded_state_seals_to_the_head_and_a_moved_root_policy_seals_anew() {
    let mut ks = Keystore::in_memory();
    let (r1, p1) = key(&mut ks);
    let (_, p2) = key(&mut ks);
    let (_, acts) = branches();
    let covered: BTreeSet<ActId> = acts.iter().map(|a| a.id()).collect();
    let vault = acts[1].body.vault.unwrap();
    let seal = |q: QuorumPolicy| checkpoint::seal(vault, vec![acts[5].id()], covered.clone(), q, b"state".to_vec());
    let head = seal(QuorumPolicy::owner_roots([p1]));
    // Built again over the same state and policy: the head's id, so nothing new is kept and nothing more is owed.
    assert_eq!(seal(QuorumPolicy::owner_roots([p1])).header.id(), head.header.id());
    let attested = [checkpoint::attest(&ks, &r1, &head.header).unwrap()];
    assert!(head.header.quorum.is_met(&head.header, &attested));
    // The root policy moved, the coverage did not: a new checkpoint, which the old attestations do not carry.
    let moved = seal(QuorumPolicy::owner_roots([p1, p2]).at_least(2));
    assert_ne!(moved.header.id(), head.header.id());
    assert!(!moved.header.quorum.is_met(&moved.header, &attested));
}

/// The door of a key's own pins in the act that binds it (an invitee's accept, `part::pin_at_own_binding`): the key's
/// own proof over this vault pins it, once; another key's proof, or a second pin, pins nothing.
#[test]
fn a_key_pins_its_own_keys_in_the_act_that_binds_it_by_its_own_proof_only() {
    let (mut ks, _, chain, _) = rooted();
    let (part, _) = fold(chain.acts(), None);
    let ((k, k_pub), (other, _)) = (key(&mut ks), key(&mut ks));
    let binding = ActId(Id::of(Purpose::new("test.own_pins"), &[b"the accept"]));
    let mut forged = part.clone();
    assert!(!part::pin_at_own_binding(&mut forged, &k_pub, &signer_pinned(&ks, &other, chain.vault()).unwrap(), binding), "another key's proof pins nothing");
    assert!(forged.pins_of(&k_pub).is_none());
    let mut own = part.clone();
    assert!(part::pin_at_own_binding(&mut own, &k_pub, &signer_pinned(&ks, &k, chain.vault()).unwrap(), binding), "the key's own proof pins it");
    assert_eq!(own.pinned_by(&k_pub.id()), Some(binding));
    assert!(!part::pin_at_own_binding(&mut own, &k_pub, &signer_pinned(&ks, &k, chain.vault()).unwrap(), binding), "a pin is never made twice");
}
