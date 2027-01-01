use super::*;
use crate::fold::*;
use crate::tests::{Vault, grant_of, id, limited, no_chain, set, word_of};
use crate::pass::{bind_pass, end_pass, make_pass, spend_pass};
use core_base::fingerprint::Id;
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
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
use core_vault::{ActId, Ancestry, SignedAct, VaultId};
use std::collections::{BTreeMap, BTreeSet};

fn vault_place() -> Place {
    Place::whole_world(id("world"))
}
pub(crate) fn stamp() -> Stamp {
    Stamp { who: id("gate"), when: Moment(1), basis: id("receipt"), machine: id("machine a") }
}
fn apply(write: &mut WriteHandle, batch: Batch) {
    write.apply(Change::from_batch(batch, &stamp())).expect("the batch lands");
}
impl Vault {
    fn sign_after(&mut self, by: &str, kind: Name, body: Vec<u8>, parent: ActId) -> SignedAct {
        let act = self.sign_at(by, kind, body, vec![parent], Moment(10));
        self.ancestry.add(&act);
        act
    }

    fn submit_after(
        &mut self, by: &str, kind: Name, body: &impl serde::Serialize, parent: ActId,
    ) -> Result<SignedAct, Refusal> {
        let act = self.sign_after(by, kind, payload(body), parent);
        let history = self.ancestry.ancestors(&act.id());
        fold_act(&mut self.part, &act, &self.people, &self.table, &no_chain(), &history)?;
        Ok(act)
    }

    fn give_after(
        &mut self, by: &str, to: Holder, role: Option<Name>, powers: &[Name], parent: ActId,
    ) -> SignedAct {
        let g = Give::new(to, role, set(powers), Reach::Vault, GrantKind::Ordinary);
        self.submit_after(by, act_kinds::GIVE, &g, parent).unwrap()
    }

    fn judge_at(&self, who: &Holder, power: &Name, parents: &[ActId]) -> Verdict {
        let t = RoleTable::read(&self.table);
        judge_at(who, power, &Reach::Vault, &self.part, t.as_ref(), &self.people, &no_chain(), Moment(50), parents, &self.ancestry)
    }
}

const VAULT: &[u8] = b"hosted vault";

/// The host's key roots this vault. The first Owner holds no key.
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
        let mut v = HostedVault {
            ks, host, host_key, rooting, first, seq: 0, ancestry: Ancestry::new(), tip: Vec::new(),
            people: PeoplePart::default(), part: GrantPart::default(), table: default_role_table(),
        };
        let admission = core_people::Handed { person_is_owner: true, ..core_people::Handed::new(rooting, Moment(0)) };
        for d in root_hosted(&rows).expect("start B's admissions") {
            v.people_act(host, d, &admission);
        }
        let grants = FirstGrants { first_person: first, defaults: vec![], build_table: [3; 32] };
        let act = v.sign_draft(&host, ActDraft::of(act_kinds::FIRST_GRANTS, &grants));
        v.fold_handed(&act).expect("the first Grants fold");
        v
    }
    fn people_act(&mut self, by: KeyHandle, draft: ActDraft, handed: &core_people::Handed) -> SignedAct {
        let act = self.sign_draft(&by, draft);
        core_people::fold_act(&mut self.people, &act, handed).unwrap();
        act
    }
    fn sign_draft(&mut self, h: &KeyHandle, d: ActDraft) -> SignedAct {
        self.seq += 1;
        let signer = self.ks.public(h).expect("a test key");
        let body = d.body(Some(VaultId::of(&[VAULT])), signer, self.seq, self.tip.clone(), Moment(10));
        let act = SignedAct::sign(body, &self.ks, h).unwrap();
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
        fold_act_handed(&mut part, act, &self.handed(&history, &chain))?;
        self.part = part;
        Ok(())
    }
    fn give_act(&mut self, by: &KeyHandle, to: Holder, powers: &[Name]) -> SignedAct {
        let g = Give::new(to, None, set(powers), Reach::Vault, GrantKind::Ordinary);
        self.sign_draft(by, ActDraft::of(act_kinds::GIVE, &g))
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

#[test]
fn the_role_table_names_the_powers_the_cores_verbs_declare() {
    use powers::*;
    let all = crate::powers();
    let unique: BTreeSet<Name> = all.iter().cloned().collect();
    assert_eq!(unique.len(), all.len(), "each power once");
    assert!(CORE.iter().chain(OF_VERBS).all(|p| unique.contains(p)));
    let t = RoleTable::read(&default_role_table()).expect("the default table reads");
    let of = |r: &Name| t.powers_of(r).expect("a preset");
    assert_eq!(of(&roles::OWNER), &unique);
    let others = [roles::DEPUTY, roles::ADMIN, roles::STEWARD, roles::MEMBER, roles::DELEGATE, roles::GUEST];
    assert!(unique.contains(&READ_RUN_EVIDENCE));
    for p in &all {
        let held = others.iter().any(|r| of(r).contains(p));
        assert_eq!(held, *p != READ_RUN_EVIDENCE, "non-owner presets for {p}");
    }
    for role in others {
        let row = of(&role);
        let starts = [roles::DEPUTY, roles::ADMIN, roles::MEMBER].contains(&role);
        assert_eq!(row.contains(&START_PROJECT), starts, "{role}");
        if role == roles::GUEST {
            assert_eq!(row, &set(&[READ]));
        } else {
            for p in [GIVE_OWN_DATA, ANSWER, WRITE_MODE_ROW].iter().chain(OWN_KEYS) {
                assert!(row.contains(p), "{role} holds {p} over itself");
            }
        }
    }
    assert!(of(&roles::DELEGATE).contains(&ARCHIVE));
    assert!(of(&roles::DEPUTY).is_superset(of(&roles::ADMIN)));
    let mut v = Vault::new(&["alice", "bob"]);
    v.give_after("alice", v.holder("bob"), Some(roles::MEMBER), &[], v.first.id());
    assert!(v.judge("bob", &START_PROJECT, &Reach::Vault, 50).is_yes());
    assert_eq!(word_of(v.judge("bob", &GIVE, &Reach::Vault, 50)), words::MISSING_POWER);
}

#[test]
fn gr_3_a_use_made_without_knowing_of_a_take_back_does_not_count_once_the_two_meet() {
    let mut v = Vault::new(&["alice", "bob"]);
    let root = v.first.id();
    let bob = v.holder("bob");
    let give = v.give_after("alice", bob, Some(roles::ADMIN), &[], root);
    let gid = grant_of(&give);
    // Two branches after the give: alice takes it back; bob, not knowing, uses it.
    let use_parents = [give.id()];
    assert!(v.judge_at(&bob, &powers::INVITE, &use_parents).is_yes(), "before the two meet the use counts");
    let take = v.submit_after("alice", act_kinds::TAKE_BACK, &TakeBack { grant: gid }, give.id()).unwrap();
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &use_parents)), words::MISSING_POWER, "once they meet it does not");
    assert_eq!(v.part.standing_acts(&gid), (Some(give.id()), Some(take.id())));
    assert!(!v.part.stood_at(&gid, &use_parents, &v.ancestry));
    assert_eq!(word_of(v.judge_at(&bob, &powers::INVITE, &[take.id()])), words::MISSING_POWER);
}

fn pass_for(ask: Id, holder: Holder, power: Name, effect: Id) -> Pass {
    let machine = id("machine a");
    Pass::make(pass_of_ask(ask), holder, power, Reach::Vault, effect, machine, None, None).unwrap()
}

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
    let mut v = Vault::new(&["alice", "bob"]);
    let root = v.first.id();
    let bob = v.holder("bob");
    v.give_after("alice", bob, Some(roles::MEMBER), &[], root);
    let ask = id("an ask of bob's");
    let a = id("machine a");
    let make = PassMakeForAsk {
        ask,
        make: PassMake { holder: bob, power: powers::VAULT_DELETE, reach: Reach::Vault, effect: id("effect"), machine: a, ends: None, fork: None },
    };
    let by_member = v.submit_after("bob", act_kinds::PASS_MAKE_FOR_ASK, &make, root);
    assert_eq!(by_member.unwrap_err().word, words::MISSING_POWER, "made only on a holder's yes");
    let made = v.submit_after("alice", act_kinds::PASS_MAKE_FOR_ASK, &make, root).unwrap();
    assert_eq!(place_of_act(&act_kinds::PASS_MAKE_FOR_ASK, &payload(&make)), Some(Reach::Vault));
    assert_eq!(v.part.pass_of_ask(ask).map(|p| p.state), Some(PassState::Live));
    let twice = v.submit_after("alice", act_kinds::PASS_MAKE_FOR_ASK, &make, made.id());
    assert_eq!(twice.unwrap_err().word, words::PASS_EXISTS, "one pass per ask");
    let use_pass = PassUse::for_ask(ask, id("act 1"), a);
    let bind = v.submit_after("alice", act_kinds::PASS_BIND, &use_pass, made.id()).unwrap();
    let end = PassEnd { pass: pass_of_ask(ask), reason: PassEndReason::AskClosed { ask } };
    let close = v.submit_after("alice", act_kinds::PASS_END, &end, bind.id());
    assert_eq!(close.unwrap_err().word, words::PASS_BOUND);
    v.submit_after("alice", act_kinds::PASS_SPEND, &use_pass, bind.id()).unwrap();
    assert_eq!(v.part.pass_of_ask(ask).map(|p| p.state), Some(PassState::Spent));
    // On one machine a pass of an ask moves by its row moves only.
    let on_one = rows::apply_on_one_machine(
        &Store::open_in_memory().0.snapshot(), &v.part, Some(v.person("alice")),
        &act_kinds::PASS_MAKE_FOR_ASK, &payload(&make), id("receipt"), Moment(3),
        &v.people, &v.table, &no_chain(), &vault_place(),
    );
    assert_eq!(on_one.unwrap_err().word, words::PASS_MOVES_BY_ROWS);
}

#[path = "tests_ends.rs"]
mod ends;

#[path = "tests_cards.rs"]
mod cards;
#[path = "tests_lowering.rs"]
mod tests_lowering;
#[path = "tests_old_fixes.rs"]
mod tests_old_fixes;

#[path = "tests_rule.rs"]
mod tests_rule;

#[path = "tests_replay.rs"]
mod tests_replay;

#[path = "tests_access.rs"]
mod tests_access;

#[path = "tests_put_out.rs"]
mod tests_put_out;

#[path = "tests_forms.rs"]
pub(crate) mod tests_forms;

#[path = "tests_sign_in.rs"]
mod tests_sign_in;
