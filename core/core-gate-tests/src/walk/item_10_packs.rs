//! Item 10 of "What a bare node can do": "Install a pack, switch it off, remove it while keeping
//! the declaration that explains the rows it leaves behind; and tell an agent what this vault
//! knows, what it can call here, and what it can call on another machine."
//!
//! The pack is the walk's own `walknote` (`test_pack.rs`), compiled into the build: its declaration
//! and its body are handed to `open`, and it is inert until installed (PK-4).

use super::bench::*;
use super::test_pack::{self, PACK, WRITE};
use crate::Gate;
use crate::core_body::part_a::pack::{CatalogueAnswer, CatalogueListing, Nothing, VerbListed, VerdictArgs, RECORD_VERDICT};
use crate::open::Start;
use core_pack::PackState;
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

pub(super) fn write_note(gate: &mut Gate, name: &str, text: &str, t: crate::Times) -> crate::CallAnswer {
    let me = owner(gate);
    call(gate, me, name, WRITE.as_str(), &text.to_string(), home(), t)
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
