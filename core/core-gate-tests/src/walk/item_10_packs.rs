//! Item 10 of "What a bare node can do": "Install a pack, switch it off, remove it while keeping
//! the declaration that explains the rows it leaves behind; and tell an agent what this vault
//! knows, what it can call here, and what it can call on another machine."
//!
//! The pack is the walk's own `walknote` (`test_pack.rs`), compiled into the build: its declaration
//! and its body are handed to `open`, and it is inert until installed (PK-4).

use super::bench::*;
use super::test_pack::{self, COUNT, NOTE, PACK, WRITE};
use crate::Gate;
use crate::core_body::part_a::pack::{CatalogueAnswer, CatalogueListing, Nothing, PackGrantArgs, VerbListed, VerdictArgs, GIVE_GRANT, RECORD_VERDICT};
use crate::core_body::part_b::grant::Shown;
use core_decls::grant::Holder;
use core_grant::{GrantState, Reach};
use crate::open::Start;
use core_pack::PackState;
use core_rows::store::View;
use std::sync::Arc;

/// A vault of start A whose build carries the `walknote` pack.
pub(super) fn start_a_with_walknote(f: &Folders) -> Gate {
    opened(open_with(f, Start::OwnersKey, at(1_000), |a| {
        a.compiled = vec![test_pack::declaration()];
        a.bodies = vec![Arc::new(test_pack::Body)];
    }))
}

fn catalogue(gate: &mut Gate, name: &str) -> CatalogueListing {
    let me = owner(gate);
    done_as(call(gate, me, name, "pack.list_catalogue", &Nothing, vault_place(), at(7_000)))
}

fn state_of(gate: &mut Gate, name: &str) -> Option<PackState> {
    catalogue(gate, name).packs.into_iter().find(|p| p.name == PACK).map(|p| p.state)
}

fn by_name(gate: &mut Gate, name: &str, verb: &str, t: crate::Times) -> CatalogueAnswer {
    let me = owner(gate);
    done_as(call(gate, me, name, verb, &PACK, vault_place(), t))
}

/// Installs `walknote`: the Owner's hold of code is off by default, so the pack is active at once, its answer warns
/// that its own tests have not passed yet, and a lift of the hold after it finds nothing held.
pub(super) fn install_walknote(gate: &mut Gate) {
    let me = owner(gate);
    let installed: CatalogueAnswer = done_as(call_raw(gate, me, "install", "pack.install", test_pack::declaration().encode(), vault_place(), at(7_100)));
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active), "code an install brings runs at once");
    assert_eq!(installed.warnings, vec![core_decls::pack::warnings::CODE_NOT_TESTED_YET]);
    let lifted = by_name(gate, "lift", "pack.lift_hold", at(7_110));
    assert_eq!(lifted.warnings, vec![core_decls::pack::warnings::NOTHING_WAS_HELD]);
}

pub(super) fn write_note(gate: &mut Gate, name: &str, text: &str, t: crate::Times) -> crate::CallAnswer {
    let me = owner(gate);
    call(gate, me, name, WRITE.as_str(), &text.to_string(), home(), t)
}

/// 10.1 Install a pack (a candidate, its hold lifted by the Owner), its verbs run; 10.2 switch it
/// off: its verbs no longer run and its rows stay; 10.3 remove it: the catalogue keeps its
/// declaration, the tables still know its kind, and its row is still read through the core.
#[test]
fn item_10_a_pack_is_installed_switched_off_and_removed_keeping_the_declaration_of_its_rows() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    // Inert before the install.
    assert_eq!(word(write_note(&mut gate, "before", "early", at(7_000))), crate::words::NO_SUCH_VERB);
    install_walknote(&mut gate);
    done(write_note(&mut gate, "write", "the first note", at(7_200)));
    let me = owner(&gate);
    let n: u32 = done_as(call(&mut gate, me, "count", COUNT.as_str(), &(), home(), at(7_210)));
    assert_eq!(n, 1);
    // 10.2 Switched off.
    let off = by_name(&mut gate, "off", "pack.switch_off", at(7_300));
    assert_eq!(off.row.map(|r| r.state), Some(PackState::Off));
    assert!(write_note(&mut gate, "write when off", "the second note", at(7_310)).is_refused(), "its verbs do not run");
    assert!(gate.store.snapshot().get(&test_pack::note_key("the first note")).is_some(), "its rows stay (PK-1)");
    // 10.3 Removed, the declaration kept.
    let removed = by_name(&mut gate, "remove", "pack.remove", at(7_400));
    assert_eq!(removed.row.as_ref().map(|r| r.state), Some(PackState::Removed));
    let listing = catalogue(&mut gate, "catalogue");
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("the removed pack is still in the catalogue");
    assert_eq!(entry.pin_in_force, Some(test_pack::declaration().pin()), "the declaration that explains its rows is kept");
    assert!(gate.tables.kinds.contains(&NOTE), "the tables still know its kind");
    assert!(gate.store.snapshot().get(&test_pack::note_key("the first note")).is_some(), "its row is left behind, kept");
    assert_eq!(state_of(&mut gate, "state"), Some(PackState::Removed));
}

/// 10.4 Tell an agent what this vault knows (the catalogue, each pack with its state) and what it
/// can call (every verb in force with its owner), read here by the Owner (no agent can be proved
/// on a bare node: item 2).
#[test]
fn item_10_the_vault_tells_what_it_knows_and_which_verbs_are_in_force() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    install_walknote(&mut gate);
    let listing = catalogue(&mut gate, "catalogue");
    let names: Vec<String> = listing.packs.iter().map(|p| format!("{}={:?}", p.name, p.state)).collect();
    assert!(names.iter().any(|n| n == "walknote=Active"), "{names:?}");
    assert!(listing.packs.iter().any(|p| p.name == core_pack::CORE), "the core's own row: {names:?}");
    let me = owner(&gate);
    let verbs: Vec<VerbListed> = done_as(call(&mut gate, me, "verbs", "pack.list_verbs", &Nothing, vault_place(), at(7_500)));
    assert!(verbs.iter().any(|v| v.name == WRITE && v.owner == PACK && v.writes));
    assert!(verbs.iter().any(|v| v.name.as_str() == "memory.put_record" && v.owner == core_pack::CORE));
}

/// 10.5 "what it can call here": the verbs an agent can call on THIS machine, and whether each
/// pack runs here. Through `call` the Gate's step hands the listings the table of verbs and the
/// bodies this machine has (`call/hands.rs`, `Hands::VerbTable`; verbs-a-18 mended): before the
/// install `walknote.write` is not listed (its call is refused `gate.no_such_verb`), after it it
/// is; every pack of the catalogue says what it is here.
#[test]
fn item_10_the_vault_tells_an_agent_what_it_can_call_here() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    let me = owner(&gate);
    let verbs: Vec<VerbListed> = done_as(call(&mut gate, me, "verbs", "pack.list_verbs", &Nothing, vault_place(), at(7_000)));
    assert!(!verbs.iter().any(|v| v.name == WRITE), "a verb of a pack that is not installed cannot be called here");
    assert!(verbs.iter().any(|v| v.name.as_str() == "memory.put_record"), "the core's verbs run here");
    let listing = catalogue(&mut gate, "catalogue");
    assert!(listing.packs.iter().all(|p| p.here.is_some()), "each pack says whether it runs here");
    install_walknote(&mut gate);
    let verbs: Vec<VerbListed> = done_as(call(&mut gate, me, "verbs after", "pack.list_verbs", &Nothing, vault_place(), at(7_600)));
    assert!(verbs.iter().any(|v| v.name == WRITE && v.owner == PACK), "installed and active: listed");
    let listing = catalogue(&mut gate, "catalogue after");
    let entry = listing.packs.iter().find(|p| p.name == PACK).expect("walknote");
    assert_eq!(entry.here, Some(crate::core_body::part_a::pack::BodyHereAnswer::Active));
}

/// 10.1 with the core's test run: a pack that carries code lands as a candidate; the verdict of
/// its test run, recorded by the Owner through `pack.record_verdict` (gate-j2-12 mended), makes it
/// active and its verbs run; a failed verdict leaves a refused candidate whose verbs never run.
#[test]
fn item_10_a_candidate_is_made_active_by_the_verdict_of_its_test_run() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    let me = owner(&gate);
    // The test is about the hold: the Owner turns Pack's Setting on first (it is off by default).
    done(call(&mut gate, me, "hold code until tested", "setting.set", &core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) }, vault_place(), at(7_050)));
    let installed: CatalogueAnswer = done_as(call_raw(&mut gate, me, "install", "pack.install", test_pack::declaration().encode(), vault_place(), at(7_100)));
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Candidate));
    let wrong = VerdictArgs { pack: PACK, hash: test_pack::paid_declaration().content_hash(), passed: true };
    assert_eq!(word(call(&mut gate, me, "verdict for another hash", RECORD_VERDICT.as_str(), &wrong, vault_place(), at(7_110))), core_pack::words::VERDICT_FOR_OTHER_HASH);
    let verdict = VerdictArgs { pack: PACK, hash: test_pack::declaration().content_hash(), passed: true };
    let tested: CatalogueAnswer = done_as(call(&mut gate, me, "verdict", RECORD_VERDICT.as_str(), &verdict, vault_place(), at(7_120)));
    assert_eq!(tested.row.map(|r| (r.state, r.verdict.map(|v| v.passed))), Some((PackState::Active, Some(true))));
    done(write_note(&mut gate, "write", "a tested note", at(7_200)));
    // A failed test run.
    let g = Folders::new();
    let mut other = start_a_with_walknote(&g);
    let me = owner(&other);
    done(call(&mut other, me, "hold code until tested", "setting.set", &core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) }, vault_place(), at(7_050)));
    done(call_raw(&mut other, me, "install", "pack.install", test_pack::declaration().encode(), vault_place(), at(7_100)));
    let failed = VerdictArgs { passed: false, ..verdict };
    let tested: CatalogueAnswer = done_as(call(&mut other, me, "failed verdict", RECORD_VERDICT.as_str(), &failed, vault_place(), at(7_120)));
    assert_eq!(tested.row.map(|r| r.state), Some(PackState::RefusedCandidate));
    assert!(write_note(&mut other, "write", "never", at(7_200)).is_refused(), "a refused candidate's verbs never run");
}

/// The pack's own Grant (DESIGN.md 4.3 item 13: "A Grant of its own for jobs and hooks: given at
/// install or later, shown, revocable"): after the install, the Owner gives `walkgrant` exactly
/// the powers its declaration asks (`pack.give_grant`, gate-j2-13 mended); `grant.show` shows it,
/// held by the pack; `grant.take_back` ends it. A pack that asks for no power is given nothing.
#[test]
fn item_10_a_pack_is_given_its_own_grant_after_the_install_shown_and_taken_back() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    let me = owner(&gate);
    let installed: CatalogueAnswer = done_as(call_raw(&mut gate, me, "install walkgrant", "pack.install", test_pack::asking_declaration().encode(), vault_place(), at(7_100)));
    assert_eq!(installed.row.map(|r| r.state), Some(PackState::Active), "no code: active at once");
    let pack = crate::judge::pack_holder(&test_pack::ASKER);
    let shown = |gate: &mut Gate, name: &str, t| -> Vec<(core_grant::Grant, GrantState)> {
        let s: Shown = done_as(call(gate, me, name, "grant.show", &(), vault_place(), at(t)));
        s.grants.into_iter().filter(|(g, _)| g.holder == pack).collect()
    };
    // The commit that puts a pack in force gives it the Grant it asked for, as far as the installer may give: nothing
    // is given by hand after the install.
    let given = shown(&mut gate, "after the install", 7_150);
    assert_eq!(given.len(), 1, "the install's own commit gives the pack its Grant");
    assert_eq!((given[0].0.powers.clone(), given[0].1), (test_pack::asking_declaration().grant_asked.powers, GrantState::Standing));
    let grant = given[0].0.id;
    done(call(&mut gate, me, "take it back", "grant.take_back", &core_grant::fold::TakeBack { grant }, vault_place(), at(7_300)));
    assert_eq!(shown(&mut gate, "taken back", 7_310).iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![GrantState::Ended]);
    install_walknote(&mut gate);
    let r = call(&mut gate, me, "nothing asked", GIVE_GRANT.as_str(), &PackGrantArgs { pack: PACK, reach: Reach::Vault }, vault_place(), at(7_400));
    assert_eq!(word(r), core_grant::words::MISSING_POWER, "walknote asks for no power");
    let _ = Holder::person(first_person(&gate));
}

/// 10.4 "what it can call on another machine".
///
/// WHAT: "tell an agent ... what it can call on another machine" (DESIGN.md 4.3 item 12: a verb
/// whose body is not here is passed to a machine that has it).
/// WHAT HAPPENED: no verb answers it. The listings say what runs HERE (10.5); `VerbBody::NotHere`
/// exists in the table of verbs, but passing an act on is not built (`call.rs` refuses
/// `gate.not_available_here`, TRIAL[gate-g6-6]) and no notion records which bodies another machine
/// has (Machine's profile names none; Replica carries no such row), so there is nothing to list.
/// WHERE: `call.rs` `run_body` (`NotHere`); no row of any notion for another machine's bodies.
/// WHOSE: GAP: what other machines can run is kept by no module (design: DESIGN.md 4.3 item 12).
#[test]
#[ignore = "GAP: no module keeps which bodies another machine has, and passing an act on is not built (gate-g6-6); the listings say only what runs here"]
fn item_10_the_vault_tells_an_agent_what_it_can_call_on_another_machine() {
    let f = Folders::new();
    let mut gate = start_a_with_walknote(&f);
    let me = owner(&gate);
    let listing = catalogue(&mut gate, "catalogue");
    let core = listing.packs.iter().find(|p| p.name == core_pack::CORE).expect("the core");
    assert!(matches!(core.here, Some(_)), "the listing says where each pack runs");
    let elsewhere: Vec<VerbListed> = done_as(call(&mut gate, me, "elsewhere", "pack.list_verbs_elsewhere", &Nothing, vault_place(), at(7_000)));
    assert!(elsewhere.is_empty());
}
