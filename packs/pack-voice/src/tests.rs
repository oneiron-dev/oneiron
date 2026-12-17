//! The declaration and the forms. The pure modules carry their own tests beside their code.

use crate::forms::{CallStart, PartIn, SayAsked, SessionPart, read_exactly};
use crate::{body, declaration, keys, receipt_words, verbs, words};
use core_pack_api::CompiledBody;
use core_pack_api::decls::setting::SetBy;

#[test]
fn the_declaration_validates_and_the_body_is_pinned_to_it() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(d.pin(), declaration().pin(), "the pin is stable");
}

#[test]
fn the_declaration_names_three_verbs_one_kind_of_row_that_goes_with_a_person_and_no_job_hook_port_or_outside_request() {
    let d = declaration();
    let names: Vec<_> = d.verbs.iter().map(|v| v.name.clone()).collect();
    assert_eq!(names, [verbs::SESSION, verbs::SAY, verbs::SESSIONS]);
    // The one kind: the row of a live call. It goes with the person it is keyed by and stays on the call's machine.
    let kinds: Vec<_> = d.kinds.iter().map(|kind| (kind.name.clone(), kind.goes_with.clone(), kind.travels())).collect();
    assert_eq!(kinds, [(crate::kinds::CALL, vec![crate::kinds::PERSON], false)]);
    assert!(d.jobs.is_empty() && d.hooks.is_empty() && d.hears.is_empty() && d.work.is_empty());
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty(), "no port offered, none filled");
    assert_eq!(d.requests, Default::default(), "the body names no request outside the vault");
    assert!(d.verbs.iter().all(|v| v.ports.is_empty()), "no verb reaches a port");
    assert!(d.effects.iter().all(|e| !e.guarded), "no guarded effect");
    assert_eq!(d.words.receipt_words, receipt_words::ALL);
    assert_eq!(d.words.error_words, words::ALL);
}

#[test]
fn the_answers_of_say_and_of_a_part_of_a_call_are_not_kept_and_every_key_is_normal() {
    let d = declaration();
    for verb in [verbs::SESSION, verbs::SAY] {
        let decl = d.verbs.iter().find(|v| v.name == verb).unwrap();
        assert!(decl.answer_not_kept && decl.is_write(), "{verb}: sound and words are in no kept answer");
    }
    assert!(d.keys.iter().all(|k| k.set_by == SetBy::Normal), "the brief's ruling (a): no key stands before a loss");
    assert!(d.keys.iter().any(|k| k.name == keys::CLAUSE_MAX_BYTES));
}

#[test]
fn a_member_holds_say_and_sessions_and_no_preset_gives_a_call() {
    let d = declaration();
    for preset in &d.words.role_presets {
        assert!(!preset.powers.contains(&verbs::SESSION), "{}: a call is started under the Owner's Grant alone", preset.role);
    }
    let member = d.words.role_presets.iter().find(|p| p.role.as_str() == "member").unwrap();
    assert_eq!(member.powers, [verbs::SAY, verbs::SESSIONS]);
}

#[test]
fn a_form_with_bytes_after_it_is_not_read() {
    let asked = SayAsked { text: "hello".into(), voice: None };
    let mut bytes = postcard::to_allocvec(&asked).unwrap();
    assert_eq!(read_exactly::<SayAsked>(&bytes), Some(asked));
    bytes.push(0);
    assert_eq!(read_exactly::<SayAsked>(&bytes), None);
}

#[test]
fn the_body_reads_its_own_forms_before_an_act_is_held() {
    use core_pack_api::ActInput;
    let frame = |args: Vec<u8>| ActInput { args, ..ActInput::default() }.encode();
    let start = CallStart { sample_rate: 16_000, channels: 1, language: "en".into(), thread: None, voice: None };
    let part = SessionPart { state: None, at_ms: 0, part: PartIn::Start(start) };
    let body = body();
    assert!(body.reads_input(&verbs::SESSION, &frame(postcard::to_allocvec(&part).unwrap())));
    assert!(!body.reads_input(&verbs::SESSION, &frame(vec![0xff, 0xff])));
    assert!(!body.reads_input(&verbs::SAY, &frame(vec![0xff])));
    assert!(body.reads_input(&verbs::SESSIONS, &frame(Vec::new())));
    assert!(!body.reads_input(&verbs::SESSIONS, &frame(vec![1])));
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 9b3dc6b29dffcef6cd5b390d76148dc01c457c4b52ea357fb999dda2cf5038e0",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
