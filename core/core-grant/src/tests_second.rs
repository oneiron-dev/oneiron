//! Tests of the second pass (`NOTES.md`, "Second pass"): our host's stand-in, a pack's own Grant,
//! the rows the fold does not hold, the role table, the judgement at an act's parents (GR-3, VA-11),
//! GR-8, and the pass of an ask (OP-1, OP-2, OP-4).

use super::*;
use crate::fold::*;
use crate::pass::{bind_pass, end_pass, make_pass, spend_pass};
use core_base::fingerprint::{Id, Purpose};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::keys::{binding_draft, enrol_key, set_recovery_root_keys};
use core_people::person::{first_person, part_from_rows as people_from_rows};
use core_people::start::root_hosted;
use core_people::{ActDraft, PeoplePart, PersonId, PersonKind, Rooting};
use core_base::register::Refusal;
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore, PublicKey};
use core_decls::setting::Value;
use core_rows::store::{Batch, Change, Stamp, View};
use core_store::{Store, WriteHandle};
use core_vault::{ActBody, ActId, Ancestry, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.grant_second");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn vault_place() -> Place {
    Place::whole_world(id("world"))
}
fn set(powers: &[Name]) -> BTreeSet<Name> {
    powers.iter().cloned().collect()
}
fn no_chain() -> ParentChain {
    ParentChain::default()
}
fn stamp() -> Stamp {
    Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id("machine a") }
}
fn apply(write: &mut WriteHandle, batch: Batch) {
    write.apply(Change::from_batch(batch, &stamp())).expect("the batch lands");
}
fn word_of(v: Verdict) -> Name {
    match v {
        Verdict::No(r) => r.word,
        Verdict::Yes(a) => panic!("expected a refusal, got a yes under {:?}", a.under),
    }
}
fn grant_of(act: &SignedAct) -> GrantId {
    GrantId::of(&[&act.id().0.to_stored()])
}

/// A log with branches: people with keys, Grant's part folded from signed acts that name their
/// parents, and Vault's ancestry of every act folded.
struct Log {
    ks: Keystore,
    people: PeoplePart,
    keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    part: GrantPart,
    table: Value,
    seq: u64,
    ancestry: Ancestry,
    root: ActId,
}

impl Log {
    /// The first name is the first person, Owner of the vault; every act builds on `root`.
    fn new(names: &[&'static str]) -> Log {
        let mut v = Log {
            ks: Keystore::in_memory(),
            people: PeoplePart::default(),
            keys: BTreeMap::new(),
            part: GrantPart::default(),
            table: default_role_table(),
            seq: 0,
            ancestry: Ancestry::new(),
            root: ActId(id("none yet")),
        };
        for n in names {
            v.admit(n, PersonKind::Human);
        }
        let first = v.person(names[0]);
        let act = v.sign(names[0], act_kinds::FIRST_GRANTS, payload(&FirstGrants { first_person: first, defaults: vec![], build_table: [7; 32] }), vec![]);
        v.fold(&act).expect("the first Grants fold");
        v.root = act.id();
        v
    }
    fn admit(&mut self, n: &'static str, kind: PersonKind) {
        let p = PersonId::of(&[n.as_bytes()]);
        let h = self.ks.generate();
        self.people.admit(p, kind);
        self.people.bind_key(p, self.ks.public(&h).expect("the key was just made"));
        self.keys.insert(n, (p, h));
    }
    fn person(&self, n: &str) -> PersonId {
        self.keys[n].0
    }
    fn holder(&self, n: &str) -> Holder {
        Holder::person(self.person(n))
    }
    fn sign(&mut self, by: &str, kind: Name, payload: Vec<u8>, parents: Vec<ActId>) -> SignedAct {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody { vault: None, kind, payload, signer: self.ks.public(&h).expect("a test key"), seq: self.seq, parents, at: Moment(10), actor: None };
        SignedAct::sign(body, &self.ks, &h).expect("a test key signs")
    }
    /// Folds with the act's own history: every act it was written after.
    fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        self.ancestry.add(act);
        let history = self.ancestry.ancestors(&act.id());
        fold_act(&mut self.part, act, &self.people, &self.table, &no_chain(), &history)
    }
    fn give(&mut self, by: &str, to: Holder, role: Option<Name>, powers: &[Name], parents: Vec<ActId>) -> SignedAct {
        let g = Give { holder: to, role, powers: set(powers), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        let act = self.sign(by, act_kinds::GIVE, payload(&g), parents);
        self.fold(&act).expect("the give folds");
        act
    }
    fn table(&self) -> Result<RoleTable, Refusal> {
        RoleTable::read(&self.table)
    }
    fn judge_now(&self, who: &Holder, power: &Name) -> Verdict {
        judge(who, power, &Reach::Vault, &self.part, &self.table, &self.people, &no_chain(), Moment(50))
    }
    fn judge_at(&self, who: &Holder, power: &Name, parents: &[ActId]) -> Verdict {
        let t = self.table();
        judge_at(who, power, &Reach::Vault, &self.part, t.as_ref(), &self.people, &no_chain(), Moment(50), parents, &self.ancestry)
    }
}

// --- Item 1: our host signs for the first Owner while no owner key exists ------------------------

const VAULT: &[u8] = b"hosted vault";

/// A vault of start B: our host's key roots it; the first person holds no key and is Owner by the
/// first Grants, which our host's key signed.
struct HostedVault {
    ks: Keystore,
    host: KeyHandle,
    host_key: PublicKey,
    rooting: Rooting,
    people: PeoplePart,
    part: GrantPart,
    table: Value,
    first: PersonId,
    seq: u64,
    /// Every act signed so far, one chain on one machine: each act names the one before it as its
    /// parent, and its history is its ancestors there, as the Gate's fold hands it.
    ancestry: Ancestry,
    tip: Vec<ActId>,
}

impl HostedVault {
    fn new() -> HostedVault {
        let mut ks = Keystore::in_memory();
        let host = ks.generate();
        let host_key = ks.public(&host).expect("the key was just made");
        let (store, mut write) = Store::open_in_memory();
        let first = PersonId::of(&[b"the one who signed up"]);
        apply(&mut write, first_person(first, PersonKind::Human, "the owner", vault_place()));
        let rows = people_from_rows(&store.snapshot());
        let rooting = Rooting::Hosted { host: host_key };
        let mut v = HostedVault { ks, host, host_key, rooting, people: PeoplePart::default(), part: GrantPart::default(), table: default_role_table(), first, seq: 0, ancestry: Ancestry::new(), tip: Vec::new() };
        for d in root_hosted(&rows).expect("start B's admissions") {
            let act = v.sign_draft(&host, d);
            let h = v.people_handed();
            core_people::fold_act(&mut v.people, &act, &h).expect("the admission folds");
        }
        let grants = payload(&FirstGrants { first_person: first, defaults: vec![], build_table: [3; 32] });
        let act = v.sign_draft(&host, ActDraft { kind: act_kinds::FIRST_GRANTS, payload: grants });
        v.fold_handed(&act).expect("the first Grants fold");
        v
    }
    fn people_handed(&self) -> core_people::Handed {
        core_people::Handed { person_is_owner: true, ..core_people::Handed::new(self.rooting, Moment(0)) }
    }
    fn sign_draft(&mut self, h: &KeyHandle, d: ActDraft) -> SignedAct {
        self.seq += 1;
        let signer = self.ks.public(h).expect("a test key");
        let act = SignedAct::sign(d.body(Some(VaultId::of(&[VAULT])), signer, self.seq, self.tip.clone(), Moment(10)), &self.ks, h).expect("a test key signs");
        self.ancestry.add(&act);
        self.tip = vec![act.id()];
        act
    }
    fn handed<'a>(&'a self, history: &'a BTreeSet<ActId>, chain: &'a ParentChain) -> Handed<'a> {
        Handed { people: &self.people, role_table: &self.table, chain, history, rooting: self.rooting }
    }
    fn fold_handed(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        let (history, chain) = (self.ancestry.ancestors(&act.id()), no_chain());
        let mut part = self.part.clone();
        let handed = Handed { people: &self.people, role_table: &self.table, chain: &chain, history: &history, rooting: self.rooting };
        fold_act_handed(&mut part, act, &handed)?;
        self.part = part;
        Ok(())
    }
    fn give_act(&mut self, by: &KeyHandle, to: Holder, powers: &[Name]) -> SignedAct {
        let g = Give { holder: to, role: None, powers: set(powers), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        self.sign_draft(by, ActDraft::of(act_kinds::GIVE, &g))
    }
    /// The owner's first key on our host: our host enrols it, the key binds itself and sets the
    /// recovery root.
    fn first_owner_key(&mut self) -> KeyHandle {
        let device = self.ks.generate();
        let recovery = self.ks.generate();
        let (dk, rk) = (self.ks.public(&device).expect("a key"), self.ks.public(&recovery).expect("a key"));
        let vault = Some(VaultId::of(&[VAULT]));
        let poss = self.ks.sign(&device, PURPOSE_KEY_POSSESSION, &possession_message(vault, self.first, dk, KeyClass::Device)).expect("signs");
        let rposs = self.ks.sign(&recovery, PURPOSE_KEY_POSSESSION, &possession_message(vault, self.first, rk, KeyClass::RecoveryRoot)).expect("signs");
        let kit = self.ks.generate();
        let kit = self.ks.public(&kit);
        let enrol = enrol_key(&self.people, self.first, dk, KeyClass::Device, Some(poss))
            .expect("the enrolment");
        let root = set_recovery_root_keys(&self.people, self.first, rk, kit, Some(rposs))
            .expect("the recovery root");
        let bind = binding_draft(self.first, dk);
        let host = self.host;
        for (by, d) in [(host, enrol), (device, bind), (device, root)] {
            let act = self.sign_draft(&by, d);
            let h = self.people_handed();
            core_people::fold_act(&mut self.people, &act, &h).expect("the owner key's act folds");
        }
        device
    }
}

// Guards against a stranger key counting as the first Owner's on a hosted vault.
#[test]
fn only_our_host_key_stands_for_the_first_owner_while_no_owner_key_exists() {
    let mut v = HostedVault::new();
    assert_eq!(person_signing(&v.part, &v.people, &v.rooting, &v.host_key), Ok(v.first));
    let stranger = v.ks.generate();
    let give = v.give_act(&stranger, Holder::machine(id("machine b")), &[powers::READ]);
    assert_eq!(v.fold_handed(&give).unwrap_err().word, words::SIGNER_UNKNOWN);
}

// --- Item 2: a pack's own Grant, and the take-back of a holder ------------------------------------

// --- Item 3: rows the part no longer holds, and what travels --------------------------------------

// --- Item 4: the role table and the powers Grant knows --------------------------------------------

#[test]
fn the_role_table_names_the_powers_the_cores_verbs_declare() {
    use powers::*;
    let all = crate::powers();
    let unique: BTreeSet<Name> = all.iter().cloned().collect();
    assert_eq!(unique.len(), all.len(), "each power once");
    assert!(CORE.iter().chain(OF_VERBS).all(|p| unique.contains(p)));
    let t = RoleTable::read(&default_role_table()).expect("the default table reads");
    let of = |r: &Name| t.powers_of(r).expect("a preset").clone();
    assert_eq!(of(&roles::OWNER), unique, "the Owner's row shows every power Grant knows");
    let others = [roles::DEPUTY, roles::ADMIN, roles::STEWARD, roles::MEMBER, roles::DELEGATE, roles::GUEST];
    let owner_only_presets = [powers::READ_RUN_EVIDENCE];
    for p in &owner_only_presets {
        assert!(unique.contains(p), "{p} is not in crate::powers()");
        assert!(
            others.iter().all(|r| !of(r).contains(p)),
            "{p} is held by a preset below the Owner",
        );
    }
    for p in all.iter().filter(|p| !owner_only_presets.contains(p)) {
        assert!(
            others.iter().any(|r| of(r).contains(p)),
            "{p} is held by no role but the Owner",
        );
    }
    for r in [roles::DEPUTY, roles::ADMIN, roles::MEMBER] {
        assert!(of(&r).contains(&START_PROJECT), "{r} starts a project");
    }
    for r in [roles::STEWARD, roles::DELEGATE, roles::GUEST] {
        assert!(!of(&r).contains(&START_PROJECT), "{r} does not start a project");
    }
    for r in [roles::DEPUTY, roles::ADMIN, roles::STEWARD, roles::MEMBER, roles::DELEGATE] {
        let row = of(&r);
        for p in [GIVE_OWN_DATA, ANSWER, WRITE_MODE_ROW].iter().chain(OWN_KEYS) {
            assert!(row.contains(p), "{r} holds {p} over itself");
        }
    }
    assert_eq!(of(&roles::GUEST), set(&[READ]), "a Guest is no person of the roster: read only");
    assert!(of(&roles::DELEGATE).contains(&ARCHIVE), "reversible work: a Delegate goes");
    assert!(of(&roles::DEPUTY).is_superset(&of(&roles::ADMIN)));
    // A Member now starts a project and still gives nothing.
    let mut v = Log::new(&["alice", "bob"]);
    let (root, bob) = (v.root, v.holder("bob"));
    v.give("alice", bob, Some(roles::MEMBER), &[], vec![root]);
    assert!(v.judge_now(&bob, &START_PROJECT).is_yes());
    assert_eq!(word_of(v.judge_now(&bob, &GIVE)), words::MISSING_POWER);
}

// --- Item 5: the judgement at the act's parents (GR-3, VA-11) ------------------------------------

#[test]
fn gr_3_a_use_made_without_knowing_of_a_take_back_does_not_count_once_the_two_meet() {
    let mut v = Log::new(&["alice", "bob"]);
    let root = v.root;
    let bob = v.holder("bob");
    let give = v.give("alice", bob, Some(roles::ADMIN), &[], vec![root]);
    let gid = grant_of(&give);
    // Two branches after the give: alice takes it back; bob, not knowing, uses it.
    let use_parents = [give.id()];
    assert!(v.judge_at(&bob, &powers::INVITE, &use_parents).is_yes(), "before the two meet the use counts");
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: gid }), vec![give.id()]);
    v.fold(&take).unwrap();
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &use_parents)), words::MISSING_POWER, "once they meet it does not");
    assert_eq!(v.part.standing_acts(&gid), (Some(give.id()), Some(take.id())));
    assert!(!v.part.stood_at(&gid, &use_parents, &v.ancestry));
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &[take.id()])), words::MISSING_POWER);
}

// --- Item 6: GR-8 ----------------------------------------------------------------------------------

// --- Item 7: the pass of an ask: "used once" is one fact (OP-1, OP-2, OP-4) -----------------------

/// The live pass that carries the go of `ask`: its id is the ask's ([`pass_of_ask`]).
fn pass_for(ask: Id, holder: Holder, power: Name, effect: Id) -> Pass {
    let machine = id("machine a");
    Pass::make(pass_of_ask(ask), holder, power, Reach::Vault, effect, machine, None, None).unwrap()
}

/// The pass of `ask` as its row holds it.
fn row_of_pass(store: &Store, ask: Id) -> Pass {
    rows::part_from_rows(&store.snapshot()).0.pass_of_ask(ask).cloned().expect("the pass has a row")
}

#[test]
fn op_2_a_closed_ask_ends_its_live_pass_and_an_ended_pass_never_lives_again() {
    let (store, mut write) = Store::open_in_memory();
    let (ask, other, a) = (id("ask 2"), id("ask 3"), id("machine a"));
    let bob = Holder::person(PersonId::of(&[b"bob"]));
    let pass = pass_for(ask, bob, powers::WORK, id("effect"));
    assert_eq!(pass.end(PassEndReason::AskClosed { ask: other }, Moment(5)).unwrap_err().word, words::PASS_OF_ANOTHER_ASK);
    apply(&mut write, make_pass(&store.snapshot(), &pass, &vault_place()).unwrap());
    let closed = PassEndReason::AskClosed { ask };
    apply(&mut write, end_pass(&store.snapshot(), pass.id, closed, Moment(5)).unwrap());
    assert_eq!(row_of_pass(&store, ask).state, PassState::Ended);
    let view = store.snapshot();
    let spent = spend_pass(&view, pass.id, id("act"), a).unwrap_err();
    let bound = bind_pass(&view, pass.id, id("act"), a).unwrap_err();
    assert_eq!((spent.word, bound.word), (words::PASS_NOT_LIVE, words::PASS_NOT_LIVE));
}

#[test]
fn op_4_the_pass_of_an_ask_folded_from_signed_acts_is_bound_before_and_spent_after() {
    let mut v = Log::new(&["alice", "bob"]);
    let root = v.root;
    let bob = v.holder("bob");
    v.give("alice", bob, Some(roles::MEMBER), &[], vec![root]);
    let ask = id("an ask of bob's");
    let a = id("machine a");
    let make = PassMakeForAsk {
        ask,
        make: PassMake { holder: bob, power: powers::VAULT_DELETE, reach: Reach::Vault, effect: id("effect"), machine: a, ends: None, fork: None },
    };
    let by_member = v.sign("bob", act_kinds::PASS_MAKE_FOR_ASK, payload(&make), vec![root]);
    assert_eq!(v.fold(&by_member).unwrap_err().word, words::MISSING_POWER, "made only on a holder's yes");
    let made = v.sign("alice", act_kinds::PASS_MAKE_FOR_ASK, payload(&make), vec![root]);
    v.fold(&made).unwrap();
    assert_eq!(place_of_act(&act_kinds::PASS_MAKE_FOR_ASK, &payload(&make)), Some(Reach::Vault));
    assert_eq!(v.part.pass_of_ask(ask).map(|p| p.state), Some(PassState::Live));
    let twice = v.sign("alice", act_kinds::PASS_MAKE_FOR_ASK, payload(&make), vec![made.id()]);
    assert_eq!(v.fold(&twice).unwrap_err().word, words::PASS_EXISTS, "one pass per ask");
    let bind = v.sign("alice", act_kinds::PASS_BIND, payload(&PassUse::for_ask(ask, id("act 1"), a)), vec![made.id()]);
    v.fold(&bind).unwrap();
    let close = v.sign("alice", act_kinds::PASS_END, payload(&PassEnd { pass: pass_of_ask(ask), reason: PassEndReason::AskClosed { ask } }), vec![bind.id()]);
    assert_eq!(v.fold(&close).unwrap_err().word, words::PASS_BOUND, "a bound go is not withdrawn: the effect may have left");
    let spend = v.sign("alice", act_kinds::PASS_SPEND, payload(&PassUse::for_ask(ask, id("act 1"), a)), vec![bind.id()]);
    v.fold(&spend).unwrap();
    assert_eq!(v.part.pass_of_ask(ask).map(|p| p.state), Some(PassState::Spent));
    // On one machine a pass of an ask moves by its row moves only.
    let on_one = rows::apply_on_one_machine(
        &Store::open_in_memory().0.snapshot(),
        &v.part,
        Some(v.person("alice")),
        &act_kinds::PASS_MAKE_FOR_ASK,
        &payload(&make),
        id("receipt"),
        Moment(3),
        &v.people,
        &v.table,
        &no_chain(),
        &vault_place(),
    );
    assert_eq!(on_one.unwrap_err().word, words::PASS_MOVES_BY_ROWS);
}

#[path = "tests_ends.rs"]
mod ends;

#[path = "tests_cards.rs"]
mod cards;
#[cfg(test)]
#[path = "tests_order.rs"]
mod tests_order;
#[cfg(test)]
#[path = "tests_lowering.rs"]
mod tests_lowering;
#[cfg(test)]
#[path = "tests_refold.rs"]
mod tests_refold;
#[cfg(test)]
#[path = "tests_old_fixes.rs"]
mod tests_old_fixes;
#[cfg(test)]
#[path = "tests_moment.rs"]
mod tests_moment;

#[cfg(test)]
#[path = "tests_rule.rs"]
mod tests_rule;

#[cfg(test)]
#[path = "tests_replay.rs"]
mod tests_replay;

#[cfg(test)]
#[path = "tests_access.rs"]
mod tests_access;

#[cfg(test)]
#[path = "tests_last_owner.rs"]
mod tests_last_owner;

#[cfg(test)]
#[path = "tests_put_out.rs"]
mod tests_put_out;

#[cfg(test)]
#[path = "tests_forms.rs"]
mod tests_forms;

#[cfg(test)]
#[path = "tests_sign_in.rs"]
mod tests_sign_in;
