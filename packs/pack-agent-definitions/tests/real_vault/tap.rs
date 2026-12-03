//! The core's pack tap (landing 70) and this pack, and the keys of a definition's rows that a caller names in a held
//! call (landings 61 and 70), through the base host in a rooted vault.

use crate::harness::{Vault, heron_counter, home, refusal_of};
use core_gate::core_body::part_b::grant::Shown;
use core_gate::core_body::part_b::people::WhoIsIn;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::people::{PersonId, PersonKind};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{AdmitOfActArgs, ContentHash, GrantAsked};
use core_vault::log::log_place;
use pack_agent_definitions::forms::{AdmitArgs, Admitted, Definition, MadeAs, MadeFromArgs, MadeSeen, SaveArgs, Saved, SeatOf, SeatOfArgs, SwitchArgs, Switched};
use pack_agent_definitions::{admitted_agent_id, agent_name, form_key, state_key, verbs, version_key, words};
use std::collections::BTreeSet;

/// A definition saved at the vault's own place, where the core's invite path lets the Owner add an agent member.
/// The vault asks no person for reversible work (an Owner's Setting), so the only ask is the core's admission's.
pub(crate) fn save_at_the_vault(vault: &mut Vault, fields: Definition) -> Saved {
    vault.never_ask_for_reversible_work();
    vault.owner(verbs::SAVE, &SaveArgs { definition: None, after: None, fields }, log_place())
}

fn agents(vault: &mut Vault) -> Vec<Id> {
    let who: WhoIsIn = vault.owner(Name::new("people.read"), &(), log_place());
    who.people.into_iter().filter(|(_, kind)| *kind == PersonKind::Agent).map(|(person, _)| person.0).collect()
}

fn powers_of(vault: &mut Vault, agent: Id) -> BTreeSet<Name> {
    let shown: Shown = vault.owner(Name::new("grant.show"), &(), log_place());
    shown.grants.into_iter().filter(|(g, _)| g.holder == Holder::person(PersonId(agent))).flat_map(|(g, _)| g.powers).collect()
}

/// What the core is asked to admit from the heron counter's first version: its digest (the whole saved version),
/// its name as the label, its bound's verbs as the Grant.
fn heron_admission(definition: Id) -> AdmitOfActArgs {
    let fields = heron_counter();
    let grant = GrantAsked { powers: fields.bound.verbs.iter().cloned().collect() };
    AdmitOfActArgs { agent: agent_name(&definition), digest: ContentHash::of(&postcard::to_allocvec(&fields).unwrap()), label: fields.name, grant }
}

/// Sentence 1 and the order's admit (need ADEF-NEW-6, landed): the Owner's own act makes ONE agent from a saved
/// version, with the version's bound as its Grant, and one `made` row names the version and the giver. A second
/// admit of the same version admits nothing (the core's `pack.agent_admitted_already`) and writes no second row.
#[test]
fn an_owners_own_admit_makes_one_agent_from_a_saved_version_with_its_bound_once() {
    let mut vault = Vault::installed();
    let saved = save_at_the_vault(&mut vault, heron_counter());
    let args = AdmitArgs { definition: saved.made.definition, version: saved.made.version };
    let admitted: Admitted = vault.owner(verbs::ADMIT, &args, log_place());
    assert_eq!(agents(&mut vault), vec![admitted.agent], "one agent is in");
    assert_eq!(admitted_agent_id(&heron_admission(saved.made.definition)).0, admitted.agent, "the id the body names when the core's answer is not at hand is the one the core admitted");
    assert_eq!(admitted.digest, heron_admission(saved.made.definition).digest, "the version's digest");
    let bound: BTreeSet<Name> = heron_counter().bound.verbs.into_iter().collect();
    assert_eq!(powers_of(&mut vault, admitted.agent), bound, "its Grant is the version's bound");
    let owner = vault.owner_person().0;
    let made: Vec<MadeSeen> = vault.owner(verbs::MADE_FROM, &MadeFromArgs { definition: saved.made.definition }, log_place());
    assert_eq!(made, vec![MadeSeen { from: saved.made, made: admitted.agent, made_as: MadeAs::Resident, by: owner, at: made[0].at }], "one made row names the version and the giver");
    let seat: SeatOf = vault.owner(verbs::SEAT_OF, &SeatOfArgs { agent: admitted.agent }, log_place());
    assert_eq!((seat.definition, seat.version), (saved.made.definition, saved.made.version), "seat_of finds the agent's version");
    let again = refusal_of(vault.owner_answer(verbs::ADMIT, &args, log_place()));
    assert_eq!(again.word, Name::new("pack.agent_admitted_already"), "{again:?}");
    let made_after: Vec<MadeSeen> = vault.owner(verbs::MADE_FROM, &MadeFromArgs { definition: saved.made.definition }, log_place());
    assert_eq!((agents(&mut vault).len(), made_after.len()), (1, 1), "the second admit let nobody in and wrote no row");
}

/// Sentence 8, as far as the core's half reaches: an admit whose Grant names a power its caller does not hold at the
/// vault is refused before any ask is opened (never stronger than the caller), and the Owner stays the Owner. A
/// member who may not add an agent member admits none.
#[test]
fn an_admit_naming_more_than_its_caller_holds_is_refused_before_any_ask_and_admits_nobody() {
    let mut vault = Vault::installed();
    let saved = save_at_the_vault(&mut vault, heron_counter());
    let args = AdmitArgs { definition: saved.made.definition, version: saved.made.version };
    let bob = vault.let_in("Bob", Some(log_place()));
    vault.give(Holder::person(bob.person), None, &[verbs::ADMIT, verbs::GET], Reach::Vault);
    let member = refusal_of(vault.call_as(&bob.key, verbs::ADMIT, &args, log_place()));
    assert!(member.why.contains("people.invite"), "judged under the core's invite: {member:?}");
    vault.give(Holder::person(bob.person), None, &[powers::INVITE, Name::new("notes.note.list")], Reach::Vault);
    let past = refusal_of(vault.call_as(&bob.key, verbs::ADMIT, &args, log_place()));
    assert!(past.word == Name::new("gate.outside_the_place") && past.why.contains("notes.note.put"), "no power past the caller's: {past:?}");
    assert!(vault.open_asks().is_empty(), "no ask was opened");
    assert!(agents(&mut vault).is_empty(), "nobody was admitted");
    let owner = vault.owner_person();
    let who: WhoIsIn = vault.owner(Name::new("people.read"), &(), log_place());
    assert!(who.people.iter().any(|(person, _)| *person == owner), "the Owner stays");
}

/// The order's GRANT OF POWER: a person who may invite and holds every power of the bound asks once, and the ask
/// shows what its yes admits: the agent, the version's digest, its label and its Grant.
#[test]
fn the_ask_of_a_persons_admit_shows_the_versions_digest_label_and_grant() {
    let mut vault = Vault::installed();
    let saved = save_at_the_vault(&mut vault, heron_counter());
    let bob = vault.let_in("Bob", Some(log_place()));
    vault.give(Holder::person(bob.person), None, &[verbs::ADMIT, verbs::GET, powers::INVITE, Name::new("notes.note.put"), Name::new("notes.note.list")], Reach::Vault);
    let answer = vault.call_as(&bob.key, verbs::ADMIT, &AdmitArgs { definition: saved.made.definition, version: saved.made.version }, log_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let shown: Vec<Option<AdmitOfActArgs>> = vault.open_asks().into_iter().map(|ask| ask.admits).collect();
    assert_eq!(shown, vec![Some(heron_admission(saved.made.definition))], "one ask shows the version's digest, label and Grant");
    assert!(agents(&mut vault).is_empty(), "nobody is in before the yes");
}

/// A bound the core's admission cannot carry (places, or writes kept as proposals) is refused, not widened to the
/// whole vault, and names its need; nobody is let in.
#[test]
fn an_admit_from_a_bound_the_core_would_widen_is_refused_and_names_its_need() {
    let mut vault = Vault::installed();
    let mut fields = heron_counter();
    fields.bound.propose_only = true;
    let saved = save_at_the_vault(&mut vault, fields);
    let refusal = refusal_of(vault.owner_answer(verbs::ADMIT, &AdmitArgs { definition: saved.made.definition, version: saved.made.version }, log_place()));
    assert!(refusal.word == words::NOT_BUILT && refusal.why.contains("G31"), "{refusal:?}");
    assert!(agents(&mut vault).is_empty(), "nobody was admitted");
}

/// The keys this pack publishes name the rows a save writes (a caller names them in `ActInput::binds`): the state
/// row, which a switch changes, the version's entity and its form row.
#[test]
fn the_published_keys_name_the_rows_a_save_writes_and_a_switch_changes_the_state_row() {
    let mut vault = Vault::installed();
    let saved = vault.save_new(heron_counter());
    let state = state_key(&saved.made.definition);
    let body_at = |vault: &mut Vault, key: &RowKey| vault.stored_rows().into_iter().find(|(k, _)| k == key).map(|(_, row)| row.body);
    let on = body_at(&mut vault, &state).expect("the state row stands at the published key");
    for key in [version_key(&saved.made), form_key(&saved.made)] {
        assert!(body_at(&mut vault, &key).is_some(), "a row stands at {key:?}");
    }
    assert_eq!(version_key(&saved.made).key, RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, saved.version_id).key);
    vault.reopen();
    let off: Switched = vault.owner(verbs::SET_OFF, &SwitchArgs { definition: saved.made.definition }, home());
    assert!(!off.on);
    let after = body_at(&mut vault, &state).expect("the state row still stands");
    assert_ne!(after, on, "the switch wrote the row at the published key");
}

/// A definition set off while a person's admit is held: the state row the held call named changed, so the yes does
/// not apply the admission, and the act run again is refused by the definition's state (`agentdef.off`): nobody is
/// let in and no `made` row is written. The body asks the core's outcome of its admission BEFORE that refusal, so an
/// admission the core HAD applied would keep its row; no base-host path applies a person's held admission today
/// (`gate.no_key_here` at the yes: need ADMIT-HELD-KEY).
#[test]
fn a_definition_set_off_during_a_held_admit_lets_nobody_in_and_writes_no_made_row() {
    let mut vault = Vault::installed_hosted();
    let saved = save_at_the_vault(&mut vault, heron_counter());
    let bob = vault.let_in_by_account("Bob", Some(log_place()));
    vault.give(Holder::person(bob), None, &[verbs::ADMIT, verbs::GET, powers::INVITE, Name::new("notes.note.put"), Name::new("notes.note.list")], Reach::Vault);
    let answer = vault.signed_in(bob, verbs::ADMIT, &AdmitArgs { definition: saved.made.definition, version: saved.made.version }, log_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let off: Switched = vault.owner(verbs::SET_OFF, &SwitchArgs { definition: saved.made.definition }, log_place());
    assert!(!off.on);
    let (_, refused) = vault.confirm_every_open_ask();
    assert_eq!(refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![words::OFF], "the admission not applied is refused by the state");
    let made: Vec<MadeSeen> = vault.owner(verbs::MADE_FROM, &MadeFromArgs { definition: saved.made.definition }, log_place());
    assert_eq!((agents(&mut vault).len(), made.len()), (0, 0), "no agent is in, and no made row stands for one");
}

/// A definition retired while a person's admit is held: retire changes the state row the held call named, so the yes
/// does not apply the admission, and the act run again is refused by the definition's state with its own word
/// (`agentdef.retired`), not as a definition that is not there: nobody is let in and no `made` row is written.
#[test]
fn a_definition_retired_during_a_held_admit_is_refused_retired_and_writes_no_made_row() {
    let mut vault = Vault::installed_hosted();
    let saved = save_at_the_vault(&mut vault, heron_counter());
    let bob = vault.let_in_by_account("Bob", Some(log_place()));
    vault.give(Holder::person(bob), None, &[verbs::ADMIT, verbs::GET, powers::INVITE, Name::new("notes.note.put"), Name::new("notes.note.list")], Reach::Vault);
    let answer = vault.signed_in(bob, verbs::ADMIT, &AdmitArgs { definition: saved.made.definition, version: saved.made.version }, log_place());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "{answer:?}");
    let retired: Switched = vault.owner(verbs::RETIRE, &SwitchArgs { definition: saved.made.definition }, log_place());
    assert!(retired.retired);
    let (_, refused) = vault.confirm_every_open_ask();
    assert_eq!(refused.iter().map(|r| r.word.clone()).collect::<Vec<_>>(), vec![words::RETIRED], "the admission not applied is refused by the state: {refused:?}");
    let made: Vec<MadeSeen> = vault.owner(verbs::MADE_FROM, &MadeFromArgs { definition: saved.made.definition }, log_place());
    assert_eq!((agents(&mut vault).len(), made.len()), (0, 0), "no agent is in, and no made row stands for one");
}
