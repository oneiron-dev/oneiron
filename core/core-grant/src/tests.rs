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
use core_vault::{ActBody, ActId, SignedAct};
use std::collections::{BTreeMap, BTreeSet};

const P: Purpose = Purpose::new("test.grant");
fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn world() -> Id {
    id("world")
}
fn project(name: &str) -> Place {
    Place { project: Axis::One(id(name)), ..Place::whole_world(world()) }
}
fn set(powers: &[Name]) -> BTreeSet<Name> {
    powers.iter().cloned().collect()
}
fn no_chain() -> ParentChain {
    ParentChain::default()
}

/// A vault in a test: people with keys, Grant's part folded from signed acts, the history so far.
struct Vault {
    ks: Keystore,
    people: PeoplePart,
    keys: BTreeMap<&'static str, (PersonId, KeyHandle)>,
    part: GrantPart,
    table: Value,
    seq: u64,
    history: BTreeSet<ActId>,
    owner_grant: GrantId,
}

impl Vault {
    /// The first name is the first person, Owner of the vault.
    fn new(names: &[&'static str]) -> Vault {
        let mut ks = Keystore::in_memory();
        let mut people = PeoplePart::default();
        let mut keys = BTreeMap::new();
        for n in names {
            let p = PersonId::of(&[n.as_bytes()]);
            let h = ks.generate();
            people.admit(p, PersonKind::Human);
            people.bind_key(p, ks.public(&h).expect("the key was just made"));
            keys.insert(*n, (p, h));
        }
        let mut v = Vault {
            ks,
            people,
            keys,
            part: GrantPart::default(),
            table: default_role_table(),
            seq: 0,
            history: BTreeSet::new(),
            owner_grant: GrantId(id("none yet")),
        };
        let first = v.person(names[0]);
        let act = v.sign(names[0], act_kinds::FIRST_GRANTS, payload(&FirstGrants { first_person: first, defaults: vec![], build_table: [7; 32] }), 1);
        v.fold(&act).expect("the first Grants fold");
        v.owner_grant = GrantId::of(&[&act.id().0.to_stored(), b"owner"]);
        v
    }
    fn person(&self, n: &str) -> PersonId {
        self.keys[n].0
    }
    fn holder(&self, n: &str) -> Holder {
        Holder::person(self.person(n))
    }
    fn sign(&mut self, by: &str, kind: Name, payload: Vec<u8>, at: u64) -> SignedAct {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody {
            vault: None,
            kind,
            payload,
            signer: self.ks.public(&h).expect("a test key"),
            seq: self.seq,
            parents: vec![],
            at: Moment(at),
            actor: None,
        };
        SignedAct::sign(body, &self.ks, &h).expect("a test key signs")
    }
    /// Folds with every earlier act known (one branch).
    fn fold(&mut self, act: &SignedAct) -> Result<(), Refusal> {
        let known = self.history.clone();
        self.fold_knowing(act, &known)
    }
    fn fold_knowing(&mut self, act: &SignedAct, known: &BTreeSet<ActId>) -> Result<(), Refusal> {
        let r = fold_act(&mut self.part, act, &self.people, &self.table, &no_chain(), known);
        self.history.insert(act.id());
        r
    }
    fn give_act(&mut self, by: &str, to: Holder, role: Option<Name>, powers: &[Name], reach: Reach, kind: GrantKind) -> SignedAct {
        let g = Give { holder: to, role, powers: set(powers), reach, kind, line_maxima: BTreeMap::new(), widens: None };
        self.sign(by, act_kinds::GIVE, payload(&g), 10)
    }
    fn give(&mut self, by: &str, to: &str, role: Option<Name>, powers: &[Name]) -> Result<GrantId, Refusal> {
        let to = self.holder(to);
        let act = self.give_act(by, to, role, powers, Reach::Vault, GrantKind::Ordinary);
        self.fold(&act)?;
        Ok(GrantId::of(&[&act.id().0.to_stored()]))
    }
    fn take_back(&mut self, by: &str, grant: GrantId) -> Result<(), Refusal> {
        let act = self.sign(by, act_kinds::TAKE_BACK, payload(&TakeBack { grant }), 20);
        self.fold(&act)
    }
    fn judge(&self, who: &str, power: &Name, at: &Reach, now: u64) -> Verdict {
        judge(&self.holder(who), power, at, &self.part, &self.table, &self.people, &no_chain(), Moment(now))
    }
}

fn word_of(v: Verdict) -> Name {
    match v {
        Verdict::No(r) => r.word,
        Verdict::Yes(a) => panic!("expected a refusal, got a yes under {:?}", a.under),
    }
}

// --- The tables and the declarations -----------------------------------------------------------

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

// --- The role table -----------------------------------------------------------------------------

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

/// GR31 (old-fix property of brief 11): standing that cannot be verified has its own word, apart from standing that is lost.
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
    // The mint of a role is refused.
    let err = v.give("alice", "carol", Some(roles::MEMBER), &[]).unwrap_err();
    assert_eq!(err.word, words::ROLE_TABLE_UNREADABLE);
    // A Grant of a role gives nothing while the table cannot be read...
    assert_eq!(word_of(v.judge("bob", &powers::WORK, &Reach::Vault, 50)), words::ROLE_TABLE_UNREADABLE);
    // ...and the Owner, fixed by structure, is never shut out by it.
    assert!(v.judge("alice", &powers::WORK, &Reach::Vault, 50).is_yes());
}

/// GR17 (old-fix property of brief 11): an Owner is recognised by structure, without relying on any one power such as read.
#[test]
fn a_missing_power_is_a_missing_verb_and_an_owner_holds_every_power() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    assert!(v.judge("bob", &powers::WORK, &Reach::Vault, 50).is_yes());
    assert_eq!(word_of(v.judge("bob", &powers::VAULT_DELETE, &Reach::Vault, 50)), words::MISSING_POWER);
    // An Owner holds every power by structure, a pack's own too.
    let pack_verb = Name::new("mail.message.send");
    match v.judge("alice", &pack_verb, &Reach::At(project("p1")), 50) {
        Verdict::Yes(a) => assert_eq!(a.under[0].basis, Basis::Owner(v.owner_grant)),
        Verdict::No(r) => panic!("{r}"),
    }
    assert!(is_owner(v.person("alice"), &v.part, &v.people));
    assert!(!is_owner(v.person("bob"), &v.part, &v.people));
}

// --- GR ------------------------------------------------------------------------------------------

#[test]
fn gr_3_a_take_back_is_never_undone_by_a_give_made_without_knowing_of_it() {
    // Branch point: alice (Owner) has made bob an Admin; dave is an Admin too.
    let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
    let bob_admin = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    v.give("alice", "dave", Some(roles::ADMIN), &[]).unwrap();
    let base = v.history.clone();

    // On one branch alice takes bob's Admin back; on another, not knowing, bob makes carol a Member
    // (a use of the Grant taken back) and dave gives bob Admin again (a give of the same powers).
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: bob_admin }), 20);
    let carol = v.holder("carol");
    let use_of_taken = v.give_act("bob", carol, Some(roles::MEMBER), &[], Reach::Vault, GrantKind::Ordinary);
    let bob = v.holder("bob");
    let regive = v.give_act("dave", bob, Some(roles::ADMIN), &[], Reach::Vault, GrantKind::Ordinary);

    // Order one: the take-back is folded first. Both concurrent gives count for nothing.
    let mut first = v.part.clone();
    let fold_first = |part: &mut GrantPart, act: &SignedAct| fold_act(part, act, &v.people, &v.table, &no_chain(), &base);
    fold_first(&mut first, &take).unwrap();
    // Bob held his Admin at the use's own parents (its authority is judged there), and the take-back
    // he had not seen reaches the use as a whole: each give folds into an entry that take-back ends,
    // as in order two (lead's word b11-3-2).
    fold_first(&mut first, &use_of_taken).unwrap();
    fold_first(&mut first, &regive).unwrap();
    for give in [&use_of_taken, &regive] {
        let id = GrantId::of(&[&give.id().0.to_stored()]);
        assert_eq!(first.end_of(&id).map(|e| (e.by, e.cause)), Some((Some(take.id()), EndCause::ReachedByEnd)));
    }

    // Order two: the gives are folded first; when the take-back meets them it ends them.
    v.fold_knowing(&use_of_taken, &base).unwrap();
    v.fold_knowing(&regive, &base).unwrap();
    assert!(v.judge("carol", &powers::WORK, &Reach::Vault, 50).is_yes());
    v.fold_knowing(&take, &base).unwrap();
    assert_eq!(first, v.part, "one state in both orders");
    assert_eq!(word_of(v.judge("carol", &powers::WORK, &Reach::Vault, 50)), words::MISSING_POWER);
    assert_eq!(word_of(v.judge("bob", &powers::INVITE, &Reach::Vault, 50)), words::MISSING_POWER);

    // A give that knew of the take-back stands.
    let known = v.history.clone();
    let after = v.give_act("dave", bob, Some(roles::ADMIN), &[], Reach::Vault, GrantKind::Ordinary);
    v.fold_knowing(&after, &known).unwrap();
    assert!(v.judge("bob", &powers::INVITE, &Reach::Vault, 50).is_yes());
}

/// GR3, GR4 (old-fix properties of brief 11): a holder never widens its own standing; only a new authorised give widens.
#[test]
fn gr_4_nobody_widens_their_own_grant() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob_admin = v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    assert_eq!(v.give("bob", "bob", None, &[powers::ERASE]).unwrap_err().word, words::OWN_WIDENING);
    let bob = v.holder("bob");
    let widen = |by: &str, v: &mut Vault| {
        let g = Give {
            holder: bob,
            role: Some(roles::DEPUTY),
            powers: BTreeSet::new(),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: Some(bob_admin),
        };
        let act = v.sign(by, act_kinds::GIVE, payload(&g), 30);
        v.fold(&act)
    };
    assert_eq!(widen("bob", &mut v).unwrap_err().word, words::OWN_WIDENING);
    widen("alice", &mut v).unwrap();
    let (g, state) = v.part.grant(&bob_admin).unwrap();
    assert_eq!((g.role.clone(), state), (Some(roles::DEPUTY), GrantState::Standing), "the wider Grant replaces the row and keeps its id");
}

/// GR17, GR18 (old-fix properties of brief 11): every proven live Owner counts, a co-Owner too, and the vault is never left without one.
#[test]
fn gr_5_the_last_owner_can_never_be_removed() {
    let mut v = Vault::new(&["alice", "bob"]);
    let alice_owner = v.owner_grant;
    assert_eq!(v.take_back("alice", alice_owner).unwrap_err().word, words::LAST_OWNER);
    assert!(would_leave_no_owner(v.person("alice"), &v.part, &v.people));

    // Two Owners each remove the other on two branches of the log.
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

/// GR21 (old-fix property of brief 11): repeating a take-back writes nothing; the first take-back's act stays the receipt.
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
    let day: u64 = 24 * 60 * 60 * 1000;
    // An ordinary Grant has no field for an end; a lapse of one is refused.
    let ordinary = v.give("bob", "carol", None, &[powers::WORK]).unwrap();
    let lapse = v.sign("bob", act_kinds::LAPSE, payload(&Lapse { grant: ordinary }), 1_000 * day);
    assert_eq!(v.fold(&lapse).unwrap_err().word, words::END_NOT_ALLOWED);
    // A Delegate's Grant ends at the end its giver writes, however far: the core sets no ceiling.
    let far = v.give_act("bob", carol, None, &[powers::WORK], Reach::Vault, GrantKind::Delegate { ends: Moment(10 + 1_000 * day) });
    v.fold(&far).unwrap();
    let ends = Moment(10 + 30 * day);
    let delegate = v.give_act("bob", carol, None, &[powers::READ], Reach::Vault, GrantKind::Delegate { ends });
    v.fold(&delegate).unwrap();
    let delegate = GrantId::of(&[&delegate.id().0.to_stored()]);
    assert!(v.judge("carol", &powers::READ, &Reach::Vault, ends.0 - 1).is_yes());
    // This machine's clock past the end: the Grant no longer counts here, before any entry.
    assert_eq!(word_of(v.judge("carol", &powers::READ, &Reach::Vault, ends.0)), words::MISSING_POWER);
    // The entry is written only after the end, and then the Grant is ended for every reader,
    // so a clock set back does not revive it.
    assert!(!lapse_due(&v.part, &delegate, Moment(ends.0 - 1)));
    assert!(lapse_due(&v.part, &delegate, ends), "the Gate writes the entry, or folds an arrived one, from now on");
    let early = v.sign("bob", act_kinds::LAPSE, payload(&Lapse { grant: delegate }), ends.0 - 1);
    assert_eq!(v.fold(&early).unwrap_err().word, words::LAPSE_EARLY);
    let entry = v.sign("bob", act_kinds::LAPSE, payload(&Lapse { grant: delegate }), ends.0);
    v.fold(&entry).unwrap();
    assert_eq!(v.part.grant(&delegate).unwrap().1, GrantState::Ended);
    assert_eq!(word_of(v.judge("carol", &powers::READ, &Reach::Vault, 0)), words::MISSING_POWER);
}

/// GR19 (old-fix property of brief 11): an operator acts in a customer's vault only under the support Grant an Owner there gave.
#[test]
fn gr_9_a_support_grant_is_an_owners_and_ends_at_its_deadline() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let operator = Holder::machine(id("our host's machine"));
    let deadline = Moment(5_000);
    let by_admin = v.give_act("bob", operator, None, &[powers::READ], Reach::Vault, GrantKind::Support { ends: deadline });
    assert_eq!(v.fold(&by_admin).unwrap_err().word, words::OWNER_ONLY);
    let by_owner = v.give_act("alice", operator, None, &[powers::READ], Reach::Vault, GrantKind::Support { ends: deadline });
    v.fold(&by_owner).unwrap();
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
    // A build's default traces to the build.
    let steward = DefaultLine { holder: Holder::pack(id("dreamer")), role: Some(roles::STEWARD), powers: BTreeSet::new(), reach: Reach::Vault };
    let (part, _) = rows::first_commit(v.person("alice"), vec![steward], [9; 32], &Place::whole_world(world()), id("receipt 1"), &v.people).unwrap();
    let dreamer = part.standing_of(&Holder::pack(id("dreamer")))[0];
    assert_eq!(dreamer.giver, Giver::Build { table: [9; 32] });
    assert_eq!(chain_to_owner(&part, dreamer.id).unwrap(), vec![dreamer.id]);
    // A build never makes an Owner.
    let owner_line = DefaultLine { holder: Holder::pack(id("x")), role: Some(roles::OWNER), powers: BTreeSet::new(), reach: Reach::Vault };
    let err = rows::first_commit(v.person("alice"), vec![owner_line], [9; 32], &Place::whole_world(world()), id("r"), &v.people).unwrap_err();
    assert_eq!(err.word, words::OWNER_BY_STRUCTURE);
}

// --- Giving, narrowing, holders ------------------------------------------------------------------

#[test]
fn giving_needs_someone_who_holds_what_is_given_and_a_delegate_cannot_pass_it_on() {
    let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
    v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
    assert_eq!(v.give("bob", "carol", None, &[powers::WORK]).unwrap_err().word, words::GIVER_LACKS_POWER);
    v.give("alice", "carol", Some(roles::ADMIN), &[]).unwrap();
    assert_eq!(v.give("carol", "dave", None, &[powers::ERASE]).unwrap_err().word, words::GIVER_LACKS_POWER);
    assert_eq!(v.give("carol", "dave", Some(roles::OWNER), &[]).unwrap_err().word, words::OWNER_ONLY);
    // A Delegate holding `grant.give` by name still cannot pass anything on.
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
    let act = v.sign("alice", act_kinds::NARROW, payload(&n), 60);
    v.fold(&act).unwrap();
    let delegate = GrantId::of(&[&d.id().0.to_stored()]);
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
    let g = GrantId::of(&[&at_p1.id().0.to_stored()]);
    let chain = ParentChain { ancestors: vec![(0, sub), (1, p1), (1, p2)] };
    let j = |v: &Vault, p: &Name| judge(&bob, p, &Reach::At(sub), &v.part, &v.table, &v.people, &chain, Moment(50));
    assert!(j(&v, &powers::WORK).is_yes(), "authority at a parent reaches into the sub-project");
    assert!(!judge(&bob, &powers::WORK, &Reach::At(p2), &v.part, &v.table, &v.people, &no_chain(), Moment(50)).is_yes());
    // The other parent narrows: the strictest along the chain wins in the sub-project.
    let n = Narrow { grant: g, at: Reach::At(p2), removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    let act = v.sign("alice", act_kinds::NARROW, payload(&n), 60);
    v.fold(&act).unwrap();
    assert_eq!(word_of(j(&v, &powers::WORK)), words::MISSING_POWER);
    assert!(j(&v, &powers::READ).is_yes());
    assert!(judge(&bob, &powers::WORK, &Reach::At(p1), &v.part, &v.table, &v.people, &no_chain(), Moment(50)).is_yes());
}

#[test]
fn an_act_for_a_caller_by_a_pack_runs_under_the_strictest_of_both() {
    let mut v = Vault::new(&["alice", "bob"]);
    let line = id("line: model credit");
    let pack = Holder::pack(id("mail pack"));
    let give = |v: &mut Vault, to: Holder, most: u64| {
        let g = Give {
            holder: to,
            role: None,
            powers: set(&[powers::WORK]),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: [(line, most)].into(),
            widens: None,
        };
        let act = v.sign("alice", act_kinds::GIVE, payload(&g), 10);
        v.fold(&act).unwrap();
    };
    let bob = v.holder("bob");
    give(&mut v, bob, 5);
    let both = |v: &Vault| judge_all(&[bob, pack], &powers::WORK, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert_eq!(word_of(both(&v)), words::MISSING_POWER, "the pack holds nothing yet");
    give(&mut v, pack, 10);
    match both(&v) {
        Verdict::Yes(a) => {
            assert_eq!(a.under.len(), 2);
            assert_eq!(a.line_maxima.get(&line), Some(&5), "the lowest maximum on the line");
        }
        Verdict::No(r) => panic!("{r}"),
    }
}

#[test]
fn a_line_maximum_is_carried_and_never_widened_by_a_give() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    let line = id("line: cash");
    let bob = v.holder("bob");
    let carol = v.holder("carol");
    let give = |v: &mut Vault, by: &str, to: Holder, powers: &[Name], maxima: BTreeMap<Id, u64>| {
        let g = Give { holder: to, role: None, powers: set(powers), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: maxima, widens: None };
        let act = v.sign(by, act_kinds::GIVE, payload(&g), 10);
        v.fold(&act)
    };
    give(&mut v, "alice", bob, &[powers::GIVE, powers::WORK], [(line, 100)].into()).unwrap();
    assert_eq!(give(&mut v, "bob", carol, &[powers::WORK], [(line, 200)].into()).unwrap_err().word, words::LINE_MAXIMUM_WIDER);
    assert_eq!(give(&mut v, "bob", carol, &[powers::WORK], BTreeMap::new()).unwrap_err().word, words::LINE_MAXIMUM_WIDER);
    give(&mut v, "bob", carol, &[powers::WORK], [(line, 50)].into()).unwrap();
    match v.judge("carol", &powers::WORK, &Reach::Vault, 50) {
        Verdict::Yes(a) => assert_eq!(a.line_maxima.get(&line), Some(&50)),
        Verdict::No(r) => panic!("{r}"),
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
    let act = v.sign("bob", act_kinds::OWN_DATA_GIVE, payload(&OwnDataGive { holder: alice, powers: set(std::slice::from_ref(&voice)), reach: Reach::Vault }), 10);
    v.fold(&act).unwrap();
    let yes = GrantId::of(&[&act.id().0.to_stored()]);
    assert_eq!(v.part.own_data_grant(&yes).unwrap().0.about, bob, "the giver is the person the data is about");
    assert!(j(&v, &alice).is_yes());
    // Taking it back is the person's (or the holder's); an Owner who is neither cannot.
    assert_eq!(v.take_back("carol", yes).unwrap_err().word, words::OWN_DATA_NOT_THEIRS);
    v.take_back("bob", yes).unwrap();
    assert_eq!(word_of(j(&v, &alice)), words::OWN_DATA_NOT_THEIRS);
}

/// GR10 (old-fix property of brief 11): a guest Grant's reach is inside its pact's signed ceiling.
#[test]
fn a_guest_grant_lives_in_its_pact_and_never_widens_the_host_vault() {
    let mut v = Vault::new(&["alice", "bob"]);
    v.give("alice", "bob", Some(roles::ADMIN), &[]).unwrap();
    let peer = id("other vault");
    let by_admin = v.sign("bob", act_kinds::PACT_MAKE, payload(&PactMake { peer_vault: peer }), 10);
    assert_eq!(v.fold(&by_admin).unwrap_err().word, words::OWNER_ONLY);
    let make = v.sign("alice", act_kinds::PACT_MAKE, payload(&PactMake { peer_vault: peer }), 10);
    v.fold(&make).unwrap();
    let pact = PactId::of(&[&make.id().0.to_stored()]);
    let guest = id("guest of the other vault");
    let room = project("shared");
    let gg = GuestGive { pact, guest, powers: [GuestPower::Read].into(), place: room };
    let act = v.sign("alice", act_kinds::GUEST_GIVE, payload(&gg), 11);
    v.fold(&act).unwrap();
    assert!(judge_guest(pact, guest, GuestPower::Read, &room, &v.part).is_ok());
    assert!(judge_guest(pact, guest, GuestPower::Propose, &room, &v.part).is_err());
    // The vault's judgement never reads the guest namespace.
    let as_person = Holder { kind: HolderKind::Person, id: guest };
    let vault_judge = judge(&as_person, &powers::READ, &Reach::At(room), &v.part, &v.table, &v.people, &no_chain(), Moment(50));
    assert!(!vault_judge.is_yes());
    let end = v.sign("alice", act_kinds::PACT_END, payload(&PactEnd { pact }), 12);
    v.fold(&end).unwrap();
    assert_eq!(judge_guest(pact, guest, GuestPower::Read, &room, &v.part).unwrap_err().word, words::PACT_NOT_STANDING);
}

/// GR8, GR26 (old-fix properties of brief 11): a Grant stands only while its holder stands; what is left of a person who is out is inert history and confers nothing.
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

// --- OP: the one-time pass -----------------------------------------------------------------------

fn pass_store() -> (Store, core_store::WriteHandle, Pass, Stamp, Place) {
    let (store, mut write) = Store::open_in_memory();
    let vault_place = Place::whole_world(world());
    let pass = Pass::make(
        PassId::of(&[b"pass 1"]),
        Holder::person(PersonId::of(&[b"bob"])),
        powers::VAULT_DELETE,
        Reach::Vault,
        id("the exact effect"),
        id("machine a"),
        Some(Moment(1_000)),
        Some(id("fork")),
    )
    .unwrap();
    let stamp = Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id("machine a") };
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
    // And from the new moment the pass is no longer live.
    let err = spend_pass(&store.snapshot(), pass.id, id("act 2"), id("machine a")).unwrap_err();
    assert_eq!(err.word, words::PASS_NOT_LIVE);
}

#[test]
fn op_2_a_spent_taken_back_or_ended_pass_never_lives_again() {
    let (store, mut write, pass, stamp, vault_place) = pass_store();
    write.apply(Change::from_batch(spend_pass(&store.snapshot(), pass.id, id("act 1"), id("machine a")).unwrap(), &stamp)).unwrap();
    let view = store.snapshot();
    assert_eq!(make_pass(&view, &pass, &vault_place).unwrap_err().word, words::PASS_EXISTS, "a replayed make");
    let spent = rows::part_from_rows(&view).0.pass(&pass.id).cloned().expect("the row reads");
    assert_eq!(spent.take_back().unwrap_err().word, words::PASS_NOT_LIVE);
    assert_eq!(end_pass(&view, pass.id, PassEndReason::RanOut, Moment(5_000)).unwrap_err().word, words::PASS_NOT_LIVE);
    // A part that still holds the pass live never writes it back over the spent row.
    let (mut stale, _) = rows::part_from_rows(&view);
    stale.passes.insert(pass.id, pass.clone());
    assert!(rows::rewrite_rows(&view, &stale, &vault_place).is_empty());
    // A pass that ran out is ended only on this machine's clock past its end.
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

/// GR13 (old-fix property of brief 11): a pass gives only what it binds, for its named holder and act, and is refused for any other.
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
    let by_member = v.sign("bob", act_kinds::PASS_MAKE, payload(&make), 10);
    assert_eq!(v.fold(&by_member).unwrap_err().word, words::MISSING_POWER, "made only on a holder's yes");
    let act = v.sign("alice", act_kinds::PASS_MAKE, payload(&make), 10);
    v.fold(&act).unwrap();
    let pass = PassId::of(&[&act.id().0.to_stored()]);
    let spend = |v: &mut Vault, a: &str| {
        let act = v.sign("alice", act_kinds::PASS_SPEND, payload(&PassUse { pass, act: id(a), machine: id("machine a") }), 11);
        v.fold(&act)
    };
    spend(&mut v, "act 1").unwrap();
    assert_eq!(spend(&mut v, "act 2").unwrap_err().word, words::PASS_NOT_LIVE);
}

// --- Start C: rows of one machine ----------------------------------------------------------------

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
    // A later act on this one machine: the same rule, and a batch of rows.
    let give = Give {
        holder: Holder::person(bob),
        role: Some(roles::MEMBER),
        powers: BTreeSet::new(),
        reach: Reach::Vault,
        kind: GrantKind::Ordinary,
        line_maxima: BTreeMap::new(),
        widens: None,
    };
    let view = store.snapshot();
    let (next, batch) = rows::apply_on_one_machine(
        &view,
        &read,
        Some(alice),
        &act_kinds::GIVE,
        &payload(&give),
        id("receipt 2"),
        Moment(2),
        &people,
        &default_role_table(),
        &no_chain(),
        &vault_place,
    )
    .unwrap();
    write.apply(Change::from_batch(batch, &stamp)).unwrap();
    let (read, _) = rows::part_from_rows(&store.snapshot());
    assert_eq!(read, next);
    let v = judge(&Holder::person(bob), &powers::WORK, &Reach::Vault, &read, &default_role_table(), &people, &no_chain(), Moment(3));
    assert!(v.is_yes());
    // The first Grants are given once.
    let again = rows::apply_on_one_machine(
        &store.snapshot(),
        &read,
        Some(alice),
        &act_kinds::FIRST_GRANTS,
        &payload(&FirstGrants { first_person: bob, defaults: vec![], build_table: [1; 32] }),
        id("receipt 3"),
        Moment(3),
        &people,
        &default_role_table(),
        &no_chain(),
        &vault_place,
    );
    assert_eq!(again.unwrap_err().word, words::FIRST_GRANTS_TWICE);
}

#[test]
fn house_room_sync_grants_talk_powers_deduplicates_and_does_not_shadow_member_role() {
    let mut v = Vault::new(&["owner"]);
    let agent = PersonId::of(&[b"agent"]);
    v.people.admit(agent, core_people::PersonKind::Agent);
    let root = Place::whole_world(world());
    let child = Place {
        relationship: Axis::One(id("child-work")),
        ..root
    };
    let room = id("house-room");
    v.part.sync_house_room_grants(Some((room, root)), &[agent]);

    // Exactly one standing role-free Talk Grant at At(root).
    let holder = Holder::person(agent);
    let standing = v.part.standing_of(&holder);
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].role, None);
    assert_eq!(standing[0].reach, Reach::At(root));
    let expected: BTreeSet<Name> = [fold::HOUSE_ROOM_TALK_READ, fold::HOUSE_ROOM_TALK_POST]
        .into_iter()
        .collect();
    assert_eq!(standing[0].powers, expected);
    assert!(v.part.is_house_room_grant(&standing[0].id));
    assert!(
        judge(
            &holder,
            &fold::HOUSE_ROOM_TALK_READ,
            &Reach::At(root),
            &v.part,
            &v.table,
            &v.people,
            &no_chain(),
            Moment(10),
        )
        .is_yes()
    );
    assert!(
        judge(
            &holder,
            &fold::HOUSE_ROOM_TALK_POST,
            &Reach::At(root),
            &v.part,
            &v.table,
            &v.people,
            &no_chain(),
            Moment(10),
        )
        .is_yes()
    );
    assert!(
        !judge(
            &holder,
            &powers::READ,
            &Reach::At(root),
            &v.part,
            &v.table,
            &v.people,
            &no_chain(),
            Moment(10),
        )
        .is_yes()
    );

    // An explicit role Grant at a child place is returned ahead of the house-room Grant,
    // so Check-in evaluates the child place under the role rather than role=None.
    let act_child = v.give_act(
        "owner",
        holder,
        Some(roles::MEMBER),
        &[],
        Reach::At(child),
        GrantKind::Ordinary,
    );
    v.fold(&act_child).unwrap();
    let child_gid = GrantId::of(&[&act_child.id().0.to_stored()]);
    v.part.sync_house_room_grants(Some((room, root)), &[agent]);
    let role_table_with_talk = {
        let mut presets = BTreeMap::new();
        presets.insert(
            roles::MEMBER,
            [fold::HOUSE_ROOM_TALK_POST].into_iter().collect(),
        );
        with_presets(default_role_table(), &presets)
    };
    let verdict = judge(
        &holder,
        &fold::HOUSE_ROOM_TALK_POST,
        &Reach::At(child),
        &v.part,
        &role_table_with_talk,
        &v.people,
        &no_chain(),
        Moment(12),
    )
    .into_result()
    .expect("allowed at child");
    assert_eq!(verdict.under[0].basis, Basis::Grant(child_gid));

    // When an explicit role-free Grant covers both Talk powers at At(root), no duplicate is added.
    let act_root = v.give_act(
        "owner",
        holder,
        None,
        &[fold::HOUSE_ROOM_TALK_READ, fold::HOUSE_ROOM_TALK_POST],
        Reach::At(root),
        GrantKind::Ordinary,
    );
    v.fold(&act_root).unwrap();
    v.part.sync_house_room_grants(Some((room, root)), &[agent]);
    let root_standing: Vec<_> = v
        .part
        .standing_of(&holder)
        .into_iter()
        .filter(|g| g.reach == Reach::At(root))
        .collect();
    assert_eq!(root_standing.len(), 1);
    assert!(!v.part.is_house_room_grant(&root_standing[0].id));

    // Removing the agent from members clears any derived house-room Grant immediately.
    let other = PersonId::of(&[b"other-agent"]);
    v.people.admit(other, core_people::PersonKind::Agent);
    v.part.sync_house_room_grants(Some((room, root)), &[other]);
    assert_eq!(v.part.standing_of(&Holder::person(other)).len(), 1);
    v.part.sync_house_room_grants(Some((room, root)), &[]);
    assert!(v.part.standing_of(&Holder::person(other)).is_empty());
}

#[path = "tests_for_another.rs"]
mod tests_for_another;
#[path = "tests_give_ends.rs"]
mod tests_give_ends;
#[path = "tests_pact.rs"]
mod tests_pact;

mod replay_properties {
    use super::*;
    use crate::role_table::powers;

    const PERMS3: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

    #[test]
    fn independent_take_backs_commute_and_a_known_repeat_writes_nothing() {
        let mut v = Vault::new(&["alice", "bob", "carol", "dave"]);
        let bob_g = v.give("alice", "bob", Some(roles::MEMBER), &[]).unwrap();
        let carol_g = v.give("alice", "carol", Some(roles::ADMIN), &[]).unwrap();
        let dave_g = v.give("alice", "dave", Some(roles::MEMBER), &[]).unwrap();
        let base_part = v.part.clone();
        let base = v.history.clone();
        let t_bob = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: bob_g }), 20);
        let t_carol = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: carol_g }), 20);
        let t_dave = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: dave_g }), 20);
        let t_bob_dup = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: bob_g }), 20);
        let ends = [&t_bob, &t_carol, &t_dave];
        let targets = [bob_g, carol_g, dave_g];
        let mut reference: Option<GrantPart> = None;
        for p in PERMS3 {
            let mut part = base_part.clone();
            for act in p.map(|i| ends[i]) {
                fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &base)
                    .expect("each independent take-back folds");
            }
            match &reference {
                Some(r) => assert_eq!(&part, r, "every order reaches one state (perm {p:?})"),
                None => reference = Some(part.clone()),
            }
            let check = |who: &str, power: &Name, yes: bool| {
                let got =
                    judge(&v.holder(who), power, &Reach::Vault, &part, &v.table, &v.people, &no_chain(), Moment(50));
                assert_eq!(got.is_yes(), yes, "{who} {power} perm {p:?}");
                if !yes {
                    assert_eq!(word_of(got), words::MISSING_POWER, "{who} {power} perm {p:?}");
                }
            };
            for power in [&powers::WORK, &powers::INVITE, &powers::VAULT_DELETE] {
                check("alice", power, true);
                check("bob", power, false);
                check("carol", power, false);
                check("dave", power, false);
            }
            for i in 0..3 {
                let ended = part.end_of(&targets[i]).expect("taken back");
                assert_eq!((ended.by, ended.cause), (Some(ends[i].id()), EndCause::TakenBack), "perm {p:?}");
                assert_eq!(part.grant(&targets[i]).unwrap().1, GrantState::Ended);
            }
            assert_eq!(part.grant(&v.owner_grant).unwrap().1, GrantState::Standing);
            // The duplicate knows of bob's first take-back: it folds and writes nothing.
            let mut knowing = base.clone();
            knowing.insert(t_bob.id());
            let before = part.clone();
            fold_act(&mut part, &t_bob_dup, &v.people, &v.table, &no_chain(), &knowing)
                .expect("the knowing duplicate folds");
            assert_eq!(part, before, "perm {p:?}: the second take-back writes nothing");
        }
    }

    // The two lowerings refer to the same base. Neither saw the other.
    #[test]
    fn concurrent_narrowings_meet_by_reach_and_line_minimum() {
        let mut v = Vault::new(&["alice", "bob"]);
        let line = id("line: narrow");
        let bob = v.holder("bob");
        let give = Give {
            holder: bob,
            role: None,
            powers: set(&[powers::WORK, powers::READ, powers::INVITE]),
            reach: Reach::Vault,
            kind: GrantKind::Ordinary,
            line_maxima: [(line, 100)].into(),
            widens: None,
        };
        let act = v.sign("alice", act_kinds::GIVE, payload(&give), 10);
        v.fold(&act).unwrap();
        let gid = GrantId::of(&[&act.id().0.to_stored()]);
        let base_part = v.part.clone();
        let base = v.history.clone();
        let (p1, p2) = (project("p1"), project("p2"));
        let n1 =
            Narrow { grant: gid, at: Reach::Vault, removes: set(&[powers::WORK]), lower_maxima: [(line, 50)].into() };
        let n2 =
            Narrow { grant: gid, at: Reach::At(p1), removes: set(&[powers::READ]), lower_maxima: [(line, 20)].into() };
        let n3 = Narrow {
            grant: gid,
            at: Reach::Vault,
            removes: set(&[powers::WORK, powers::INVITE]),
            lower_maxima: BTreeMap::new(),
        };
        let a1 = v.sign("alice", act_kinds::NARROW, payload(&n1), 30);
        let a2 = v.sign("alice", act_kinds::NARROW, payload(&n2), 30);
        let a3 = v.sign("alice", act_kinds::NARROW, payload(&n3), 30);
        let acts = [&a1, &a2, &a3];
        let expected: BTreeSet<_> = [&n1, &n2, &n3].into_iter().map(|n| (n.at, n.removes.clone())).collect();
        for p in PERMS3 {
            let mut part = base_part.clone();
            for act in p.map(|i| acts[i]) {
                fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &base)
                    .expect("each concurrent narrowing folds");
            }
            let (g, state) = part.grant(&gid).expect("the narrowed Grant");
            assert_eq!(state, GrantState::Standing);
            assert_eq!(g.line_maxima.get(&line), Some(&20), "perm {p:?}: the least lowering");
            assert_eq!(g.narrowings.len(), expected.len());
            let got: BTreeSet<_> = g.narrowings.iter().map(|n| (n.at, n.removes.clone())).collect();
            assert_eq!(got, expected, "perm {p:?}: every narrowing kept, none duplicated or lost");
            let judge_at =
                |at: &Reach, power: &Name| judge(&bob, power, at, &part, &v.table, &v.people, &no_chain(), Moment(50));
            assert!(!judge_at(&Reach::Vault, &powers::WORK).is_yes(), "perm {p:?}");
            assert!(!judge_at(&Reach::At(p1), &powers::WORK).is_yes(), "a Vault narrowing reaches the project");
            assert!(!judge_at(&Reach::Vault, &powers::INVITE).is_yes(), "perm {p:?}");
            assert!(judge_at(&Reach::Vault, &powers::READ).is_yes(), "the project narrowing does not reach the Vault");
            assert!(!judge_at(&Reach::At(p1), &powers::READ).is_yes(), "perm {p:?}");
            assert!(judge_at(&Reach::At(p2), &powers::READ).is_yes(), "nor a sibling project");
            match judge_at(&Reach::Vault, &powers::READ) {
                Verdict::Yes(a) => {
                    assert_eq!(a.line_maxima.get(&line), Some(&20), "the judged maximum is the least lowering")
                }
                Verdict::No(r) => panic!("{r}"),
            }
        }
    }

    #[test]
    fn lapse_and_judgement_agree_at_the_deadline_and_do_not_revive_on_clock_rollback() {
        let mut v = Vault::new(&["alice", "bob"]);
        let bob = v.holder("bob");
        let cases: Vec<(GrantKind, Name, Option<u64>)> = vec![
            (GrantKind::Ordinary, powers::READ, None),
            (GrantKind::OrdinaryEnding { end: EndChoice::At(Moment(100)) }, powers::WORK, Some(100)),
            (GrantKind::OrdinaryEnding { end: EndChoice::Never }, powers::INVITE, None),
            (GrantKind::Delegate { ends: Moment(100) }, powers::DELETE_OWN, Some(100)),
            (GrantKind::Support { ends: Moment(100) }, powers::ARCHIVE, Some(100)),
            (GrantKind::ComputePermit { ends: Moment(100) }, powers::ERASE, Some(100)),
        ];
        let mut gids = Vec::new();
        for (kind, power, _) in &cases {
            let act = v.give_act("alice", bob, None, std::slice::from_ref(power), Reach::Vault, *kind);
            v.fold(&act).unwrap();
            gids.push(GrantId::of(&[&act.id().0.to_stored()]));
        }
        // An end left to the vault is refused at the give: it is written at the give or not at all.
        let def_act = v.give_act(
            "alice",
            bob,
            None,
            &[powers::WORK],
            Reach::Vault,
            GrantKind::OrdinaryEnding { end: EndChoice::Default },
        );
        let def_gid = GrantId::of(&[&def_act.id().0.to_stored()]);
        let mut part = v.part.clone();
        let err = fold_act(&mut part, &def_act, &v.people, &v.table, &no_chain(), &v.history).unwrap_err();
        assert_eq!(err.word, words::END_NOT_ALLOWED);
        assert!(part.grant(&def_gid).is_none(), "the refused give lands no Grant");
        for (i, (kind, _, ends)) in cases.iter().enumerate() {
            assert_eq!(v.part.grant(&gids[i]).unwrap().0.kind.ends(), (*ends).map(Moment), "case {i} {kind:?}");
        }
        for now in [0u64, 99, 100, 101, u64::MAX] {
            for (i, (_, power, ends)) in cases.iter().enumerate() {
                let due = ends.is_some_and(|e| now >= e);
                assert_eq!(lapse_due(&v.part, &gids[i], Moment(now)), due, "case {i} now {now}");
                assert_eq!(
                    judge(&bob, power, &Reach::Vault, &v.part, &v.table, &v.people, &no_chain(), Moment(now)).is_yes(),
                    !due,
                    "case {i} now {now}: the judgement stops at the end, on this machine's clock"
                );
            }
        }
        for (i, (_, power, ends)) in cases.iter().enumerate() {
            match *ends {
                Some(end) => {
                    let early = v.sign("alice", act_kinds::LAPSE, payload(&Lapse { grant: gids[i] }), end - 1);
                    let mut part = v.part.clone();
                    let err = fold_act(&mut part, &early, &v.people, &v.table, &no_chain(), &v.history).unwrap_err();
                    assert_eq!(err.word, words::LAPSE_EARLY, "case {i}");
                    assert_eq!(part.grant(&gids[i]).unwrap().1, GrantState::Standing, "an early lapse writes nothing");
                    let timely = v.sign("alice", act_kinds::LAPSE, payload(&Lapse { grant: gids[i] }), end);
                    fold_act(&mut part, &timely, &v.people, &v.table, &no_chain(), &v.history).unwrap();
                    let ended = part.end_of(&gids[i]).expect("lapsed");
                    assert_eq!((ended.by, ended.cause), (Some(timely.id()), EndCause::RanOut), "case {i}");
                    assert!(
                        !judge(&bob, power, &Reach::Vault, &part, &v.table, &v.people, &no_chain(), Moment(0)).is_yes(),
                        "case {i}: a clock set back does not revive a lapsed Grant"
                    );
                    let mut knowing = v.history.clone();
                    knowing.insert(timely.id());
                    fold_act(&mut part, &timely, &v.people, &v.table, &no_chain(), &knowing)
                        .expect("the same entry again");
                    assert_eq!(
                        part.grant(&gids[i]).unwrap().1,
                        GrantState::Ended,
                        "case {i}: refolding the lapse changes nothing"
                    );
                }
                None => {
                    let never = v.sign("alice", act_kinds::LAPSE, payload(&Lapse { grant: gids[i] }), u64::MAX);
                    let mut part = v.part.clone();
                    let err = fold_act(&mut part, &never, &v.people, &v.table, &no_chain(), &v.history).unwrap_err();
                    assert_eq!(err.word, words::END_NOT_ALLOWED, "case {i}: an endless Grant never runs out");
                }
            }
        }
    }

    // All 10^3 length-three traces include every two-step transition followed by every retry.
    #[test]
    fn pass_terminal_states_absorb_retries_and_spends_are_unique() {
        #[derive(Clone, Debug, PartialEq)]
        enum Model {
            Live,
            Bound(Id),
            Spent(Id),
            TakenBack,
            Ended,
        }
        let (a1, a2) = (id("act 1"), id("act 2"));
        let (ma, mb) = (id("machine a"), id("machine b"));
        let fresh = || {
            Pass::make(
                PassId::of(&[b"seq pass"]),
                Holder::person(PersonId::of(&[b"bob"])),
                powers::VAULT_DELETE,
                Reach::Vault,
                id("effect"),
                ma,
                Some(Moment(1_000)),
                Some(id("fork")),
            )
            .expect("a live pass")
        };
        let expected = |m: &Model| match m {
            Model::Live => (PassState::Live, None),
            Model::Bound(x) => (PassState::Bound, Some(*x)),
            Model::Spent(x) => (PassState::Spent, Some(*x)),
            Model::TakenBack => (PassState::TakenBack, None),
            Model::Ended => (PassState::Ended, None),
        };
        // Ops: 0 bind a1, 1 bind a2, 2 bind a1 on the wrong machine, 3 spend a1, 4 spend a2,
        // 5 spend a1 on the wrong machine, 6 take back, 7 end (fork ended), 8 end (ran out,
        // timely), 9 end (ran out, early).
        let step = |m: &Model, op: usize| -> (Model, Option<Name>) {
            match m {
                Model::Live => match op {
                    0 => (Model::Bound(a1), None),
                    1 => (Model::Bound(a2), None),
                    2 | 5 => (m.clone(), Some(words::PASS_WRONG_MACHINE)),
                    3 => (Model::Spent(a1), None),
                    4 => (Model::Spent(a2), None),
                    6 => (Model::TakenBack, None),
                    7 | 8 => (Model::Ended, None),
                    _ => (m.clone(), Some(words::LAPSE_EARLY)),
                },
                Model::Bound(x) => match op {
                    0 | 1 => (m.clone(), Some(words::PASS_BOUND)),
                    2 | 5 => (m.clone(), Some(words::PASS_WRONG_MACHINE)),
                    3 => {
                        if *x == a1 {
                            (Model::Spent(a1), None)
                        } else {
                            (m.clone(), Some(words::PASS_BOUND_ELSEWHERE))
                        }
                    }
                    4 => {
                        if *x == a2 {
                            (Model::Spent(a2), None)
                        } else {
                            (m.clone(), Some(words::PASS_BOUND_ELSEWHERE))
                        }
                    }
                    _ => (m.clone(), Some(words::PASS_BOUND)),
                },
                Model::Spent(_) | Model::TakenBack | Model::Ended => (m.clone(), Some(words::PASS_NOT_LIVE)),
            }
        };
        let apply = |pass: &Pass, op: usize| -> Result<Pass, Refusal> {
            match op {
                0 => pass.bind(a1, ma),
                1 => pass.bind(a2, ma),
                2 => pass.bind(a1, mb),
                3 => pass.spend(a1, ma),
                4 => pass.spend(a2, ma),
                5 => pass.spend(a1, mb),
                6 => pass.take_back(),
                7 => pass.end(PassEndReason::ForkEnded, Moment(5_000)),
                8 => pass.end(PassEndReason::RanOut, Moment(2_000)),
                _ => pass.end(PassEndReason::RanOut, Moment(999)),
            }
        };
        for trace in 0..1000 {
            let mut pass = fresh();
            let mut model = Model::Live;
            let mut spends = 0;
            let ops = [trace / 100, trace / 10 % 10, trace % 10];
            for op in ops {
                let (want_model, want_word) = step(&model, op);
                match apply(&pass, op) {
                    Ok(next) => {
                        assert_eq!(want_word, None, "op {op} after {model:?} in {ops:?}");
                        if matches!(op, 3 | 4) {
                            spends += 1;
                        }
                        pass = next;
                    }
                    Err(r) => {
                        assert_eq!(want_word, Some(r.word.clone()), "op {op} after {model:?} in {ops:?}");
                    }
                }
                model = want_model;
                assert_eq!((pass.state, pass.bound_to), expected(&model), "op {op} in {ops:?}");
                assert!(spends <= 1, "{ops:?}");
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
            let stamp =
                Stamp { who: id("gate"), when: Moment(i as u64 + 1), basis: id("receipt"), machine: id("machine a") };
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
                    let verdict = |state: &GrantPart| {
                        judge(
                            &v.holder(who),
                            &power,
                            &Reach::Vault,
                            state,
                            &v.table,
                            &v.people,
                            &no_chain(),
                            Moment(50),
                        )
                    };
                    assert_eq!(verdict(&read), verdict(part), "{who} {power} after projection {i}");
                }
            }
        }
    }
}
