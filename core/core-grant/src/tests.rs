use super::*;
use crate::fold::*;
use crate::pass::{bind_pass, end_pass, make_pass, spend_pass};
use core_base::fingerprint::{Id, Purpose};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_base::register::{Refusal, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place};
use core_scope::ParentChain;
use core_secret::{KeyHandle, Keystore};
use core_decls::setting::Value;
use core_rows::store::{Change, Stamp, words as store_words};
use core_store::Store;
use core_vault::{ActId, Ancestry, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.grant");
pub(crate) fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn world() -> Id {
    id("world")
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(world()) }
}
pub(crate) fn set(powers: &[Name]) -> BTreeSet<Name> {
    powers.iter().cloned().collect()
}
pub(crate) fn no_chain() -> ParentChain {
    ParentChain::default()
}

/// A real key and a signed first grant for each scenario. Linear folds get
/// all prior acts. Branch tests supply the signed parents explicitly.
pub(crate) struct Vault {
    pub(crate) ks: Keystore,
    pub(crate) people: PeoplePart,
    pub(crate) keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    pub(crate) part: GrantPart,
    pub(crate) table: Value,
    pub(crate) seq: u64,
    pub(crate) history: BTreeSet<ActId>,
    pub(crate) ancestry: Ancestry,
    pub(crate) first: SignedAct,
    pub(crate) owner_grant: GrantId,
}

impl Vault {
    pub(crate) fn new(names: &[&'static str]) -> Self {
        Self::with_agents(names, &[])
    }

    pub(crate) fn with_agents(humans: &[&'static str], agents: &[&'static str]) -> Self {
        let mut v = Self::unbound(humans, agents);
        for (person, key) in v.keys.values() {
            v.people.bind_key(*person, v.ks.public(key).unwrap());
        }
        fold_act(&mut v.part, &v.first, &v.people, &v.table, &no_chain(), &BTreeSet::new()).unwrap();
        v
    }

    // The proved carrier takes an explicit signer from People even when no keys are bound here.
    pub(crate) fn unbound(humans: &[&'static str], agents: &[&'static str]) -> Self {
        let mut ks = Keystore::in_memory();
        let mut people = PeoplePart::default();
        let mut keys = BTreeMap::new();
        for (names, kind) in [(humans, PersonKind::Human), (agents, PersonKind::Agent)] {
            for &name in names {
                let person = PersonId::of(&[name.as_bytes()]);
                let key = ks.generate();
                people.admit(person, kind);
                keys.insert(name, (person, key));
            }
        }
        let (first_person, key) = keys[humans[0]];
        let first = FirstGrants::of_build(first_person, vec![]);
        let draft = core_people::ActDraft::of(act_kinds::FIRST_GRANTS, &first);
        let body = draft.body(None, ks.public(&key).unwrap(), 1, vec![], Moment(1));
        let first = SignedAct::sign(body, &ks, &key).unwrap();
        let mut ancestry = Ancestry::new();
        ancestry.add(&first);
        let table = default_role_table();
        Self {
            ks, people, keys, part: GrantPart::default(), table, seq: 1, ancestry,
            history: BTreeSet::from([first.id()]),
            owner_grant: GrantId::of(&[&first.id().0.to_stored(), b"owner"]),
            first,
        }
    }

    pub(crate) fn person(&self, name: &str) -> PersonId {
        self.keys[name].0
    }

    pub(crate) fn holder(&self, name: &str) -> Holder {
        Holder::person(self.person(name))
    }

    pub(crate) fn sign(&mut self, by: &str, kind: Name, payload: Vec<u8>, at: u64) -> SignedAct {
        self.sign_at(by, kind, payload, vec![], Moment(at))
    }

    pub(crate) fn sign_at(
        &mut self,
        by: &str,
        kind: Name,
        payload: Vec<u8>,
        parents: Vec<ActId>,
        at: Moment,
    ) -> SignedAct {
        self.seq += 1;
        let key = self.keys[by].1;
        let signer = self.ks.public(&key).unwrap();
        let draft = core_people::ActDraft { kind, payload };
        SignedAct::sign(draft.body(None, signer, self.seq, parents, at), &self.ks, &key).unwrap()
    }

    pub(crate) fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        let result = fold_act(&mut self.part, act, &self.people, &self.table, &no_chain(), &self.history);
        self.history.insert(act.id());
        result
    }

    pub(crate) fn submit(
        &mut self, by: &str, kind: Name, body: &impl serde::Serialize, at: u64,
    ) -> Result<SignedAct, Refusal> {
        let act = self.sign(by, kind, payload(body), at);
        self.fold(&act)?;
        Ok(act)
    }

    pub(crate) fn concurrent<'a>(&self, acts: impl IntoIterator<Item = &'a SignedAct>) -> GrantPart {
        let mut part = self.part.clone();
        for act in acts {
            fold_act(&mut part, act, &self.people, &self.table, &no_chain(), &self.history).unwrap();
        }
        part
    }

    fn fold_knowing(&mut self, act: &SignedAct, known: &BTreeSet<ActId>) -> Result<(), Refusal> {
        let r = fold_act(&mut self.part, act, &self.people, &self.table, &no_chain(), known);
        self.history.insert(act.id());
        r
    }
    pub(crate) fn give_act(
        &mut self, by: &str, to: Holder, role: Option<Name>, powers: &[Name], reach: Reach, kind: GrantKind,
    ) -> SignedAct {
        let g = Give::new(to, role, set(powers), reach, kind);
        self.sign(by, act_kinds::GIVE, payload(&g), 10)
    }
    pub(crate) fn give(&mut self, by: &str, to: &str, role: Option<Name>, powers: &[Name]) -> Result<GrantId, Refusal> {
        let to = self.holder(to);
        let act = self.give_act(by, to, role, powers, Reach::Vault, GrantKind::Ordinary);
        self.fold(&act)?;
        Ok(grant_of(&act))
    }
    fn give_limited(
        &mut self, by: &str, to: Holder, powers: &[Name], limits: &[(Id, u64)],
    ) -> Result<(), Refusal> {
        self.submit(by, act_kinds::GIVE, &limited(to, powers, limits), 10).map(drop)
    }

    fn take_back(&mut self, by: &str, grant: GrantId) -> Result<(), Refusal> {
        self.submit(by, act_kinds::TAKE_BACK, &TakeBack { grant }, 20).map(drop)
    }
    pub(crate) fn judge(&self, who: &str, power: &Name, at: &Reach, now: u64) -> Verdict {
        judge(&self.holder(who), power, at, &self.part, &self.table, &self.people, &no_chain(), Moment(now))
    }
}

pub(crate) fn limited(to: Holder, powers: &[Name], limits: &[(Id, u64)]) -> Give {
    let mut give = Give::new(to, None, set(powers), Reach::Vault, GrantKind::Ordinary);
    give.line_maxima.extend(limits.iter().copied());
    give
}

pub(crate) fn grant_of(act: &SignedAct) -> GrantId {
    GrantId::of(&[&act.id().0.to_stored()])
}

pub(crate) fn word_of(v: Verdict) -> Name {
    match v {
        Verdict::No(r) => r.word,
        Verdict::Yes(a) => panic!("expected a refusal, got a yes under {:?}", a.under),
    }
}

#[test]
fn the_life_tables_have_no_faults() {
    assert!(GRANT_LIFE.faults(INVARIANTS).is_empty(), "{:?}", GRANT_LIFE.faults(INVARIANTS));
    assert!(PASS_LIFE.faults(INVARIANTS).is_empty(), "{:?}", PASS_LIFE.faults(INVARIANTS));
    assert!(PASS_LIFE.is_end(PassState::Spent) && PASS_LIFE.is_end(PassState::TakenBack) && PASS_LIFE.is_end(PassState::Ended));
    assert!(GRANT_LIFE.is_end(GrantState::Ended));
}

#[test]
fn act_kinds_words_and_kinds_are_declared_once_under_grant() {
    let owner = Name::new("grant");
    let mut b = RegisterBuilder::new("name");
    let access_keys: Vec<Name> = crate::access::setting_keys().into_iter().map(|k| k.name).collect();
    for n in ACT_KINDS.iter().chain(words().iter()).chain([KEY_ROLE_TABLE].iter()).chain(access_keys.iter()) {
        assert!(n.is_under(&owner), "{n} is not under grant");
        b.declare(&owner, n.clone(), ()).expect("declared once");
    }
    let tables: BTreeSet<Name> = kinds().into_iter().map(|k| k.table).collect();
    let named: BTreeSet<Name> = [rows::TABLE_GRANT, rows::TABLE_PASS, rows::TABLE_GUEST, crate::replay::TABLE_NONCE, crate::access::TABLE_LAST_USE].into();
    assert_eq!(tables, named, "grant, pass, guest, the spent nonces of the replay window, and each Grant's last use");
    assert!(kinds().iter().all(|k| k.over_live == core_rows::store::OverLive::Live));
}

#[test]
fn the_default_role_table_reads_and_keeps_what_each_never_inherits() {
    use powers::*;
    let t = RoleTable::read(&default_role_table()).expect("the default table reads");
    assert_eq!(t.roles().count(), 7, "the seven presets");
    let of = |r: &Name| t.powers_of(r).expect("a preset").clone();
    let (deputy, admin, steward, member, delegate, guest) =
        (of(&roles::DEPUTY), of(&roles::ADMIN), of(&roles::STEWARD), of(&roles::MEMBER), of(&roles::DELEGATE), of(&roles::GUEST));
    assert!(deputy.is_superset(&admin), "Deputy is Admin plus the delegated Owner powers");
    assert!(!admin.contains(&DERIVE) && !deputy.contains(&DERIVE), "Steward is not inherited");
    for p in [INVITE, REMOVE, ASSIGN_ROLE, GIVE, TAKE_BACK, ERASE, BILLING, SPEND_ABOVE_CAP, VAULT_DELETE, DELETE] {
        assert!(!steward.contains(&p), "a Steward never holds {p}");
    }
    for p in [INVITE, GIVE, ASSIGN_ROLE, DELETE] {
        assert!(!member.contains(&p), "a Member never holds {p}");
    }
    assert!(!delegate.contains(&GIVE) && !delegate.contains(&DELETE));
    assert_eq!(guest, set(&[READ]));
    for r in [&admin, &steward, &member] {
        assert!(r.contains(&DELETE_OWN), "no role from Member up has less than its own items");
    }
    assert_eq!(RoleTable::read(&t.to_value()).unwrap(), t);
}

#[test]
fn a_missing_or_unreadable_role_table_refuses_the_mint_and_never_allows_everything() {
    assert_eq!(RoleTable::read_in_force(None).unwrap_err().word, words::ROLE_TABLE_MISSING);
    let bad = [
        Value::Int(3),
        Value::Map([("member".to_string(), Value::Text("everything".into()))].into()),
        Value::Map([("member".to_string(), Value::List(vec![Value::Int(1)]))].into()),
        Value::Map([("Not A Role".to_string(), Value::List(vec![]))].into()),
    ];
    for b in &bad {
        assert_eq!(RoleTable::read(b).unwrap_err().word, words::ROLE_TABLE_UNREADABLE);
    }
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    v.table = Value::Int(3);
    let err = v.give("alice", "carol", Some(roles::MEMBER), &[]).unwrap_err();
    assert_eq!(err.word, words::ROLE_TABLE_UNREADABLE);
    assert_eq!(word_of(v.judge("bob", &powers::WORK, &Reach::Vault, 50)), words::ROLE_TABLE_UNREADABLE);
    assert!(v.judge("alice", &powers::WORK, &Reach::Vault, 50).is_yes());
}

#[test]
fn a_missing_power_is_a_missing_verb_and_an_owner_holds_every_power() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    assert!(v.judge("bob", &powers::WORK, &Reach::Vault, 50).is_yes());
    assert_eq!(word_of(v.judge("bob", &powers::VAULT_DELETE, &Reach::Vault, 50)), words::MISSING_POWER);
    let pack_verb = Name::new("mail.message.send");
    let allowed = v.judge("alice", &pack_verb, &Reach::At(project("p1")), 50).into_result().unwrap();
    assert_eq!(allowed.under[0].basis, Basis::Owner(v.owner_grant));
    assert!(is_owner(v.person("alice"), &v.part, &v.people));
    assert!(!is_owner(v.person("bob"), &v.part, &v.people));
}

#[test]
fn gr_3_a_take_back_is_never_undone_by_a_give_made_without_knowing_of_it() {
    let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
    let grant = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    v.give("alice", "dave", Some(roles::ADMIN), &[]).unwrap();
    let base = v.history.clone();
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant }), 20);
    let role = |v: &mut Vault, by, who, role| {
        v.give_act(by, v.holder(who), Some(role), &[], Reach::Vault, GrantKind::Ordinary)
    };
    let use_of_taken = role(&mut v, "bob", "carol", roles::MEMBER);
    let regive = role(&mut v, "dave", "bob", roles::ADMIN);
    let acts = [&take, &use_of_taken, &regive];
    let first = v.concurrent(acts);
    for order in ORDERS_3 {
        assert_eq!(v.concurrent(order.map(|i| acts[i])), first, "{order:?}");
    }
    for give in [&use_of_taken, &regive] {
        let end = first.end_of(&grant_of(give)).unwrap();
        assert_eq!((end.by, end.cause), (Some(take.id()), EndCause::ReachedByEnd));
    }

    v.fold_knowing(&use_of_taken, &base).unwrap();
    v.fold_knowing(&regive, &base).unwrap();
    assert!(v.judge("carol", &powers::WORK, &Reach::Vault, 50).is_yes());
    v.fold_knowing(&take, &base).unwrap();
    assert_eq!(first, v.part, "one state in both orders");
    assert_eq!(word_of(v.judge("carol", &powers::WORK, &Reach::Vault, 50)), words::MISSING_POWER);
    assert_eq!(word_of(v.judge("bob", &powers::INVITE, &Reach::Vault, 50)), words::MISSING_POWER);

    v.give("dave", "bob", Some(roles::ADMIN), &[]).unwrap();
    assert!(v.judge("bob", &powers::INVITE, &Reach::Vault, 50).is_yes());
}

#[test]
fn gr_4_nobody_widens_their_own_grant() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob_admin = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    assert_eq!(v.give("bob", "bob", None, &[powers::ERASE]).unwrap_err().word, words::OWN_WIDENING);
    let bob = v.holder("bob");
    let wider = Give::new(bob, Some(roles::DEPUTY), set(&[]), Reach::Vault, GrantKind::Ordinary)
        .widening(bob_admin);
    let mut widen = |by| v.submit(by, act_kinds::GIVE, &wider, 30);
    assert_eq!(widen("bob").unwrap_err().word, words::OWN_WIDENING);
    widen("alice").unwrap();
    let (g, state) = v.part.grant(&bob_admin).unwrap();
    assert_eq!((g.role.clone(), state), (Some(roles::DEPUTY), GrantState::Standing), "the wider Grant replaces the row and keeps its id");
}

#[test]
fn gr_5_the_last_owner_can_never_be_removed() {
    let mut v = Vault::new(&["alice", "bob"]);
    let alice_owner = v.owner_grant;
    assert_eq!(v.take_back("alice", alice_owner).unwrap_err().word, words::LAST_OWNER);
    assert!(would_leave_no_owner(v.person("alice"), &v.part, &v.people));

    let bob_owner = v.give("alice", "bob", Some(roles::OWNER), &[]).unwrap();
    assert!(!would_leave_no_owner(v.person("alice"), &v.part, &v.people));
    let base = v.history.clone();
    let a_removes_b = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: bob_owner }), 40);
    let b_removes_a = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: alice_owner }), 40);
    // With no holder of the root handed, the take-back first in the order of the acts' ids stands
    // and the other is refused, in whichever order they are met (the owner's ruling; ruling 8).
    let first_in_order = if a_removes_b.id() < b_removes_a.id() { "alice" } else { "bob" };
    v.fold_knowing(&a_removes_b, &base).unwrap();
    assert_eq!(v.fold_knowing(&b_removes_a, &base).is_err(), first_in_order == "alice");
    assert_eq!(owners(&v.part, &v.people), vec![v.person(first_in_order)]);
}

#[test]
fn folded_end_facts_follow_the_selected_act_across_checkpoints() {
    use core_rows::form::{decode, encode};
    use core_vault::log;
    use proofs_host::grant_history::grant_history;

    let vault = grant_history();
    let part: GrantPart = decode(&encode(&vault.folded).unwrap()).unwrap();
    let old_bytes = encode(&vault.legacy).unwrap();
    let old: GrantPart = decode(&old_bytes).unwrap();
    assert_eq!(part.all().count(), 2_000);
    let mut ends = 0;
    for (grant, state) in part.all() {
        if state == GrantState::Ended {
            let end = part.end_of(&grant.id).unwrap();
            let act = log::act(&vault.log, &end.by.unwrap()).unwrap();
            assert_eq!(end.meta, Some(EndActMeta::from(&act.body)));
            assert_eq!(old.end_of(&grant.id), Some(Ended { meta: None, ..end }));
            ends += 1;
        }
    }
    assert_eq!(ends, 1_500);
    let pair = part.grants.values().find(|e| e.ends.len() == 2).unwrap();
    let mut known: BTreeSet<_> = pair.ends.keys().copied().collect();
    known.extend(pair.started_by);
    for by in pair.ends.keys() {
        let end = part.as_known(&known).end_of(&pair.grant.id).unwrap();
        assert_eq!(end.by, Some(*by));
        let act = log::act(&vault.log, by).unwrap();
        assert_eq!(end.meta, Some(EndActMeta::from(&act.body)));
        known.remove(by);
    }
    let mut without_meta = part;
    without_meta.end_acts.clear();
    assert_eq!(encode(&without_meta).unwrap(), old_bytes);
}

#[test]
fn gr_6_taking_back_twice_is_the_same_as_once() {
    let mut v = Vault::new(&["alice", "bob"]);
    let g = v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    v.take_back("alice", g).unwrap();
    let after_first = v.part.clone();
    v.take_back("alice", g).unwrap();
    assert_eq!(v.part, after_first, "the second take-back writes nothing");
}

#[test]
fn gr_7_an_ordinary_grant_has_no_end_date_and_an_end_is_an_entry() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let carol = v.holder("carol");
    let day = core_decls::schedule::DAY_MS;
    let ordinary = v.give("bob", "carol", None, &[powers::WORK]).unwrap();
    let late = v.submit("bob", act_kinds::LAPSE, &Lapse { grant: ordinary }, 1_000 * day);
    assert_eq!(late.unwrap_err().word, words::END_NOT_ALLOWED);
    let mut delegate = |power, ends| {
        let kind = GrantKind::Delegate { ends };
        let body = Give::new(carol, None, [power].into(), Reach::Vault, kind);
        grant_of(&v.submit("bob", act_kinds::GIVE, &body, 10).unwrap())
    };
    delegate(powers::WORK, Moment(10 + 1_000 * day));
    let ends = Moment(10 + 30 * day);
    let grant = delegate(powers::READ, ends);
    assert!(v.judge("carol", &powers::READ, &Reach::Vault, ends.0 - 1).is_yes());
    assert_eq!(word_of(v.judge("carol", &powers::READ, &Reach::Vault, ends.0)), words::MISSING_POWER);
    assert!(!lapse_due(&v.part, &grant, Moment(ends.0 - 1)));
    assert!(lapse_due(&v.part, &grant, ends));
    let early = v.submit("bob", act_kinds::LAPSE, &Lapse { grant }, ends.0 - 1);
    assert_eq!(early.unwrap_err().word, words::LAPSE_EARLY);
    v.submit("bob", act_kinds::LAPSE, &Lapse { grant }, ends.0).unwrap();
    assert_eq!(v.part.grant(&grant).unwrap().1, GrantState::Ended);
    assert_eq!(word_of(v.judge("carol", &powers::READ, &Reach::Vault, 0)), words::MISSING_POWER);
}

#[test]
fn gr_9_a_support_grant_is_an_owners_and_ends_at_its_deadline() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let operator = Holder::machine(id("our host's machine"));
    let deadline = Moment(5_000);
    let support = Give::new(operator, None, set(&[powers::READ]), Reach::Vault, GrantKind::Support { ends: deadline });
    assert_eq!(v.submit("bob", act_kinds::GIVE, &support, 10).unwrap_err().word, words::OWNER_ONLY);
    v.submit("alice", act_kinds::GIVE, &support, 10).unwrap();
    let judge_at = |now: u64| judge(&operator, &powers::READ, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(now));
    assert!(judge_at(4_999).is_yes());
    assert!(!judge_at(5_000).is_yes());
}

#[test]
fn gr_10_every_give_traces_back_to_an_owner_or_a_build_default() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    let admin = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let member = v.give("bob", "carol", Some(roles::MEMBER), &[]).unwrap();
    assert_eq!(chain_to_owner(&v.part, member).unwrap(), vec![member, admin, v.owner_grant]);
    let pack = Holder::pack(id("dreamer"));
    let defaults = |role| {
        let line = DefaultLine { holder: pack, role: Some(role), powers: set(&[]), reach: Reach::Vault };
        rows::first_commit(v.person("alice"), vec![line], [9; 32], &Place::whole_world(world()), id("r"), &v.people)
    };
    let (part, _) = defaults(roles::STEWARD).unwrap();
    let dreamer = part.standing_of(&pack)[0];
    assert_eq!(dreamer.giver, Giver::Build { table: [9; 32] });
    assert_eq!(chain_to_owner(&part, dreamer.id).unwrap(), vec![dreamer.id]);
    let err = defaults(roles::OWNER).unwrap_err();
    assert_eq!(err.word, words::OWNER_BY_STRUCTURE);
}

#[test]
fn giving_needs_someone_who_holds_what_is_given_and_a_delegate_cannot_pass_it_on() {
    let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    assert_eq!(v.give("bob", "carol", None, &[powers::WORK]).unwrap_err().word, words::GIVER_LACKS_POWER);
    v.give("alice", "carol", Some(roles::ADMIN), &[]).unwrap();
    assert_eq!(v.give("carol", "dave", None, &[powers::ERASE]).unwrap_err().word, words::GIVER_LACKS_POWER);
    assert_eq!(v.give("carol", "dave", Some(roles::OWNER), &[]).unwrap_err().word, words::OWNER_ONLY);
    let dave = v.holder("dave");
    let d = v.give_act("alice", dave, None, &[powers::GIVE, powers::WORK], Reach::Vault, GrantKind::Delegate { ends: Moment(1_000_000) });
    v.fold(&d).unwrap();
    assert_eq!(v.give("dave", "bob", None, &[powers::WORK]).unwrap_err().word, words::GIVER_LACKS_POWER);
}

// Guards against a Delegate keeping power after its parent grant is narrowed away from it.
#[test]
fn a_delegate_never_holds_more_than_its_grantor_holds_now() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    let bob_admin = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let carol = v.holder("carol");
    let d = v.give_act("bob", carol, None, &[powers::WORK], Reach::Vault, GrantKind::Delegate { ends: Moment(1_000_000) });
    v.fold(&d).unwrap();
    assert!(v.judge("carol", &powers::WORK, &Reach::Vault, 50).is_yes());
    let n = Narrow { grant: bob_admin, at: Reach::Vault, removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    v.submit("alice", act_kinds::NARROW, &n, 60).unwrap();
    let delegate = grant_of(&d);
    assert_eq!(v.part.grant(&delegate).unwrap().1, GrantState::Standing, "no cascade write");
    assert_eq!(word_of(v.judge("carol", &powers::WORK, &Reach::Vault, 50)), words::MISSING_POWER);
}

#[test]
fn a_sub_projects_slice_is_no_wider_than_each_parents() {
    let mut v = Vault::new(&["alice", "bob"]);
    let (p1, p2, sub) = (project("p1"), project("p2"), project("sub"));
    let bob = v.holder("bob");
    let at_p1 = v.give_act("alice", bob, None, &[powers::WORK, powers::READ], Reach::At(p1), GrantKind::Ordinary);
    v.fold(&at_p1).unwrap();
    let g = grant_of(&at_p1);
    let chain = ParentChain { ancestors: vec![(0, sub), (1, p1), (1, p2)] };
    let j = |v: &Vault, p: &Name| judge(&bob, p, &Reach::At(sub), &v.part, &v.table, &v.people, &chain, Moment(50));
    assert!(j(&v, &powers::WORK).is_yes(), "authority at a parent reaches into the sub-project");
    assert!(!judge(&bob, &powers::WORK, &Reach::At(p2), &v.part, &v.table, &v.people, &no_chain(), Moment(50)).is_yes());
    // The other parent narrows: the strictest along the chain wins in the sub-project.
    let n = Narrow { grant: g, at: Reach::At(p2), removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    v.submit("alice", act_kinds::NARROW, &n, 60).unwrap();
    assert_eq!(word_of(j(&v, &powers::WORK)), words::MISSING_POWER);
    assert!(j(&v, &powers::READ).is_yes());
    assert!(judge(&bob, &powers::WORK, &Reach::At(p1), &v.part, &v.table, &v.people, &no_chain(), Moment(50)).is_yes());
}

#[test]
fn an_act_for_a_caller_by_a_pack_runs_under_the_strictest_of_both() {
    let mut v = Vault::new(&["alice", "bob"]);
    let line = id("line: model credit");
    let pack = Holder::pack(id("mail pack"));
    let bob = v.holder("bob");
    v.give_limited("alice", bob, &[powers::WORK], &[(line, 5)]).unwrap();
    let both = |v: &Vault| judge_all(&[bob, pack], &powers::WORK, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert_eq!(word_of(both(&v)), words::MISSING_POWER, "the pack holds nothing yet");
    v.give_limited("alice", pack, &[powers::WORK], &[(line, 10)]).unwrap();
    let allowed = both(&v).into_result().unwrap();
    assert_eq!(allowed.under.len(), 2);
    assert_eq!(allowed.line_maxima.get(&line), Some(&5));
}

#[test]
fn a_line_maximum_is_carried_and_never_widened_by_a_give() {
    for (cap, reduced, widened) in [(100, 50, 200), (1, 0, 2), (u64::MAX - 1, 1, u64::MAX)] {
        let mut v = Vault::new(&["alice", "bob", "carol"]);
        let line = id("line: cash");
        let bob = v.holder("bob");
        let carol = v.holder("carol");
        v.give_limited("alice", bob, &[powers::GIVE, powers::WORK], &[(line, cap)]).unwrap();
        for limits in [&[(line, widened)][..], &[]] {
            let err = v.give_limited("bob", carol, &[powers::WORK], limits).unwrap_err();
            assert_eq!(err.word, words::LINE_MAXIMUM_WIDER);
        }
        v.give_limited("bob", carol, &[powers::WORK], &[(line, reduced)]).unwrap();
        let allowed = v.judge("carol", &powers::WORK, &Reach::Vault, 50).into_result().unwrap();
        assert_eq!(allowed.line_maxima.get(&line), Some(&reduced));
        for holders in [[bob, carol], [carol, bob]] {
            let both = judge_all(
                &holders, &powers::WORK, &Reach::Vault, &v.part, &v.table,
                &v.people, &no_chain(), Moment(50),
            ).into_result().unwrap();
            assert_eq!(both.line_maxima, allowed.line_maxima);
            assert_eq!(both.line_givers(&v.part)[&line], Giver::Person(v.person("bob")));
        }
    }
}

#[test]
fn a_persons_own_data_answers_only_to_that_person() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    v.give("alice", "carol", Some(roles::OWNER), &[]).unwrap();
    let (alice, bob) = (v.holder("alice"), v.person("bob"));
    let voice = Name::new("people.voiceprint.read");
    let j = |v: &Vault, who: &Holder| judge_own_data(who, &voice, bob, &Reach::Vault, &v.part, &v.people, &no_chain());
    assert_eq!(word_of(j(&v, &alice)), words::OWN_DATA_NOT_THEIRS, "an Owner does not climb past the person");
    assert!(j(&v, &Holder::person(bob)).is_yes());
    let body = OwnDataGive { holder: alice, powers: [voice.clone()].into(), reach: Reach::Vault };
    let yes = grant_of(&v.submit("bob", act_kinds::OWN_DATA_GIVE, &body, 10).unwrap());
    assert_eq!(v.part.own_data_grant(&yes).unwrap().0.about, bob, "the giver is the person the data is about");
    assert!(j(&v, &alice).is_yes());
    assert_eq!(v.take_back("carol", yes).unwrap_err().word, words::OWN_DATA_NOT_THEIRS);
    v.take_back("bob", yes).unwrap();
    assert_eq!(word_of(j(&v, &alice)), words::OWN_DATA_NOT_THEIRS);
}

#[test]
fn a_guest_grant_lives_in_its_pact_and_never_widens_the_host_vault() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let terms = PactMake { peer_vault: id("other vault") };
    assert_eq!(v.submit("bob", act_kinds::PACT_MAKE, &terms, 10).unwrap_err().word, words::OWNER_ONLY);
    let make = v.submit("alice", act_kinds::PACT_MAKE, &terms, 10).unwrap();
    let pact = PactId::of(&[&make.id().0.to_stored()]);
    let guest = id("guest of the other vault");
    let room = project("shared");
    let gg = GuestGive { pact, guest, powers: [GuestPower::Read].into(), place: room };
    v.submit("alice", act_kinds::GUEST_GIVE, &gg, 11).unwrap();
    assert!(judge_guest(pact, guest, GuestPower::Read, &room, &v.part).is_ok());
    assert!(judge_guest(pact, guest, GuestPower::Propose, &room, &v.part).is_err());
    // The vault's judgement never reads the guest namespace.
    let as_person = Holder { kind: HolderKind::Person, id: guest };
    let vault_judge = judge(&as_person, &powers::READ, &Reach::At(room), &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert!(!vault_judge.is_yes());
    v.submit("alice", act_kinds::PACT_END, &PactEnd { pact }, 12).unwrap();
    assert_eq!(judge_guest(pact, guest, GuestPower::Read, &room, &v.part).unwrap_err().word, words::PACT_NOT_STANDING);
}

#[test]
fn a_person_out_of_the_vault_holds_nothing() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let bob = v.person("bob");
    v.people.put_out(&bob);
    assert_eq!(word_of(v.judge("bob", &powers::READ, &Reach::Vault, 50)), words::NOT_STANDING);
    let act = v.give_act("bob", Holder::machine(id("m")), None, &[powers::READ], Reach::Vault, GrantKind::Ordinary);
    assert_eq!(v.fold(&act).unwrap_err().word, words::SIGNER_UNKNOWN);
}

fn new_pass() -> Pass {
    Pass::make(
        PassId::of(&[b"pass 1"]),
        Holder::person(PersonId::of(&[b"bob"])),
        powers::VAULT_DELETE,
        Reach::Vault,
        id("the exact effect"),
        id("machine a"),
        Some(Moment(1_000)),
        Some(id("fork")),
    )
    .unwrap()
}

fn pass_store() -> (Store, core_store::WriteHandle, Pass, Stamp, Place) {
    let (store, mut write) = Store::open_in_memory();
    let vault_place = Place::whole_world(world());
    let pass = new_pass();
    let stamp = crate::tests_second::stamp();
    write.apply(Change::from_batch(make_pass(&store.snapshot(), &pass, &vault_place).unwrap(), &stamp)).unwrap();
    (store, write, pass, stamp, vault_place)
}

#[test]
fn op_1_a_pass_is_spent_at_most_once() {
    let (store, mut write, pass, stamp, _) = pass_store();
    let view = store.snapshot();
    // Two spends judged on the same moment: the first lands, the second is stale.
    let first = spend_pass(&view, pass.id, id("act 1"), id("machine a")).unwrap();
    let second = spend_pass(&view, pass.id, id("act 2"), id("machine a")).unwrap();
    write.apply(Change::from_batch(first, &stamp)).unwrap();
    assert_eq!(write.apply(Change::from_batch(second, &stamp)).unwrap_err().word, store_words::STALE);
    let err = spend_pass(&store.snapshot(), pass.id, id("act 2"), id("machine a")).unwrap_err();
    assert_eq!(err.word, words::PASS_NOT_LIVE);
}

#[test]
fn op_2_a_spent_taken_back_or_ended_pass_never_lives_again() {
    let (store, mut write, pass, stamp, vault_place) = pass_store();
    let (stale, unreadable) = rows::part_from_rows(&store.snapshot());
    assert!(unreadable.is_empty());
    write.apply(Change::from_batch(spend_pass(&store.snapshot(), pass.id, id("act 1"), id("machine a")).unwrap(), &stamp)).unwrap();
    let view = store.snapshot();
    assert_eq!(make_pass(&view, &pass, &vault_place).unwrap_err().word, words::PASS_EXISTS, "a replayed make");
    let spent = rows::part_from_rows(&view).0.pass(&pass.id).cloned().expect("the row reads");
    assert_eq!(spent.take_back().unwrap_err().word, words::PASS_NOT_LIVE);
    assert_eq!(end_pass(&view, pass.id, PassEndReason::RanOut, Moment(5_000)).unwrap_err().word, words::PASS_NOT_LIVE);
    // A part that still holds the pass live never writes it back over the spent row.
    assert_eq!(stale.pass(&pass.id), Some(&pass));
    assert!(rows::rewrite_rows(&view, &stale, &vault_place).is_empty());
    let p = Pass { id: PassId::of(&[b"p2"]), ..pass.clone() };
    assert_eq!(p.end(PassEndReason::RanOut, Moment(999)).unwrap_err().word, words::LAPSE_EARLY);
    let ended = p.end(PassEndReason::RanOut, Moment(1_000)).unwrap();
    assert_eq!(ended.state, PassState::Ended);
    assert_eq!(ended.spend(id("act"), id("machine a")).unwrap_err().word, words::PASS_NOT_LIVE);
}

#[test]
fn op_3_a_pass_is_admitted_on_one_machine_only() {
    let (store, _write, pass, _, _) = pass_store();
    let view = store.snapshot();
    assert_eq!(spend_pass(&view, pass.id, id("act 1"), id("machine b")).unwrap_err().word, words::PASS_WRONG_MACHINE);
    assert_eq!(bind_pass(&view, pass.id, id("act 1"), id("machine b")).unwrap_err().word, words::PASS_WRONG_MACHINE);
}

#[test]
fn op_4_a_bound_pass_is_spent_only_by_its_act() {
    let (store, mut write, pass, stamp, _) = pass_store();
    write.apply(Change::from_batch(bind_pass(&store.snapshot(), pass.id, id("act 1"), id("machine a")).unwrap(), &stamp)).unwrap();
    let view = store.snapshot();
    assert_eq!(spend_pass(&view, pass.id, id("act 2"), id("machine a")).unwrap_err().word, words::PASS_BOUND_ELSEWHERE);
    let bound = rows::part_from_rows(&view).0.pass(&pass.id).cloned().expect("the row reads");
    let refused = bound.take_back().unwrap_err();
    assert_eq!(refused.word, words::PASS_BOUND, "the effect may already have left");
    assert_eq!(end_pass(&view, pass.id, PassEndReason::RanOut, Moment(5_000)).unwrap_err().word, words::PASS_BOUND);
    assert_eq!(bind_pass(&view, pass.id, id("act 2"), id("machine a")).unwrap_err().word, words::PASS_BOUND);
    write.apply(Change::from_batch(spend_pass(&view, pass.id, id("act 1"), id("machine a")).unwrap(), &stamp)).unwrap();
}

#[test]
fn a_pass_folded_from_signed_acts_keeps_the_same_rules() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    let make = PassMake {
        holder: v.holder("bob"),
        power: powers::VAULT_DELETE,
        reach: Reach::Vault,
        effect: id("effect"),
        machine: id("machine a"),
        ends: None,
        fork: None,
    };
    assert_eq!(v.submit("bob", act_kinds::PASS_MAKE, &make, 10).unwrap_err().word, words::MISSING_POWER);
    let act = v.submit("alice", act_kinds::PASS_MAKE, &make, 10).unwrap();
    let pass = PassId::of(&[&act.id().0.to_stored()]);
    let spend = |v: &mut Vault, a: &str| {
        let body = PassUse { pass, act: id(a), machine: id("machine a") };
        v.submit("alice", act_kinds::PASS_SPEND, &body, 11)
    };
    spend(&mut v, "act 1").unwrap();
    assert_eq!(spend(&mut v, "act 2").unwrap_err().word, words::PASS_NOT_LIVE);
}

#[test]
fn the_first_commit_makes_the_first_person_owner_and_one_machine_reads_its_rows() {
    let alice = PersonId::of(&[b"alice"]);
    let bob = PersonId::of(&[b"bob"]);
    let mut people = PeoplePart::default();
    people.admit(alice, PersonKind::Human);
    people.admit(bob, PersonKind::Agent);
    let vault_place = Place::whole_world(world());
    let (part, batch) = rows::first_commit(alice, vec![], [1; 32], &vault_place, id("receipt 1"), &people).unwrap();
    assert!(is_owner(alice, &part, &people));
    let (store, mut write) = Store::open_in_memory();
    let stamp = Stamp { who: alice.0, when: Moment(1), basis: id("receipt 1"), machine: id("this machine") };
    write.apply(Change::from_batch(batch, &stamp)).unwrap();
    let (read, unreadable) = rows::part_from_rows(&store.snapshot());
    assert!(unreadable.is_empty());
    assert_eq!(read, part, "with no root the rows stand in for the fold (VA-12)");
    let submit = |read: &GrantPart, kind: &Name, body: Vec<u8>, receipt, now| {
        rows::apply_on_one_machine(
            &store.snapshot(), read, Some(alice), kind, &body, receipt,
            Moment(now), &people, &default_role_table(), &no_chain(), &vault_place,
        )
    };
    let give = Give::new(Holder::person(bob), Some(roles::MEMBER), set(&[]), Reach::Vault, GrantKind::Ordinary);
    let (next, batch) = submit(&read, &act_kinds::GIVE, payload(&give), id("receipt 2"), 2).unwrap();
    write.apply(Change::from_batch(batch, &stamp)).unwrap();
    let (read, unreadable) = rows::part_from_rows(&store.snapshot());
    assert!(unreadable.is_empty());
    assert_eq!(read, next);
    assert!(judge(
        &Holder::person(bob), &powers::WORK, &Reach::Vault, &read,
        &default_role_table(), &people, &no_chain(), Moment(3),
    ).is_yes());
    let second = FirstGrants { first_person: bob, defaults: vec![], build_table: [1; 32] };
    let again = submit(&read, &act_kinds::FIRST_GRANTS, payload(&second), id("receipt 3"), 3);
    assert_eq!(again.unwrap_err().word, words::FIRST_GRANTS_TWICE);
}

#[test]
fn house_room_sync_grants_talk_powers_deduplicates_and_does_not_shadow_member_role() {
    let mut v = Vault::with_agents(&["owner"], &["agent", "other-agent"]);
    let agent = v.person("agent");
    let holder = v.holder("agent");
    let root = Place::whole_world(world());
    let child = Place { relationship: Axis::One(id("child-work")), ..root };
    let room = Some((id("house-room"), root));
    v.part.sync_house_room_grants(room, &[agent]);

    let talk = [HOUSE_ROOM_TALK_READ, HOUSE_ROOM_TALK_POST];
    let standing = v.part.standing_of(&holder);
    assert_eq!(standing.len(), 1);
    let grant = standing[0];
    assert_eq!(grant.role, None);
    assert_eq!(grant.reach, Reach::At(root));
    assert_eq!(grant.powers, set(&talk));
    assert!(v.part.is_house_room_grant(&grant.id));
    for power in &talk {
        assert!(v.judge("agent", power, &Reach::At(root), 10).is_yes());
    }
    assert!(!v.judge("agent", &powers::READ, &Reach::At(root), 10).is_yes());

    let child_role = v.give_act(
        "owner", holder, Some(roles::MEMBER), &[], Reach::At(child), GrantKind::Ordinary,
    );
    v.fold(&child_role).unwrap();
    v.part.sync_house_room_grants(room, &[agent]);
    let presets = [(roles::MEMBER, set(&[HOUSE_ROOM_TALK_POST]))].into();
    v.table = with_presets(default_role_table(), &presets);
    let verdict = v.judge("agent", &HOUSE_ROOM_TALK_POST, &Reach::At(child), 12);
    let basis = verdict.into_result().unwrap().under[0].basis;
    assert_eq!(basis, Basis::Grant(grant_of(&child_role)));
    v.table = default_role_table();

    let explicit = v.give_act("owner", holder, None, &talk, Reach::At(root), GrantKind::Ordinary);
    v.fold(&explicit).unwrap();
    v.part.sync_house_room_grants(room, &[agent]);
    let grants = v.part.standing_of(&holder);
    let roots: Vec<_> = grants.iter().filter(|g| g.reach == Reach::At(root)).collect();
    assert_eq!(roots.len(), 1);
    assert_eq!(roots[0].id, grant_of(&explicit));
    assert!(!v.part.is_house_room_grant(&roots[0].id));

    let other = v.person("other-agent");
    v.part.sync_house_room_grants(room, &[other]);
    let other = Holder::person(other);
    assert_eq!(v.part.standing_of(&other).len(), 1);
    v.part.sync_house_room_grants(room, &[]);
    assert!(v.part.standing_of(&other).is_empty());
}

#[path = "tests_pact.rs"]
pub(crate) mod tests_pact;

pub(crate) const ORDERS_3: [[usize; 3]; 6] = [
    [0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0],
];

mod replay_properties {
    use super::*;
    use crate::role_table::powers;

    fn check(v: &Vault, part: &GrantPart, who: &str, power: &Name, at: &Reach) -> Verdict {
        judge(&v.holder(who), power, at, part, &v.table, &v.people, &no_chain(), Moment(50))
    }

    #[test]
    fn independent_take_backs_commute_and_a_known_repeat_writes_nothing() {
        let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
        let roles = [("bob", roles::MEMBER), ("carol", roles::ADMIN), ("dave", roles::MEMBER)];
        let targets = roles.map(|(person, role)| v.give("alice", person, Some(role), &[]).unwrap());
        let mut end = |grant| v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant }), 20);
        let ends = targets.map(&mut end);
        let duplicate = end(targets[0]);
        let mut knowing = v.history.clone();
        knowing.insert(ends[0].id());
        let mut reference = None;
        for order in ORDERS_3 {
            let mut part = v.concurrent(order.map(|i| &ends[i]));
            let expected = reference.get_or_insert_with(|| part.clone());
            assert_eq!(&part, expected, "{order:?}");
            for power in [&powers::WORK, &powers::INVITE, &powers::VAULT_DELETE] {
                assert!(check(&v, &part, "alice", power, &Reach::Vault).is_yes());
                for person in ["bob", "carol", "dave"] {
                    let verdict = check(&v, &part, person, power, &Reach::Vault);
                    assert_eq!(word_of(verdict), words::MISSING_POWER, "{person} {power} {order:?}");
                }
            }
            for (target, end) in targets.iter().zip(&ends) {
                let ended = part.end_of(target).unwrap();
                assert_eq!((ended.by, ended.cause), (Some(end.id()), EndCause::TakenBack));
                assert_eq!(part.grant(target).unwrap().1, GrantState::Ended);
            }
            assert_eq!(part.grant(&v.owner_grant).unwrap().1, GrantState::Standing);
            fold_act(&mut part, &duplicate, &v.people, &v.table, &no_chain(), &knowing).unwrap();
            assert_eq!(&part, expected, "duplicate changed {order:?}");
        }
    }

    #[test]
    fn concurrent_narrowings_meet_by_reach_and_line_minimum() {
        let mut v = Vault::new(&["alice", "bob"]);
        let line = id("line: narrow");
        let bob = v.holder("bob");
        let give = limited(bob, &[powers::WORK, powers::READ, powers::INVITE], &[(line, 100)]);
        let grant = grant_of(&v.submit("alice", act_kinds::GIVE, &give, 10).unwrap());
        let (p1, p2) = (Reach::At(project("p1")), Reach::At(project("p2")));
        let narrow = |at, powers: &[Name], cap: Option<u64>| Narrow {
            grant,
            at,
            removes: set(powers),
            lower_maxima: cap.map(|limit| (line, limit)).into_iter().collect(),
        };
        let changes = [
            narrow(Reach::Vault, &[powers::WORK], Some(50)),
            narrow(p1, &[powers::READ], Some(20)),
            narrow(Reach::Vault, &[powers::WORK, powers::INVITE], None),
        ];
        let expected: BTreeSet<_> = changes.iter().map(|n| (n.at, n.removes.clone())).collect();
        let acts = changes.map(|n| v.sign("alice", act_kinds::NARROW, payload(&n), 30));
        for order in ORDERS_3 {
            let part = v.concurrent(order.map(|i| &acts[i]));
            let (g, state) = part.grant(&grant).unwrap();
            assert_eq!(state, GrantState::Standing);
            assert_eq!(g.line_maxima.get(&line), Some(&20));
            assert_eq!(g.narrowings.len(), expected.len());
            let got: BTreeSet<_> = g.narrowings.iter().map(|n| (n.at, n.removes.clone())).collect();
            assert_eq!(got, expected, "{order:?}");
            for (reach, power, yes) in [
                (Reach::Vault, powers::WORK, false),
                (p1, powers::WORK, false),
                (Reach::Vault, powers::INVITE, false),
                (Reach::Vault, powers::READ, true),
                (p1, powers::READ, false),
                (p2, powers::READ, true),
            ] {
                let got = check(&v, &part, "bob", &power, &reach);
                assert_eq!(got.is_yes(), yes, "{reach:?} {power} {order:?}");
                if yes {
                    assert_eq!(got.into_result().unwrap().line_maxima.get(&line), Some(&20));
                }
            }
        }
    }

    #[test]
    fn lapse_and_judgement_agree_at_the_deadline_and_do_not_revive_on_clock_rollback() {
        let mut v = Vault::new(&["alice", "bob"]);
        let bob = v.holder("bob");
        let cases = [
            (GrantKind::Ordinary, powers::READ, None),
            (GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(100)) }, powers::WORK, Some(100)),
            (GrantKind::OrdinaryEnding { end: EndChoice::Never }, powers::INVITE, None),
            (GrantKind::Delegate { ends: Moment(100) }, powers::DELETE_OWN, Some(100)),
            (GrantKind::Support { ends: Moment(100) }, powers::ARCHIVE, Some(100)),
            (GrantKind::ComputePermit { ends: Moment(100) }, powers::ERASE, Some(100)),
        ];
        let grants = cases.map(|(kind, power, end)| {
            let act = v.give_act("alice", bob, None, std::slice::from_ref(&power), Reach::Vault, kind);
            v.fold(&act).unwrap();
            let grant = grant_of(&act);
            assert_eq!(v.part.grant(&grant).unwrap().0.kind.ends(), end.map(Moment));
            (grant, power, end)
        });
        let unresolved = GrantKind::OrdinaryEnding { end: EndChoice::Default };
        let invalid = v.give_act("alice", bob, None, &[powers::WORK], Reach::Vault, unresolved);
        let base = v.part.clone();
        let parents = v.history.clone();
        assert_eq!(v.fold(&invalid).unwrap_err().word, words::END_NOT_ALLOWED);
        assert!(v.part.grant(&grant_of(&invalid)).is_none());
        assert_eq!(v.part, base);

        for (grant, power, end) in grants {
            v.part = base.clone();
            v.history = parents.clone();
            for now in [0, 99, 100, 101, u64::MAX] {
                let due = end.is_some_and(|deadline| now >= deadline);
                assert_eq!(lapse_due(&v.part, &grant, Moment(now)), due);
                assert_eq!(v.judge("bob", &power, &Reach::Vault, now).is_yes(), !due, "{power} {now}");
            }
            let lapse = |v: &mut Vault, at| v.sign("alice", act_kinds::LAPSE, payload(&Lapse { grant }), at);
            let Some(end) = end else {
                let act = lapse(&mut v, u64::MAX);
                assert_eq!(v.fold(&act).unwrap_err().word, words::END_NOT_ALLOWED);
                continue;
            };
            let early = lapse(&mut v, end - 1);
            assert_eq!(v.fold_knowing(&early, &parents).unwrap_err().word, words::LAPSE_EARLY);
            assert_eq!(v.part, base);
            let timely = lapse(&mut v, end);
            v.fold_knowing(&timely, &parents).unwrap();
            let ended = v.part.end_of(&grant).unwrap();
            assert_eq!((ended.by, ended.cause), (Some(timely.id()), EndCause::RanOut));
            assert!(!v.judge("bob", &power, &Reach::Vault, 0).is_yes());
            let mut knowing = parents.clone();
            knowing.insert(timely.id());
            v.fold_knowing(&timely, &knowing).unwrap();
            assert_eq!(v.part.grant(&grant).unwrap().1, GrantState::Ended);
        }
    }

    #[test]
    fn pass_terminal_states_absorb_retries_and_spends_are_unique() {
        use PassEndReason::*;
        use PassState::{Bound, Ended, Live, Spent, TakenBack};
        #[derive(Clone, Copy, Debug)]
        enum Op {
            Bind(Id, Id),
            Spend(Id, Id),
            Revoke,
            Close(PassEndReason, Moment),
        }
        use Op::*;
        let (a, b) = (id("act 1"), id("act 2"));
        let (home, other) = (id("machine a"), id("machine b"));
        let operations = [
            Bind(a, home), Bind(b, home), Bind(a, other),
            Spend(a, home), Spend(b, home), Spend(a, other),
            Revoke, Close(ForkEnded, Moment(5_000)),
            Close(RanOut, Moment(2_000)), Close(RanOut, Moment(999)),
        ];
        let expected = |state, bound, op| match (state, op) {
            (Spent | TakenBack | Ended | PassState::None, _) => Err(words::PASS_NOT_LIVE),
            (_, Bind(_, machine) | Spend(_, machine)) if machine != home => Err(words::PASS_WRONG_MACHINE),
            (Bound, Spend(act, _)) if bound != Some(act) => Err(words::PASS_BOUND_ELSEWHERE),
            (Live | Bound, Spend(act, _)) => Ok((Spent, Some(act))),
            (Bound, _) => Err(words::PASS_BOUND),
            (Live, Bind(act, _)) => Ok((Bound, Some(act))),
            (Live, Revoke) => Ok((TakenBack, None)),
            (Live, Close(RanOut, now)) if now < Moment(1_000) => Err(words::LAPSE_EARLY),
            (Live, Close(_, _)) => Ok((Ended, None)),
        };
        let run = |trace: [Op; 3]| {
            let mut pass = new_pass();
            let mut spends = 0;
            let mut model = (Live, None);
            for operation in trace {
                let want = expected(model.0, model.1, operation);
                let got = match operation {
                    Bind(act, machine) => pass.bind(act, machine),
                    Spend(act, machine) => pass.spend(act, machine),
                    Revoke => pass.take_back(),
                    Close(reason, now) => pass.end(reason, now),
                };
                match got {
                    Ok(next) => {
                        model = want.unwrap();
                        spends += usize::from(matches!(operation, Spend(..)));
                        pass = next;
                    }
                    Err(error) => assert_eq!(error.word, want.unwrap_err(), "{trace:?}"),
                }
                assert_eq!((pass.state, pass.bound_to), model, "{trace:?}");
                assert!(spends <= 1, "{trace:?}");
            }
        };
        for first in operations {
            for second in operations {
                for third in operations {
                    run([first, second, third]);
                }
            }
        }
    }

    #[test]
    fn projection_tracks_a_refold_in_both_directions_and_then_writes_nothing() {
        let mut v = Vault::new(&["alice", "bob", "carol"]);
        let bob = v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
        let before_carol = v.part.clone();
        v.give("alice", "carol", Some(roles::ADMIN), &[]).unwrap();
        let with_carol = v.part.clone();
        v.take_back("alice", bob).unwrap();
        let at = Place::whole_world(world());
        let (store, mut write) = Store::open_in_memory();
        // Moving backwards must delete Carol's stale row, not just hide it from judgement.
        for (i, part) in [&with_carol, &before_carol, &v.part].into_iter().enumerate() {
            let stamp = Stamp { when: Moment(i as u64 + 1), ..crate::tests_second::stamp() };
            let batch = rows::rewrite_rows_with_deletes(&store.snapshot(), part, &at);
            write.apply(Change::from_batch(batch, &stamp)).unwrap();
            let view = store.snapshot();
            let (read, unreadable) = rows::part_from_rows(&view);
            assert!(unreadable.is_empty());
            assert_eq!(read.all().collect::<Vec<_>>(), part.all().collect::<Vec<_>>());
            assert_eq!(owners(&read, &v.people), owners(part, &v.people));
            assert!(rows::rewrite_rows_with_deletes(&view, part, &at).is_empty());
            for who in ["alice", "bob", "carol"] {
                for power in [powers::WORK, powers::INVITE, powers::VAULT_DELETE] {
                    let verdict = |state| check(&v, state, who, &power, &Reach::Vault);
                    assert_eq!(verdict(&read), verdict(part), "{who} {power} after projection {i}");
                }
            }
        }
    }
}
