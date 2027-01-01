use super::*;
use crate::role_table::{PowerMismatch, check_roles_against_verbs, powers};

impl Vault {
    fn give_with(
        &mut self, by: &str, to: Holder, powers: &[Name], lines: &[(Id, u64)], parent: ActId,
    ) -> Result<SignedAct, Refusal> {
        self.submit_after(by, act_kinds::GIVE, &limited(to, powers, lines), parent)
    }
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
    let mut v = Vault::new(&["alice", "bob", "dave"]);
    let (bob, dave) = (v.holder("bob"), v.holder("dave"));
    let key = Name::new("line.cap");
    let names_key = setting_key_power(&key).expect("a short key is named under the prefix");
    // dave holds the naming from the Owner and passes it on: bob's Grant from dave is no Owner's.
    let to_dave = v.give_after("alice", dave, None, &[powers::GIVE, names_key.clone()], v.first.id());
    let naming = std::slice::from_ref(&names_key);
    let from_dave = v.give_after("dave", bob, None, naming, to_dave.id());
    let from_alice = v.give_after("alice", bob, None, naming, from_dave.id());
    assert_eq!(setting_keys_named(v.part.grant(&grant_of(&from_dave)).unwrap().0), vec![key.clone()]);
    let found = |v: &Vault| owner_grants_naming(&bob, &key, &Reach::Vault, &v.part, &v.people, &no_chain(), Moment(50));
    assert_eq!(found(&v), vec![grant_of(&from_alice)], "only the Owner's Grant names it; dave's is a candidate too");
    assert!(owner_grants_naming(&bob, &Name::new("line.other"), &Reach::Vault, &v.part, &v.people, &no_chain(), Moment(50)).is_empty());
    let n = Narrow { grant: grant_of(&from_alice), at: Reach::Vault, removes: set(&[names_key]), lower_maxima: BTreeMap::new() };
    v.submit_after("alice", act_kinds::NARROW, &n, from_alice.id()).unwrap();
    assert!(found(&v).is_empty(), "a naming narrowed away names nothing");
}

#[test]
fn a_line_on_a_grant_traces_to_its_payer_and_the_yes_says_who_gave_it() {
    let mut v = Vault::new(&["alice", "bob", "dave"]);
    let (bob, dave) = (v.holder("bob"), v.holder("dave"));
    let (l1, l2, l3) = (id("line one"), id("line two"), id("line three"));
    let to_dave = v.give_with("alice", dave, &[powers::GIVE, powers::WORK], &[(l1, 100)], v.first.id()).unwrap();
    let refused = v.give_with("dave", bob, &[powers::WORK], &[(l1, 50), (l2, 5)], to_dave.id()).unwrap_err();
    assert_eq!(refused.word, words::LINE_NOT_THE_GIVERS, "dave's own Grant does not name line two");
    let to_bob = v.give_with("dave", bob, &[powers::WORK], &[(l1, 50)], to_dave.id()).unwrap();
    let Verdict::Yes(allowed) = v.judge("bob", &powers::WORK, &Reach::Vault, 50) else { panic!("bob works") };
    assert_eq!(allowed.line_maxima, BTreeMap::from([(l1, 50)]));
    assert_eq!(allowed.line_givers(&v.part), BTreeMap::from([(l1, Giver::Person(v.person("dave")))]));
    // A holder does not add a line by narrowing; an Owner may.
    let add = |grant| Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: BTreeMap::from([(l3, 1)]) };
    let by_bob = v.submit_after("bob", act_kinds::NARROW, &add(grant_of(&to_bob)), to_bob.id());
    assert_eq!(by_bob.unwrap_err().word, words::LINE_NOT_THE_GIVERS);
    v.submit_after("alice", act_kinds::NARROW, &add(grant_of(&to_bob)), to_bob.id()).unwrap();
}

#[test]
fn gr29_every_grant_row_body_reads_back_from_the_stored_form_by_its_one_reader() {
    use crate::rows::{GrantRow, read_body};
    use core_rows::store::{Draft, RowKey};
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let to_bob = v.give_with("alice", bob, &[powers::WORK], &[(id("line one"), 9)], v.first.id()).unwrap();
    let n = Narrow { grant: grant_of(&to_bob), at: Reach::At(vault_place()), removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    v.submit_after("alice", act_kinds::NARROW, &n, to_bob.id()).unwrap();
    assert_eq!(v.part.all().count(), 2);
    for (grant, state) in v.part.all() {
        let key = RowKey::by_id(rows::TABLE_GRANT, grant.id.0);
        let body = GrantRow::vault(grant.clone(), state);
        tests_forms::reads_back(key, rows::KIND_GRANT, &body);
    }

    let key = RowKey::new(rows::TABLE_GRANT, b"broken".to_vec());
    let mut broken = Draft::of(key.clone(), rows::KIND_GRANT, vault_place(), &());
    broken.body = vec![1, 0xff, 0xff];
    let (store, mut writer) = Store::open_in_memory();
    apply(&mut writer, Batch::new().put(broken));
    let view = store.snapshot();
    assert_eq!(read_body::<GrantRow>(&view.get(&key).unwrap()), None);
    assert_eq!(rows::part_from_rows(&view), (GrantPart::default(), vec![key]));
}

// Guards against deferred work running beyond the grant it was admitted under.
#[test]
fn deferred_work_runs_only_under_its_exact_admitted_grant() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let work = v.give_after("alice", bob, None, &[powers::WORK], v.first.id());
    let invite = v.give_after("alice", bob, None, &[powers::INVITE], work.id());
    let t = RoleTable::read(&v.table);
    let under = |power: &Name, grant: GrantId| judge_under(grant, &bob, power, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50));
    assert!(under(&powers::WORK, grant_of(&work)).is_yes(), "under the admitted grant");
    assert!(under(&powers::INVITE, grant_of(&invite)).is_yes(), "under its own grant");
    assert!(v.judge("bob", &powers::INVITE, &Reach::Vault, 50).is_yes(), "bob holds the power through another Grant");
    assert_eq!(word_of(under(&powers::INVITE, grant_of(&work))), words::MISSING_POWER, "never under another Grant it holds");
}

// Guards against a stranger in the vault taking back a Grant that is not theirs to end.
#[test]
fn taking_back_a_grant_needs_its_giver_an_owner_its_holder_or_the_take_back_power() {
    let mut v = Vault::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let to_bob = v.give_after("alice", bob, None, &[powers::WORK], v.first.id());
    let to_carol = v.give_after("alice", carol, Some(roles::MEMBER), &[], to_bob.id());
    let take = TakeBack { grant: grant_of(&to_bob) };
    let by_carol = v.submit_after("carol", act_kinds::TAKE_BACK, &take, to_carol.id());
    assert_eq!(by_carol.unwrap_err().word, words::NOT_YOURS_TO_TAKE_BACK);
    v.submit_after("bob", act_kinds::TAKE_BACK, &take, to_carol.id()).unwrap();
    assert_eq!(v.part.end_of(&grant_of(&to_bob)).map(|e| e.cause), Some(crate::EndCause::GivenUp));
}
