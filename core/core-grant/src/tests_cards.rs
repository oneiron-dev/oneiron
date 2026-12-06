//! Cards T15 and T23, and the join with Line. Each test proves the promise or the door it is named for.

use super::*;
use crate::role_table::{PowerMismatch, check_roles_against_verbs, powers};

fn line(s: &str) -> Id {
    id(s)
}

impl Log {
    fn give_with(&mut self, by: &str, to: Holder, powers: &[Name], lines: &[(Id, u64)], parents: Vec<ActId>) -> Result<SignedAct, Refusal> {
        let g = Give { holder: to, role: None, powers: set(powers), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: lines.iter().copied().collect(), widens: None };
        let act = self.sign(by, act_kinds::GIVE, payload(&g), parents);
        self.fold(&act).map(|()| act)
    }
    fn fold_proved(&mut self, act: &SignedAct, proves: &SignerProves) -> Result<(), Refusal> {
        self.ancestry.add(act);
        let history = self.ancestry.ancestors(&act.id());
        let chain = no_chain();
        let handed = Handed { people: &self.people, role_table: &self.table, chain: &chain, history: &history, rooting: Rooting::None };
        fold_act_proved(&mut self.part, act, proves, &handed)
    }
}

#[test]
fn t23_an_act_counts_for_the_person_people_says_the_signer_proves_and_for_nobody_else() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let admin = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
    // Signed by a key that is not bob's (a machine that signs people in); People says it proves bob.
    // The act is written after bob's Admin: Grant's own acts are judged at their own parents.
    let g = Give { holder: carol, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    let act = v.sign("carol", act_kinds::GIVE, payload(&g), vec![admin.id()]);
    let bob_person = v.person("bob");
    let before = v.part.clone();
    let nobody = SignerProves::Nobody(Refusal::new(words::SIGNER_UNKNOWN, "a rented node's sign-in proves nobody"));
    assert_eq!(v.fold_proved(&act, &nobody).unwrap_err().word, words::SIGNER_UNKNOWN);
    assert_eq!(v.part, before, "an act that proves nobody changes nothing");
    v.fold_proved(&act, &SignerProves::Person { actor: bob_person, by: ProvedBy::MachineWord, owner_grade: false }).unwrap();
    let given = v.part.grant(&grant_of(&act)).map(|(g, _)| g.giver);
    assert_eq!(given, Some(Giver::Person(bob_person)), "a second member acts under her own Grant");
    assert!(v.judge_now(&carol, &powers::INVITE).is_yes());
}

#[test]
fn t15_the_role_table_and_the_verb_table_are_checked_in_both_directions() {
    let table = RoleTable::read(&default_role_table()).unwrap();
    let declared = crate::powers();
    let verbs: Vec<(Name, Name)> = declared.iter().map(|p| (p.clone(), p.clone())).collect();
    assert!(check_roles_against_verbs(&table, &verbs, &declared).is_empty(), "each power has its verb");
    let mut short: Vec<(Name, Name)> = verbs.iter().filter(|(_, p)| *p != powers::DERIVE).cloned().collect();
    short.push((Name::new("memory.nonesuch"), Name::new("memory.nonesuch")));
    assert_eq!(
        check_roles_against_verbs(&table, &short, &declared),
        vec![
            PowerMismatch::RolePowerWithoutVerb { role: roles::STEWARD, power: powers::DERIVE },
            PowerMismatch::VerbPowerUndeclared { verb: Name::new("memory.nonesuch"), power: Name::new("memory.nonesuch") },
        ]
    );
}

#[test]
fn t15_the_grants_given_by_an_owner_that_name_a_key_are_found_among_every_candidate() {
    let mut v = Log::new(&["alice", "bob", "dave"]);
    let (bob, dave) = (v.holder("bob"), v.holder("dave"));
    let key = Name::new("line.cap");
    let names_key = setting_key_power(&key).expect("a short key is named under the prefix");
    // dave holds the naming from the Owner and passes it on: bob's Grant from dave is no Owner's.
    let to_dave = v.give_with("alice", dave, &[powers::GIVE, names_key.clone()], &[], vec![v.root]).unwrap();
    let from_dave = v.give_with("dave", bob, &[names_key.clone()], &[], vec![to_dave.id()]).unwrap();
    let from_alice = v.give_with("alice", bob, &[names_key.clone()], &[], vec![from_dave.id()]).unwrap();
    assert_eq!(setting_keys_named(v.part.grant(&grant_of(&from_dave)).unwrap().0), vec![key.clone()]);
    let found = |v: &Log| owner_grants_naming(&bob, &key, &Reach::Vault, &v.part, &v.people, &no_chain(), Moment(50));
    assert_eq!(found(&v), vec![grant_of(&from_alice)], "only the Owner's Grant names it; dave's is a candidate too");
    assert_eq!(found(&v).len(), 1);
    assert!(owner_grants_naming(&bob, &Name::new("line.other"), &Reach::Vault, &v.part, &v.people, &no_chain(), Moment(50)).is_empty());
    let n = Narrow { grant: grant_of(&from_alice), at: Reach::Vault, removes: set(&[names_key]), lower_maxima: BTreeMap::new() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&n), vec![from_alice.id()]);
    v.fold(&narrow).unwrap();
    assert!(found(&v).is_empty(), "a naming narrowed away names nothing");
}

#[test]
fn a_line_on_a_grant_traces_to_its_payer_and_the_yes_says_who_gave_it() {
    let mut v = Log::new(&["alice", "bob", "dave"]);
    let (bob, dave) = (v.holder("bob"), v.holder("dave"));
    let (l1, l2, l3) = (line("line one"), line("line two"), line("line three"));
    let to_dave = v.give_with("alice", dave, &[powers::GIVE, powers::WORK], &[(l1, 100)], vec![v.root]).unwrap();
    let refused = v.give_with("dave", bob, &[powers::WORK], &[(l1, 50), (l2, 5)], vec![to_dave.id()]).unwrap_err();
    assert_eq!(refused.word, words::LINE_NOT_THE_GIVERS, "dave's own Grant does not name line two");
    let to_bob = v.give_with("dave", bob, &[powers::WORK], &[(l1, 50)], vec![to_dave.id()]).unwrap();
    let Verdict::Yes(allowed) = v.judge_now(&bob, &powers::WORK) else { panic!("bob works") };
    assert_eq!(allowed.line_maxima, BTreeMap::from([(l1, 50)]));
    assert_eq!(allowed.line_givers(&v.part), BTreeMap::from([(l1, Giver::Person(v.person("dave")))]));
    // A holder does not add a line by narrowing; an Owner may.
    let add = |grant| Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: BTreeMap::from([(l3, 1)]) };
    let by_bob = v.sign("bob", act_kinds::NARROW, payload(&add(grant_of(&to_bob))), vec![to_bob.id()]);
    assert_eq!(v.fold(&by_bob).unwrap_err().word, words::LINE_NOT_THE_GIVERS);
    let by_alice = v.sign("alice", act_kinds::NARROW, payload(&add(grant_of(&to_bob))), vec![to_bob.id()]);
    v.fold(&by_alice).unwrap();
}

#[test]
fn gr29_every_grant_row_body_reads_back_from_the_stored_form_by_its_one_reader() {
    use crate::rows::{GrantRow, read_body};
    use core_rows::store::{Draft, Row, RowKey};
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let to_bob = v.give_with("alice", bob, &[powers::WORK], &[(line("line one"), 9)], vec![v.root]).unwrap();
    let n = Narrow { grant: grant_of(&to_bob), at: Reach::At(vault_place()), removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&n), vec![to_bob.id()]);
    v.fold(&narrow).unwrap();
    let in_form = |body: &GrantRow| {
        let d = Draft::in_form(RowKey::new(rows::TABLE_GRANT, b"k".to_vec()), rows::KIND_GRANT, vault_place(), body).expect("a Grant row has a stored form");
        Row { kind: d.kind, place: d.place, stamp: stamp(), body: d.body, readers: None }
    };
    let mut seen = 0;
    for (grant, state) in v.part.all() {
        let body = GrantRow::Vault { grant: grant.clone(), state };
        assert_eq!(read_body::<GrantRow>(&in_form(&body)), Some(body.clone()), "the stored form reads back whole");
        let positional = Row { body: postcard::to_allocvec(&body).unwrap(), ..in_form(&body) };
        assert_eq!(read_body::<GrantRow>(&positional), Some(body), "the trial's positional body still reads");
        seen += 1;
    }
    assert_eq!(seen, 2, "the Owner's Grant and bob's");
    let broken = Row { body: vec![1, 0xff, 0xff], ..in_form(&GrantRow::Vault { grant: v.part.all().next().unwrap().0.clone(), state: GrantState::Standing }) };
    assert_eq!(read_body::<GrantRow>(&broken), None, "a body that reads as neither form gives nothing");
}

#[test]
fn gr20_a_take_back_needs_the_giver_or_the_power_over_it_and_a_holder_gives_up_only_its_own() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let to_bob = v.give("alice", bob, None, &[powers::WORK], vec![v.root]);
    let to_carol = v.give("alice", carol, Some(roles::MEMBER), &[], vec![to_bob.id()]);
    let by_carol = v.sign("carol", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&to_bob) }), vec![to_carol.id()]);
    assert_eq!(v.fold(&by_carol).unwrap_err().word, words::NOT_YOURS_TO_TAKE_BACK, "a Member holds no power over bob's Grant");
    let up = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&to_bob) }), vec![to_carol.id()]);
    v.fold(&up).unwrap();
    assert_eq!(v.part.end_of(&grant_of(&to_bob)).map(|e| e.cause), Some(crate::EndCause::GivenUp));
}

#[test]
fn gr15_deferred_work_runs_only_under_its_exact_admitted_grant_and_a_child_under_its_parents() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let work = v.give("alice", bob, None, &[powers::WORK], vec![v.root]);
    let invite = v.give("alice", bob, None, &[powers::INVITE], vec![work.id()]);
    let t = v.table();
    let under = |v: &Log, g: GrantId, p: &Name| judge_under(g, &bob, p, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50));
    assert!(v.judge_now(&bob, &powers::INVITE).is_yes(), "bob holds the power through another Grant");
    assert!(under(&v, grant_of(&work), &powers::WORK).is_yes());
    assert_eq!(word_of(under(&v, grant_of(&work), &powers::INVITE)), words::MISSING_POWER, "never under another Grant it holds");
    let child = admitted_grant(None, grant_of(&work));
    assert_eq!(child, grant_of(&work), "a child with no Grant of its own runs under its parent's");
    assert_eq!(admitted_grant(Some(grant_of(&invite)), grant_of(&work)), grant_of(&invite));
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&work) }), vec![invite.id()]);
    v.fold(&take).unwrap();
    assert_eq!(word_of(under(&v, child, &powers::WORK)), words::MISSING_POWER, "taken back: the work's power ends at once");
    let alice_owner = v.part.standing_of(&v.holder("alice"))[0].id;
    assert_eq!(word_of(under(&v, alice_owner, &powers::WORK)), words::MISSING_POWER, "another holder's Grant is not the actor's");
}

#[test]
fn gr27_taking_back_a_standing_grant_leaves_an_approved_one_time_pass_and_passes_it_to_no_descendant() {
    use crate::pass::{PassState, pass_of_ask};
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let admin = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
    let to_carol = v.give("bob", carol, None, &[powers::INVITE], vec![admin.id()]);
    // The Owner answers bob's ask with a go: one pass, for one effect.
    let (ask, machine) = (id("bob's ask"), id("machine a"));
    let make = PassMake { holder: bob, power: powers::VAULT_DELETE, reach: Reach::Vault, effect: id("effect"), machine, ends: None, fork: None };
    let go = v.sign("alice", act_kinds::PASS_MAKE_FOR_ASK, payload(&PassMakeForAsk { ask, make }), vec![to_carol.id()]);
    v.fold(&go).unwrap();
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&admin) }), vec![go.id()]);
    v.fold(&take).unwrap();
    assert_eq!(v.part.pass(&pass_of_ask(ask)).map(|p| p.state), Some(PassState::Live), "the approved one-time reach is unchanged");
    let spend = v.sign("alice", act_kinds::PASS_SPEND, payload(&PassUse::for_ask(ask, id("the act"), machine)), vec![take.id()]);
    v.fold(&spend).unwrap();
    assert_eq!(v.part.pass(&pass_of_ask(ask)).map(|p| p.state), Some(PassState::Spent));
    assert_eq!(word_of(v.judge_now(&carol, &powers::VAULT_DELETE)), words::MISSING_POWER, "no descendant gets the pass's reach");
}

#[test]
fn gr16_only_the_waking_holder_rebinds_its_deferred_work_to_a_grant_of_its_own_and_the_old_bindings_stay() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let first = v.give("alice", bob, None, &[powers::WORK], vec![v.root]);
    let to_carol = v.give("alice", carol, None, &[powers::WORK], vec![first.id()]);
    let work = WorkBinding::new(bob, grant_of(&first));
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&first) }), vec![to_carol.id()]);
    v.fold(&take).unwrap();
    let next = v.give("alice", bob, None, &[powers::WORK], vec![take.id()]);
    assert_eq!(work.rebind(&carol, grant_of(&to_carol), &v.part).unwrap_err().word, words::NOT_THE_WORKS_HOLDER);
    assert_eq!(work.rebind(&bob, grant_of(&to_carol), &v.part).unwrap_err().word, words::NOT_STANDING, "not a Grant of bob's");
    assert_eq!(work.rebind(&bob, grant_of(&first), &v.part).unwrap_err().word, words::NOT_STANDING, "the Grant taken back");
    let rebound = work.rebind(&bob, grant_of(&next), &v.part).unwrap();
    assert_eq!(rebound.grants, vec![grant_of(&first), grant_of(&next)], "the earlier binding is kept");
    assert_eq!(rebound.current(), grant_of(&next));
    assert_eq!(rebound.rebind(&bob, grant_of(&next), &v.part).unwrap(), rebound, "the same rebinding twice writes nothing new");
}

#[test]
fn gr2_the_first_grants_of_a_build_carry_the_digest_of_their_own_default_lines() {
    let line = |power: Name| DefaultLine { holder: Holder::machine(id("the machine")), role: None, powers: set(&[power]), reach: Reach::Vault };
    let first = PersonId::of(&[b"alice"]);
    let made = FirstGrants::of_build(first, vec![line(powers::READ)]);
    assert!(made.proves_its_defaults());
    assert_eq!(made.build_table, default_grants_digest(&[line(powers::READ)]), "one digest for one table");
    assert_ne!(made.build_table, default_grants_digest(&[line(powers::WORK)]));
    assert_ne!(made.build_table, default_grants_digest(&[]));
    let forged = FirstGrants { defaults: vec![line(powers::WORK)], ..made };
    assert!(!forged.proves_its_defaults(), "a line changed under the digest is no build default");
}
