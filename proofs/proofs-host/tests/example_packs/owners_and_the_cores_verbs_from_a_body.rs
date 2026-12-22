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
