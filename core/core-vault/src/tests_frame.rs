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
fn va_5_a_cancel_of_the_way_back_in_is_final() {
    assert!(WAY_BACK_LIFE.is_end(WayBackState::Cancelled));
    assert_eq!(WAY_BACK_LIFE.only(WayBackState::Waiting, WayBackMove::Cancel).unwrap(), WayBackState::Cancelled);
}

// ---------------------------------------------------------------------------------------------
// The frame
// ---------------------------------------------------------------------------------------------

/// Old fix VA3, Vault's share: a replay of an act already in the log writes nothing, so the row's first-seen stamp
/// stays (a refold writes verdict rows only, never the act's row).
#[test]
fn a_replay_of_an_act_in_the_log_changes_nothing() {
    let (_, _, chain, m) = rooted();
    let again = log::append(&m.view(), chain.first()).unwrap();
    assert_eq!(again.arrival, Arrival::AlreadyInLog);
    assert!(again.batch.is_empty() && again.batch.expects.is_empty());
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

// ---------------------------------------------------------------------------------------------
// Vault's kinds and the starts
// ---------------------------------------------------------------------------------------------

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

// A forged act in a restored log must not be handed on as if its signature was verified.
#[test]
fn the_fold_frame_hands_on_the_parts_of_a_verified_act_only() {
    let (ks, k, chain, _) = rooted();
    let first = chain.first().clone();
    let (part, verdicts) = fold(&[first.clone()], None);
    assert!(verdicts.iter().all(|(_, r)| r.is_ok()), "{verdicts:?}");
    let genuine = signed(&ks, &k, chain.vault(), OTHER_KIND, &1u8, 2, vec![first.id()]);
    let mut forged = genuine.clone();
    forged.body.payload = vec![9];
    assert_eq!(fold_frame(&mut part.clone(), &forged).unwrap_err().word, words::BAD_SIGNATURE, "a forged act");
    assert!(fold_frame(&mut part.clone(), &genuine).is_ok(), "a verified act");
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

// ---------------------------------------------------------------------------------------------
// The checkpoint
// ---------------------------------------------------------------------------------------------

/// Old fix VA1: a checkpoint's quorum is met only by signatures of distinct roots its policy names (one root twice is
/// one, a key it does not name is none).
#[test]
fn a_checkpoints_quorum_is_met_by_distinct_eligible_roots_alone() {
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
    let image = b"the folded state".to_vec();
    let header = checkpoint::seal(vault, vec![acts[5].id()], covered, policy.clone(), image).header;
    let (stranger, _) = key(&mut ks);
    let by = |key: &KeyHandle| checkpoint::attest(&ks, key, &header).unwrap();
    let one = by(&roots[0].0);
    assert!(!policy.is_met(&header, std::slice::from_ref(&one)));
    // The same root twice is one root.
    assert!(!policy.is_met(&header, &[one.clone(), by(&roots[0].0)]));
    assert!(!policy.is_met(&header, &[one.clone(), by(&stranger)]));
    assert!(policy.is_met(&header, &[one, by(&roots[2].0)]));
}

/// The checkpoint a pairing pins (identity hub `#checkpoints`, finding F33): made from the history alone, so the same
/// history read in any order makes the same checkpoint, whose quorum its root's signature meets; a history with one
/// act fewer makes another, which has another id and which that signature does not cover.
#[test]
fn the_checkpoint_of_a_history_is_made_again_from_that_history_and_from_no_other() {
    let mut ks = Keystore::in_memory();
    let (root, public) = key(&mut ks);
    let policy = QuorumPolicy::owner_roots([public]);
    let (_, acts) = branches();
    let vault = acts[1].body.vault.unwrap();
    let held = checkpoint::of_history(vault, &acts, policy.clone());
    let mut reversed = acts.clone();
    reversed.reverse();
    assert_eq!(checkpoint::of_history(vault, &reversed, policy.clone()), held, "the same history, read in another order");
    assert_eq!(held.covered.len(), acts.len());
    assert!(!held.header.heads.is_empty() && held.header.heads.iter().all(|head| acts.iter().all(|act| !act.body.parents.contains(head))));
    let signed = [checkpoint::attest(&ks, &root, &held.header).unwrap()];
    assert!(policy.is_met(&held.header, &signed));
    let fewer = checkpoint::of_history(vault, &acts[..acts.len() - 1], policy.clone());
    assert_ne!(fewer.header.id(), held.header.id());
    assert!(!policy.is_met(&fewer.header, &signed));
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

// Another key's proof at the binding act must not pin this key's post-quantum keys for good.
#[test]
fn a_key_pins_its_own_keys_in_the_act_that_binds_it_by_its_own_proof_only() {
    let (mut ks, _, chain, _) = rooted();
    let (base, _) = fold(chain.acts(), None);
    let ((k, k_pub), (other, _)) = (key(&mut ks), key(&mut ks));
    let binding = ActId(Id::of(Purpose::new("test.own_pins"), &[b"the accept"]));
    let mut forged = base.clone();
    assert!(!part::pin_at_own_binding(&mut forged, &k_pub, &signer_pinned(&ks, &other, chain.vault()).unwrap(), binding), "another key's proof pins nothing");
    assert!(forged.pins_of(&k_pub).is_none());
    let mut own = base;
    assert!(part::pin_at_own_binding(&mut own, &k_pub, &signer_pinned(&ks, &k, chain.vault()).unwrap(), binding), "the key's own proof pins it");
    assert_eq!(own.pinned_by(&k_pub.id()), Some(binding));
    assert!(!part::pin_at_own_binding(&mut own, &k_pub, &signer_pinned(&ks, &k, chain.vault()).unwrap(), binding), "a pin is never made twice");
}

// Guards against a second first act overwriting the identity already held here.
#[test]
fn a_vault_that_has_its_first_act_refuses_a_second_first_act() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let a = start::start_a(&ks, &k, [1; 32], Moment(1)).unwrap();
    let b = start::start_a(&ks, &k, [2; 32], Moment(1)).unwrap();
    let mut m = Machine::new();
    m.apply(a.rooting_batch(&m.view()).unwrap());
    assert_eq!(log::identity(&m.view()).unwrap().vault, a.vault());
    assert_eq!(log::append(&m.view(), b.first()).unwrap_err().word, words::SECOND_FIRST_ACT);
}

// Guards against an unpinned machine taking in an act before it has any vault.
#[test]
fn a_vault_with_no_root_takes_nothing_in() {
    let m = Machine::new();
    assert_eq!(log::may_take_in(&m.view()).unwrap_err().word, words::NOT_ROOTED);
}

// Guards against a root handing on from a fork that never saw the act that made it root.
#[test]
fn an_act_of_the_root_counts_only_when_the_act_that_made_it_root_is_among_its_ancestors() {
    let mut ks = Keystore::in_memory();
    let (k, _) = key(&mut ks);
    let (l, lp) = key(&mut ks);
    let (_, np) = key(&mut ks);
    let chain = start::start_a(&ks, &k, [10; 32], Moment(1)).unwrap();
    let v = chain.vault();
    let f = chain.first().clone();
    let h1 = handed_on(&ks, &k, v, lp, 2, vec![f.id()]);
    let early = handed_on(&ks, &l, v, np, 1, vec![f.id()]);
    let ancestry = Ancestry::of(&[f.clone(), h1.clone(), early.clone()]);
    let handed = Handed { ancestry: &ancestry, kit_anchor: None };
    let mut part = VaultPart::made();
    for act in [chain.first(), &h1] {
        fold_frame(&mut part, act).unwrap();
        fold_act(&mut part, act, &handed).unwrap();
    }
    assert_eq!(part.root().unwrap().key, lp);
    assert_eq!(fold_act(&mut part, &early, &handed).unwrap_err().word, words::NOT_ON_ROOT_CHAIN);
    assert_eq!(part.root().unwrap().key, lp, "an act that counts for nothing changes nothing");
}
