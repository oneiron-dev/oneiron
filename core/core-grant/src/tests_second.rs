//! Tests of the second pass (`NOTES.md`, "Second pass"): our host's stand-in, a pack's own Grant,
//! the rows the fold does not hold, the role table, the judgement at an act's parents (GR-3, VA-11),
//! GR-8, and the pass of an ask (OP-1, OP-2, OP-4).

use super::*;
use crate::fold::*;
use crate::pass::{bind_pass_for_ask, end_pass_for_ask, make_pass, pass_row_of_ask, spend_pass_for_ask};
use core_base::fingerprint::{Id, Purpose};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::person::{first_person, part_from_rows as people_from_rows};
use core_people::start::{first_owner_key_hosted, root_hosted};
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
    /// recovery root (People's `first_owner_key_hosted`).
    fn first_owner_key(&mut self) -> KeyHandle {
        let device = self.ks.generate();
        let recovery = self.ks.generate();
        let (dk, rk) = (self.ks.public(&device).expect("a key"), self.ks.public(&recovery).expect("a key"));
        let vault = Some(VaultId::of(&[VAULT]));
        let poss = self.ks.sign(&device, PURPOSE_KEY_POSSESSION, &possession_message(vault, self.first, dk, KeyClass::Device)).expect("signs");
        let rposs = self.ks.sign(&recovery, PURPOSE_KEY_POSSESSION, &possession_message(vault, self.first, rk, KeyClass::RecoveryRoot)).expect("signs");
        let f = first_owner_key_hosted(&self.people, self.first, dk, poss, rk, rposs).expect("the first owner key's acts");
        let host = self.host;
        for (by, d) in [(host, f.enrol), (device, f.bind), (device, f.recovery_root)] {
            let act = self.sign_draft(&by, d);
            let h = self.people_handed();
            core_people::fold_act(&mut self.people, &act, &h).expect("the owner key's act folds");
        }
        device
    }
}

#[test]
fn a_give_signed_by_our_host_counts_for_the_first_owner_while_no_owner_key_exists() {
    let mut v = HostedVault::new();
    assert!(!v.people.owner_key_required(), "start B: the first person holds no key");
    assert!(is_owner(v.first, &v.part, &v.people));
    let machine_b = Holder::machine(id("machine b"));
    let hold = Name::new("machine.hold");
    let host = v.host;
    let give = v.give_act(&host, machine_b, std::slice::from_ref(&hold));

    // The first pass's fold, which is not handed how the vault is rooted, still refuses it.
    let before = v.part.clone();
    let mut part = v.part.clone();
    let r = fold_act(&mut part, &give, &v.people, &v.table, &no_chain(), &BTreeSet::new());
    assert_eq!(r.unwrap_err().word, words::SIGNER_UNKNOWN);
    assert_eq!(part, before, "a refused act leaves the part unchanged");

    // The behaviour that changed: handed the hosted root, the give counts, as the first person's.
    assert_eq!(person_signing(&v.part, &v.people, &v.rooting, &v.host_key), Ok(v.first));
    v.fold_handed(&give).expect("our host's give counts for the first Owner");
    let g = v.part.standing_of(&machine_b)[0].clone();
    assert_eq!(g.giver, Giver::Person(v.first), "our host never gives as itself");
    assert_eq!(chain_to_owner(&v.part, g.id).unwrap().len(), 2, "the give traces to the first Owner's Grant (GR-10)");
    assert!(judge(&machine_b, &hold, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(50)).is_yes());

    // Only our host's key, and only as the first person: GR-4 holds for it too.
    let first = Holder::person(v.first);
    let to_itself = v.give_act(&host, first, &[powers::WORK]);
    assert_eq!(v.fold_handed(&to_itself).unwrap_err().word, words::OWN_WIDENING);
    let stranger = v.ks.generate();
    let by_stranger = v.give_act(&stranger, machine_b, &[powers::READ]);
    assert_eq!(v.fold_handed(&by_stranger).unwrap_err().word, words::SIGNER_UNKNOWN);
}

#[test]
fn a_give_signed_by_our_host_is_refused_once_an_owner_key_exists() {
    let mut v = HostedVault::new();
    let device = v.first_owner_key();
    assert!(v.people.owner_key_required(), "the owner's first key binds the ratchet (DEC-0005 #last-owner-key)");
    let machine_b = Holder::machine(id("machine b"));
    let host = v.host;
    let by_host = v.give_act(&host, machine_b, &[powers::READ]);
    let before = v.part.clone();
    assert_eq!(v.fold_handed(&by_host).unwrap_err().word, words::OWNER_KEY_REQUIRED);
    assert_eq!(v.part, before);
    // The same give signed by the owner's own key counts.
    let by_owner = v.give_act(&device, machine_b, &[powers::READ]);
    v.fold_handed(&by_owner).expect("the owner's key signs the give");
    assert_eq!(v.part.standing_of(&machine_b)[0].giver, Giver::Person(v.first));
}

/// GR19 (old-fix property of brief 11): our host's key confers no Owner power by itself.
#[test]
fn our_host_stands_for_nobody_when_the_first_person_is_no_owner() {
    // Before the first Grants, the first person is no Owner yet: our host's word stands for nobody.
    let mut v = HostedVault::new();
    v.part = GrantPart::default();
    let host = v.host;
    let give = v.give_act(&host, Holder::machine(id("m")), &[powers::READ]);
    assert_eq!(v.fold_handed(&give).unwrap_err().word, words::HOST_STANDS_FOR_NOBODY);
    // On a vault our own key roots for the owner (start A), our host's stand-in never applies.
    let (history, chain) = (BTreeSet::new(), no_chain());
    let self_hosted = Handed { rooting: Rooting::SelfHosted { root: v.host_key }, ..v.handed(&history, &chain) };
    let mut part = v.part.clone();
    assert_eq!(fold_act_handed(&mut part, &give, &self_hosted).unwrap_err().word, words::SIGNER_UNKNOWN);
}

// --- Item 2: a pack's own Grant, and the take-back of a holder ------------------------------------

#[test]
fn a_packs_own_grant_is_given_from_what_it_asks_and_taken_back_when_it_is_removed() {
    let mut v = Log::new(&["alice", "bob"]);
    let root = v.root;
    let bob = v.holder("bob");
    let admin = v.give("alice", bob, Some(roles::ADMIN), &[], vec![root]);
    let pack_id = id("the mail pack");
    let pack = Holder::pack(pack_id);
    assert!(pack_give(pack_id, &BTreeSet::new(), Reach::Vault).is_none(), "a pack that asks nothing gets no Grant");
    let draft = pack_give_draft(pack_id, &set(&[powers::WORK]), Reach::Vault).expect("a draft");
    assert_eq!(draft.kind, act_kinds::GIVE);

    // Judged like any give: an Admin who lacks one of the asked powers gives the pack nothing.
    let asked = set(&[powers::WORK, powers::VAULT_DELETE]);
    let g = pack_give(pack_id, &asked, Reach::Vault).expect("a give");
    // The request is written after the Admin's give: at its parents Bob is an Admin, who holds the
    // one asked power and the power to give, and lacks the other.
    let by_admin = v.sign("bob", act_kinds::GIVE, payload(&g), vec![admin.id()]);
    let held = |power: &Name| v.judge_at(&bob, power, &by_admin.body.parents);
    assert!(held(&powers::WORK).is_yes() && held(&powers::GIVE).is_yes(), "the Admin holds what it could give");
    assert_eq!(word_of(held(&powers::VAULT_DELETE)), words::MISSING_POWER);
    assert_eq!(v.fold(&by_admin).unwrap_err().word, words::GIVER_LACKS_POWER);
    assert!(grants_of_holder(&v.part, &pack).is_empty());

    // The Owner installs it: the pack holds what it asked for, and nothing else.
    let by_owner = v.sign("alice", act_kinds::GIVE, payload(&g), vec![root]);
    v.fold(&by_owner).expect("the Owner gives the pack its Grant");
    assert!(v.judge_now(&pack, &powers::WORK).is_yes());
    assert_eq!(word_of(v.judge_now(&pack, &powers::INVITE)), words::MISSING_POWER);
    assert_eq!(grants_of_holder(&v.part, &pack), vec![grant_of(&by_owner)]);

    // Removed: the take-backs of every standing Grant of the pack, signed by the remover.
    let drafts = take_back_drafts(&v.part, &pack);
    assert_eq!(drafts.len(), 1);
    for d in drafts {
        assert_eq!(d.kind, act_kinds::TAKE_BACK);
        let act = v.sign("alice", d.kind, d.payload, vec![by_owner.id()]);
        v.fold(&act).expect("the take-back folds");
    }
    assert_eq!(word_of(v.judge_now(&pack, &powers::WORK)), words::MISSING_POWER);
    assert!(grants_of_holder(&v.part, &pack).is_empty() && take_back_drafts(&v.part, &pack).is_empty());
}

// --- Item 3: rows the part no longer holds, and what travels --------------------------------------

#[test]
fn the_rewrite_with_deletes_removes_the_grant_rows_the_fold_does_not_hold() {
    // The first commit of one machine wrote its rows; then a rooting made the part from the log.
    let (store, mut write) = Store::open_in_memory();
    let v = Log::new(&["alice", "bob"]);
    let (_, first) = rows::first_commit(v.person("alice"), vec![], [1; 32], &vault_place(), id("first commit"), &v.people).unwrap();
    apply(&mut write, first);
    let pass = Pass::make_for_ask(id("an ask"), v.holder("bob"), powers::WORK, Reach::Vault, id("effect"), id("machine a"), None, None).unwrap();
    apply(&mut write, make_pass(&store.snapshot(), &pass, &vault_place()).unwrap());

    // The first pass's rewrite keeps the first commit's Owner row beside the fold's own.
    let kept = rows::rewrite_rows(&store.snapshot(), &v.part, &vault_place());
    apply(&mut write, kept);
    assert_eq!(store.snapshot().scan(&rows::TABLE_GRANT, b"").len(), 2, "a stale Owner row stays");

    let both = rows::rewrite_rows_with_deletes(&store.snapshot(), &v.part, &vault_place());
    apply(&mut write, both);
    let left = rows::part_from_rows(&store.snapshot()).0;
    let ids = |p: &GrantPart| p.all().map(|(g, _)| g.id).collect::<BTreeSet<_>>();
    assert_eq!(ids(&left), ids(&v.part), "the rows are exactly the fold's");
    assert!(pass_row_of_ask(&store.snapshot(), id("an ask")).is_some(), "a pass row travels and is not deleted");
    assert!(rows::rewrite_rows_with_deletes(&store.snapshot(), &v.part, &vault_place()).is_empty(), "nothing more to write");
}

#[test]
fn the_rows_of_grant_grant_stay_on_one_machine_and_passes_travel() {
    let k = kinds();
    let grant = k.iter().find(|d| d.table == rows::TABLE_GRANT).expect("grant.grant");
    assert_eq!(grant.travel, core_rows::store::Travel::StaysOnOneMachine { reason: GRANT_ROWS_STAY.to_string() });
    let nonce = k.iter().find(|d| d.table == crate::replay::TABLE_NONCE).expect("grant.nonce");
    assert_eq!(nonce.travel, core_rows::store::Travel::StaysOnOneMachine { reason: crate::replay::NONCE_ROWS_STAY.to_string() }, "a nonce is spent on the admitting machine");
    assert!(k.iter().filter(|d| d.table != rows::TABLE_GRANT && d.table != crate::replay::TABLE_NONCE).all(|d| d.travels()));
    assert!(k.iter().all(|d| d.over_live == core_rows::store::OverLive::Live), "a restore never rolls back live authority");
}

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
fn va_11_a_give_counts_only_for_the_acts_that_know_of_it() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let root = v.root;
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    // Branch one: alice makes bob an Admin. Branch two, concurrent: an act of bob that did not know.
    let give = v.give("alice", bob, Some(roles::ADMIN), &[], vec![root]);
    let gid = grant_of(&give);
    let blind = [root];
    assert!(v.judge_now(&bob, &powers::INVITE).is_yes(), "the state folded so far counts the give");
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &blind)), words::MISSING_POWER, "at its parents it does not");
    assert!(v.judge_at(&bob, &powers::INVITE, &[give.id()]).is_yes());
    assert_eq!(v.part.standing_acts(&gid), (Some(give.id()), None));
    assert!(!v.part.stood_at(&gid, &blind, &v.ancestry) && v.part.stood_at(&gid, &[give.id()], &v.ancestry));
    // An Owner made concurrently is no Owner for an act that did not know of it.
    v.give("alice", carol, Some(roles::OWNER), &[], vec![root]);
    assert!(v.judge_now(&carol, &powers::VAULT_DELETE).is_yes());
    assert_eq!(word_of(v.judge_at(&carol, &powers::VAULT_DELETE, &blind)), words::MISSING_POWER);
    // The first Owner's Grant stood for every act after the first.
    assert!(v.judge_at(&v.holder("alice"), &powers::VAULT_DELETE, &blind).is_yes());
}

#[test]
fn va_11_a_widening_counts_only_for_the_acts_that_know_of_it_and_a_narrowing_for_all() {
    let mut v = Log::new(&["alice", "bob"]);
    let root = v.root;
    let bob = v.holder("bob");
    let member = v.give("alice", bob, Some(roles::MEMBER), &[], vec![root]);
    let g = grant_of(&member);
    let wider = Give { holder: bob, role: Some(roles::ADMIN), powers: BTreeSet::new(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: Some(g) };
    let widen = v.sign("alice", act_kinds::GIVE, payload(&wider), vec![member.id()]);
    v.fold(&widen).unwrap();
    let blind = [member.id()];
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &blind)), words::MISSING_POWER, "the widening is not known");
    assert!(v.judge_at(&bob, &powers::WORK, &blind).is_yes(), "the Grant before the widening still counts");
    assert!(v.judge_at(&bob, &powers::INVITE, &[widen.id()]).is_yes());
    // A narrowing on a third branch removes the power for every act, known or not.
    let n = Narrow { grant: g, at: Reach::Vault, removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&n), vec![member.id()]);
    v.fold(&narrow).unwrap();
    assert_eq!(word_of(v.judge_at(&bob, &powers::WORK, &blind)), words::MISSING_POWER);
    assert_eq!(word_of(v.judge_at(&bob, &powers::WORK, &[widen.id()])), words::MISSING_POWER);
}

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

#[test]
fn gr_8_an_agents_grant_counts_on_a_machine_only_where_that_machine_is_named_for_it() {
    let mut v = Log::new(&["alice", "bob"]);
    v.admit("scout", PersonKind::Agent);
    let root = v.root;
    let (scout, bob) = (v.holder("scout"), v.holder("bob"));
    v.give("alice", scout, Some(roles::MEMBER), &[], vec![root]);
    v.give("alice", bob, Some(roles::MEMBER), &[], vec![root]);
    let t = v.table();
    let on = |who: &Holder, power: &Name, reach: AgentReach| {
        judge_on_machine(who, power, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50), reach)
    };
    assert!(on(&scout, &powers::WORK, AgentReach::Acts).is_yes(), "named for the agent: its Grant counts");
    assert_eq!(word_of(on(&scout, &powers::WORK, AgentReach::Proposes)), words::MACHINE_NOT_NAMED, "not named: it proposes");
    assert_eq!(word_of(on(&scout, &powers::INVITE, AgentReach::Proposes)), words::MISSING_POWER, "a missing power stays missing");
    assert!(on(&bob, &powers::WORK, AgentReach::Proposes).is_yes(), "a human is no agent: GR-8 does not apply");
}

// --- Item 7: the pass of an ask: "used once" is one fact (OP-1, OP-2, OP-4) -----------------------

#[test]
fn op_1_an_asks_go_is_carried_by_one_pass_bound_and_spent_by_the_asks_id() {
    let (store, mut write) = Store::open_in_memory();
    let (ask, a) = (id("the ask"), id("machine a"));
    let bob = Holder::person(PersonId::of(&[b"bob"]));
    let pass = Pass::make_for_ask(ask, bob, powers::VAULT_DELETE, Reach::Vault, id("effect"), a, None, Some(id("fork"))).unwrap();
    assert!(pass.carries(ask) && pass.id == pass_of_ask(ask));
    apply(&mut write, make_pass(&store.snapshot(), &pass, &vault_place()).unwrap());
    // A second pass for the same ask, even for another effect, is refused: one go per ask.
    let again = Pass::make_for_ask(ask, bob, powers::VAULT_DELETE, Reach::Vault, id("another effect"), a, None, None).unwrap();
    assert_eq!(make_pass(&store.snapshot(), &again, &vault_place()).unwrap_err().word, words::PASS_EXISTS);
    // The Gate holds only the ask's id; the bind and the spend take it.
    apply(&mut write, bind_pass_for_ask(&store.snapshot(), ask, id("act 1"), a).unwrap());
    let bound = pass_row_of_ask(&store.snapshot(), ask).unwrap();
    assert_eq!((bound.state, bound.bound_to), (PassState::Bound, Some(id("act 1"))));
    assert_eq!(spend_pass_for_ask(&store.snapshot(), ask, id("act 2"), a).unwrap_err().word, words::PASS_BOUND_ELSEWHERE);
    let view = store.snapshot();
    let first = spend_pass_for_ask(&view, ask, id("act 1"), a).unwrap();
    let second = spend_pass_for_ask(&view, ask, id("act 1"), a).unwrap();
    apply(&mut write, first);
    assert!(write.apply(Change::from_batch(second, &stamp())).is_err(), "two spends from one moment: the second is stale");
    assert_eq!(pass_row_of_ask(&store.snapshot(), ask).unwrap().state, PassState::Spent);
}

#[test]
fn op_2_a_closed_ask_ends_its_live_pass_and_an_ended_pass_never_lives_again() {
    let (store, mut write) = Store::open_in_memory();
    let (ask, other, a) = (id("ask 2"), id("ask 3"), id("machine a"));
    let bob = Holder::person(PersonId::of(&[b"bob"]));
    let pass = Pass::make_for_ask(ask, bob, powers::WORK, Reach::Vault, id("effect"), a, None, None).unwrap();
    assert_eq!(pass.end(PassEndReason::AskClosed { ask: other }, Moment(5)).unwrap_err().word, words::PASS_OF_ANOTHER_ASK);
    apply(&mut write, make_pass(&store.snapshot(), &pass, &vault_place()).unwrap());
    apply(&mut write, end_pass_for_ask(&store.snapshot(), ask, Moment(5)).unwrap());
    assert_eq!(pass_row_of_ask(&store.snapshot(), ask).unwrap().state, PassState::Ended);
    assert_eq!(spend_pass_for_ask(&store.snapshot(), ask, id("act"), a).unwrap_err().word, words::PASS_NOT_LIVE);
    assert_eq!(bind_pass_for_ask(&store.snapshot(), ask, id("act"), a).unwrap_err().word, words::PASS_NOT_LIVE);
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

#[test]
fn the_second_pass_words_and_act_kinds_are_declared_once_under_grant() {
    let owner = Name::new("grant");
    let mut b = core_base::register::RegisterBuilder::new("name");
    for n in ACT_KINDS.iter().chain(words().iter()) {
        assert!(n.is_under(&owner), "{n} is not under grant");
        b.declare(&owner, n.clone(), ()).expect("declared once");
    }
    assert!(ACT_KINDS.contains(&act_kinds::PASS_MAKE_FOR_ASK));
    for w in [words::OWNER_KEY_REQUIRED, words::HOST_STANDS_FOR_NOBODY, words::MACHINE_NOT_NAMED, words::PASS_OF_ANOTHER_ASK] {
        assert!(words().contains(&w));
    }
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
#[path = "tests_work.rs"]
mod tests_work;

#[cfg(test)]
#[path = "tests_replay.rs"]
mod tests_replay;

#[cfg(test)]
#[path = "tests_share.rs"]
mod tests_share;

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
