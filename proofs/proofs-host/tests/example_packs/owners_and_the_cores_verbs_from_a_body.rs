//! A body asks who the vault's Owners are, and calls the core's own verbs nested with the forms the contract names
//! (the packs' needs CRIT-OWNER, HEALTH-OWNER-ID, ADEF-NEW-2, TRAIN-N1), from a pack's seat: the example pack `usher`.

use super::library::{self, KEY_LOAN_DAYS, LOAN_DAYS_DEFAULT};
use super::usher::{self, ADMIT_AGENT, BIND, OWNERS, OWNERS_THROUGH, OwnersSeen};
use super::{home, vault_place};
use core_gate::core_body::part_b::people::WhoIsIn;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::decls::setting::{SettingPlace, Source, Value, ValueInForce};
use proofs_host::{Build, Vault, decode, done, refused};

fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(library::declaration(), library::body()).with_pack(usher::declaration(), usher::body()));
    vault.install(&library::declaration());
    vault.install(&usher::declaration());
    // A pack holds its powers by name, with no role: such a Grant starts at "always ask". The Owner's row lets
    // reversible work go.
    vault.never_ask_for_reversible_work();
    vault
}

/// The output of a call of the pack's verb that is done at once; `None` when it was held and is done after the
/// Owner confirmed every ask it opened (a receipt carries no output: the test then reads what the act left).
fn done_or_confirmed(vault: &mut Vault, answer: CallAnswer, verb: &Name) -> Option<Vec<u8>> {
    if !matches!(answer, CallAnswer::Held { .. }) {
        return Some(done(answer, verb).0);
    }
    for _ in 0..6 {
        let (_, refusals) = vault.confirm_every_open_ask();
        assert!(refusals.is_empty(), "nothing the Owner confirmed is refused: {refusals:?}");
        if vault.open_asks().is_empty() {
            break;
        }
    }
    None
}

/// The door of `CoreCalls::owners`: the Owner's own act is told it is the Owner's and who the Owners are; a member's
/// and an agent's act of the same verb are told the same list and that they are no Owner. The body read no row of
/// People's: it is handed none.
#[test]
fn a_body_is_told_who_the_owners_are_and_whether_its_proved_actor_is_one() {
    let mut vault = vault();
    let owner = vault.owner_person();
    let seen: OwnersSeen = vault.owner(OWNERS, &(), home());
    assert_eq!(seen, OwnersSeen { actor_is_owner: true, owners: vec![owner.0], called_by_a_body: false }, "the Owner's own act");
    // The same verb called by a BODY inside the Owner's act: the proved actor is still the Owner (the chain's first
    // holder), and the core says that a body made the call. "Owner only" asks both.
    let through: OwnersSeen = vault.owner(OWNERS_THROUGH, &(), home());
    assert_eq!(through, OwnersSeen { actor_is_owner: true, owners: vec![owner.0], called_by_a_body: true }, "a body's call inside the Owner's act");

    let bob = vault.let_in("Bob", Some(home()));
    let scout = vault.let_in_agent("Scout", Some(home()));
    for (who, what) in [(&bob, "a member's act"), (&scout, "an agent's act")] {
        vault.give(Holder::person(who.person), None, &[OWNERS], Reach::At(home()));
        let seen: OwnersSeen = vault.done_by(Some(who.key), OWNERS, &(), home());
        assert_eq!(seen, OwnersSeen { actor_is_owner: false, owners: vec![owner.0], called_by_a_body: false }, "{what}");
    }
}

/// The door of the forms of `setting.set` and `setting.read`: a body sets a Setting ANOTHER pack declared and reads
/// it back by nested calls, building the input and reading the answer by the forms the contract names. The Owner's
/// own read with the core's verb then gives the value the body set.
/// The key is `sync: install`: its value is a row of this machine. A key that travels (`sync: vault`, the default of
/// a key) is changed by a signed act, and a nested call's signed act is given no acting key in a rooted vault
/// (`TRIAL[gate-g6-15]`): seen once by hand, the body's set of such a key ends in `gate.no_key_here`.
#[test]
fn a_body_sets_and_reads_another_packs_setting_by_the_forms_the_contract_names() {
    let mut vault = vault();
    let set = Value::Int(LOAN_DAYS_DEFAULT + 7);
    let answer = vault.owner_answer(BIND, &(KEY_LOAN_DAYS, set.clone()), vault_place());
    let wanted = (KEY_LOAN_DAYS, set, Source::Row(SettingPlace::Vault));
    let output = done_or_confirmed(&mut vault, answer, &BIND).expect("the body's act is done at once: the Owner's row lets reversible work go");
    let read_by_the_body: ValueInForce = decode(&output);
    assert_eq!((read_by_the_body.key, read_by_the_body.value, read_by_the_body.source), wanted, "the body read back what it set");
    let in_force: ValueInForce = vault.owner(Name::new("setting.read"), &KEY_LOAN_DAYS, vault_place());
    assert_eq!((in_force.key, in_force.value, in_force.source), wanted);
}

/// The door of the forms of `people.invite`, of the accept and of `grant.give`: a body admits an AGENT by nested calls
/// of the core's own verbs through the real Gate, in a rooted vault. People's roster then holds one more person, an
/// agent, under the id the body was answered.
/// As the Gate stands, the body's first nested call, `people.invite`, is READ (its input is of the Gate's own form)
/// and then refused with `gate.no_key_here`: in a rooted vault the invite ends in a signed act, and a nested call's
/// act is given no acting key. The test was run up to that refusal and no further: the accept and the give were
/// not reached.
#[test]
#[ignore = "TRIAL[gate-g6-15]: in a rooted vault a nested call's signed act is given no acting key, so people.invite called from a body ends in gate.no_key_here"]
fn a_body_admits_an_agent_by_the_cores_own_verbs_with_the_forms_the_contract_names() {
    let mut vault = vault();
    let roster = |vault: &mut Vault| -> WhoIsIn { vault.owner(Name::new("people.read"), &(), vault_place()) };
    let before = roster(&mut vault).people;
    let answer = vault.owner_answer(ADMIT_AGENT, &("scout".to_string(), home()), vault_place());
    let answered = done_or_confirmed(&mut vault, answer, &ADMIT_AGENT).map(|output| decode::<PersonId>(&output));
    let let_in: Vec<(PersonId, PersonKind)> = roster(&mut vault).people.into_iter().filter(|person| !before.contains(person)).collect();
    assert!(matches!(let_in.as_slice(), [(_, PersonKind::Agent)]), "the roster holds one more person, an agent: {let_in:?}");
    assert_eq!(answered, Some(let_in[0].0), "the body was answered the id of the agent it admitted");
}

/// Why the test above cannot run to its end, proved by a run. Since gate-j1-4's mend (q57, row invite-number-at-accept)
/// the invite signs nothing and the accept signs the admission with the inviter's key kept here, so the body's nested
/// `people.invite` and `people.accept` land and the agent is in the roster; its nested `grant.give` ends in
/// `gate.no_key_here`, because a nested call's signed act is given no acting key (`TRIAL[gate-g6-15]`): the agent
/// is in with no Grant of the body's giving, and the body's act ends refused.
#[test]
fn a_bodys_nested_admit_in_a_rooted_vault_lets_the_agent_in_and_its_give_ends_today_in_no_key_here() {
    let mut vault = vault();
    let roster = |vault: &mut Vault| -> WhoIsIn { vault.owner(Name::new("people.read"), &(), vault_place()) };
    let before = roster(&mut vault).people;
    let refusal = refused(vault.owner_answer(ADMIT_AGENT, &("scout".to_string(), home()), vault_place()));
    assert_eq!(refusal.word, Name::new("gate.no_key_here"), "{refusal:?}");
    let let_in: Vec<(PersonId, PersonKind)> = roster(&mut vault).people.into_iter().filter(|person| !before.contains(person)).collect();
    assert!(matches!(let_in.as_slice(), [(_, PersonKind::Agent)]), "the nested invite and accept let one agent in: {let_in:?}");
}

/// The door of `by_link` for a body: an invitation by a link hands the link's secret beside the answer, to the
/// inviter alone. A body's nested call of it is refused before a secret is drawn: no body is handed one.
#[test]
fn a_bodys_nested_invite_by_a_link_is_refused_and_no_body_is_handed_the_links_secret() {
    let mut vault = vault();
    let refusal = refused(vault.owner_answer(ADMIT_AGENT, &("link: scout".to_string(), home()), vault_place()));
    assert_eq!(refusal.word, Name::new("gate.not_available_here"), "{refusal:?}");
}
