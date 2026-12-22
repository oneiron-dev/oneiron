//! The declaration's own tests.

use crate::declaration;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
}

/// The forms of `model.slot` copied in `forms::slot` read and write the same bytes as model-routing's own (the
/// guide's mistake 15: a form spelled from memory). One request each way, one answer each way, one describe.
#[test]
fn the_slot_forms_are_model_routings_byte_for_byte() {
    use crate::forms::slot as mine;
    use pack_model_routing::forms as theirs;
    let route = theirs::Route { provider: "this-machine".into(), codec: "local".into(), host: None, base_path: String::new(), login: None };
    let request = theirs::SlotRequest {
        kind: theirs::CallKind::Embed,
        model: "example-embed".into(),
        route,
        messages: vec![theirs::Message { role: theirs::Role::User, parts: vec![theirs::Part::Text { text: "a line".into(), signature: None }] }],
        tools: Vec::new(),
        params: [("temperature".to_string(), "0".to_string())].into(),
        provider_options: Default::default(),
        schema: None,
        deadline: None,
        limits: theirs::ModelLimits { context_tokens: 512, ..Default::default() },
        voice: None,
        raw_controls: Vec::new(),
    };
    let on_route = theirs::SlotRequestOnRoute { request, route_name: "model.route.example-embed-here".into() };
    let bytes = postcard::to_allocvec(&on_route).unwrap();
    let read: mine::SlotRequestOnRoute = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(read.request.kind, mine::CallKind::Embed);
    assert_eq!(read.route_name, "model.route.example-embed-here");
    assert_eq!(postcard::to_allocvec(&read).unwrap(), bytes);

    let failed = crate::slot_failure::unserved_answer(crate::slot_failure::Unserved::NotReady);
    let answer_bytes = postcard::to_allocvec(&failed).unwrap();
    let theirs_failed: theirs::SlotAnswer = postcard::from_bytes(&answer_bytes).unwrap();
    assert!(matches!(&theirs_failed, theirs::SlotAnswer::Failed(f) if f.class == theirs::FailureClass::NotSent && f.detail == "local.not_ready"));
    assert_eq!(postcard::to_allocvec(&theirs_failed).unwrap(), answer_bytes);

    let usage = mine::Usage { input: mine::InputUsage { total: 3, ..Default::default() }, output: mine::OutputUsage::default() };
    let served = crate::served_at_home::served(vec![mine::Part::Vector { values: vec![0.25, -1.0] }], mine::Finish::Stop, Some(usage), None);
    let served_bytes = postcard::to_allocvec(&served).unwrap();
    let theirs_served: theirs::SlotAnswer = postcard::from_bytes(&served_bytes).unwrap();
    assert_eq!(postcard::to_allocvec(&theirs_served).unwrap(), served_bytes);

    let here = crate::this_machine::described(vec![mine::ModelHere { model: "example-embed".into(), ready: true, kinds: vec![mine::CallKind::Embed, mine::CallKind::Image] }]);
    let here_bytes = postcard::to_allocvec(&here).unwrap();
    let theirs_here: theirs::SlotDescribed = postcard::from_bytes(&here_bytes).unwrap();
    assert!(theirs_here.serve_keeps_no_answer && theirs_here.models[0].kinds == vec![theirs::CallKind::Embed, theirs::CallKind::Image]);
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
    declaration_pin::holds(&[crate::declaration()], "0.1.0 463167aaf3ab4adf618c838c668ab64fdea1ce4bfc4aaf6f938950dae5a0c26a");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
