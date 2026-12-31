//! The declaration's own tests.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

#[test]
fn local_inference_declares_compiled_body_for_host_entry() {
    assert!(matches!(
        declaration().body,
        core_pack_api::BodyForm::Compiled
    ));
}

/// The names the pack declares are under its own name, every key is NORMAL (ruling (a)), every word is declared.
#[test]
fn every_name_is_the_packs_own_and_every_key_is_normal() {
    let d = declaration();
    for verb in &d.verbs {
        assert!(verb.name.as_str().starts_with("local."), "{}", verb.name);
    }
    for key in &d.keys {
        assert!(key.name.as_str().starts_with("local."), "{}", key.name);
        assert!(!matches!(key.set_by, core_pack_api::decls::setting::SetBy::Risky), "{} is risky", key.name);
    }
    assert!(d.kinds.iter().all(|kind| kind.name.as_str().starts_with("local.")));
    assert_eq!(d.words.error_words.len(), crate::words::ALL.len());
}

/// The Grant the pack asks for itself holds its fetch job and its two `model.slot` fill entries
/// (the Gate's `judge_fill_power` judges every fill entry against the filler pack's own Grant).
#[test]
fn the_packs_own_grant_holds_the_fetch_job_and_slot_entries() {
    let powers: Vec<_> = declaration().grant_asked.powers.into_iter().collect();
    assert_eq!(
        powers,
        vec![
            crate::verbs::SLOT_DESCRIBE,
            crate::verbs::SLOT_SERVE,
            crate::jobs::FETCH,
        ]
    );
}

/// A member reads status only: want and drop are the Owner's until an act names the machine it runs on (GITB-N2).
#[test]
fn a_member_reads_status_only_until_an_act_names_its_machine() {
    let presets = declaration().words.role_presets;
    assert_eq!(presets.len(), 1);
    assert_eq!(presets[0].powers, vec![crate::verbs::STATUS]);
}

/// The fetch job retries after the brief's keys' defaults: 5 s first, doubling, at most 60 s.
#[test]
fn the_fetch_jobs_back_off_is_the_keys_defaults() {
    use core_pack_api::decls::schedule::Backoff;
    let d = declaration();
    let int = |name| d.keys.iter().find(|key| key.name == name).map(|key| key.default.clone());
    assert_eq!(int(crate::keys::FETCH_RETRY_FIRST_SECS), Some(core_pack_api::decls::setting::Value::Int(5)));
    assert_eq!(int(crate::keys::FETCH_RETRY_LONGEST_SECS), Some(core_pack_api::decls::setting::Value::Int(60)));
    assert_eq!(d.jobs[0].backoff, Backoff { first_ms: 5_000, cap_ms: Some(60_000) });
}

/// The declared defaults are the numbers the ported modules' own `Default`s hold.
#[test]
fn the_declared_defaults_are_the_old_codes_numbers_in_every_module() {
    use crate::dispatch_turns::DispatchCaps;
    use crate::engine_preference::PreferenceMargins;
    use crate::keys;
    use crate::session_planner::{ParkSettings, PlannerSettings};
    use core_pack_api::decls::setting::Value;
    let (caps, margins) = (DispatchCaps::default(), PreferenceMargins::default());
    let (park, planner) = (ParkSettings::default(), PlannerSettings::default());
    let numbers = [
        (keys::DISPATCH_LIVE_STREAK_CAP, caps.live_streak_cap as u64),
        (keys::DISPATCH_LIVE_BATCH_CAP, caps.live_batch_cap as u64),
        (keys::DISPATCH_BULK_BATCH_CAP, caps.bulk_batch_cap as u64),
        (keys::DISPATCH_LIVE_PENDING_CAP, caps.live_pending_cap as u64),
        (keys::DISPATCH_BULK_PENDING_CAP, caps.bulk_pending_cap as u64),
        (keys::ENGINE_PREFERRED_P50_GAIN_PERMILLE, u64::from(margins.p50_gain_permille)),
        (keys::ENGINE_PREFERRED_P95_SLACK_PERMILLE, u64::from(margins.p95_slack_permille)),
        (keys::SESSION_PARK_IDLE_AFTER_SECS, park.idle_after_secs),
        (keys::SESSION_SNAPSHOT_MIN_FRONTIER_TOKENS, park.snapshot_min_frontier_tokens),
        (keys::SESSION_PLANNER_BINDINGS, planner.bindings as u64),
    ];
    let declared = declaration().keys;
    for (name, number) in numbers {
        let key = declared.iter().find(|key| key.name == name).expect("the key is declared");
        assert_eq!(key.default, Value::Int(number as i64), "{name}");
    }
}

/// Drop's answer is its undo's input (the pin it dropped), and want and drop undo each other.
#[test]
fn a_drops_answer_carries_the_pin_its_undo_wants_again() {
    let d = declaration();
    let verb = |name| d.verbs.iter().find(|verb| verb.name == name).unwrap().clone();
    let (want, drop) = (verb(crate::verbs::WANT), verb(crate::verbs::DROP));
    assert_eq!(drop.output, want.input);
    assert_eq!(want.output, drop.input);
}

/// `local.no_such_weights`, which no verb ended in, is not declared; the words a call is answered with are declared.
#[test]
fn the_word_no_verb_ended_in_is_not_declared_and_the_unserved_words_are() {
    use crate::slot_failure::{Unserved, unserved_answer};
    let declared = declaration().words.error_words;
    assert!(!declared.iter().any(|word| word.as_str() == "local.no_such_weights"));
    for why in [Unserved::NotReady, Unserved::NoMemory, Unserved::HashMismatch] {
        let crate::forms::slot::SlotAnswer::Failed(failure) = unserved_answer(why) else { panic!() };
        assert!(declared.iter().any(|word| word.as_str() == failure.detail), "{}", failure.detail);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.4.0 cb34f89c460458ee5889968da23cfaa08096e33fda13ac0ffb0a7eebea19a51e");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
