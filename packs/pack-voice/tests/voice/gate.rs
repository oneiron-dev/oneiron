//! The sentences of the pack's gate, as doors through the base host and the real Gate, each named as what it
//! proves. A sentence the core or another pack cannot carry yet is NOT PASSED in the pack's notes; where a part
//! of it holds today, the test here is named for that part alone.

use super::stand_ins::*;
use core_gate::types::{CallAnswer, Receipt};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActInput, Audience};
use pack_model_routing::forms::CallKind;
use pack_voice::forms::{CallStart, PartIn, PartOut, SayAsked, SessionPart, SessionParts, SessionsLive, SoundPart};
use pack_voice::{keys, kinds, receipt_words, verbs, words};
use proofs_host::{Vault, refused};
use std::collections::BTreeMap;

fn set(vault: &mut Vault, key: Name, value: Value) {
    let answer = vault.set(None, key, value);
    assert!(matches!(answer, CallAnswer::Done { .. }), "the Owner sets the key: {answer:?}");
}

fn start() -> CallStart {
    CallStart { sample_rate: SAMPLE_RATE, channels: 1, language: "en".to_string(), thread: None, voice: None }
}

/// One part of a call by the Owner, heard by `audience`: the parts out, the state, and the receipt.
fn one_part(vault: &mut Vault, state: Option<Vec<u8>>, at_ms: u64, part: PartIn, audience: &[Audience]) -> (SessionParts, Receipt) {
    let args = postcard::to_allocvec(&SessionPart { state, at_ms, part }).expect("plain data");
    let answer = vault.owner_frame(verbs::SESSION, ActInput { args, audience: audience.to_vec(), ..ActInput::default() }, home());
    let CallAnswer::Done { output, receipt } = answer else { panic!("the Owner's part is done: {answer:?}") };
    (proofs_host::decode(&output), receipt)
}

/// The same, as the caller's player goes on: after a part that ends in a clause of sound it asks for the next
/// clause (`More`, heard by the same people) until the reply is rendered or stopped. The parts out are all of
/// them in order; the state and the receipt are the last part's.
fn part(vault: &mut Vault, state: Option<Vec<u8>>, at_ms: u64, part: PartIn, audience: &[Audience]) -> (SessionParts, Receipt) {
    let (mut all, mut receipt) = one_part(vault, state, at_ms, part, audience);
    while let Some(PartOut::Sound { epoch, .. }) = all.parts.last() {
        let (more, next) = one_part(vault, Some(all.state), at_ms, PartIn::More { epoch: *epoch }, audience);
        all = SessionParts { state: more.state, parts: all.parts.into_iter().chain(more.parts).collect() };
        receipt = next;
    }
    (all, receipt)
}

/// Half a second of sound the person made, ended.
fn utterance() -> PartIn {
    PartIn::Sound { pcm: vec![7; SAMPLE_RATE as usize], stopped: true }
}

/// The raw sound this pack hands out for `text`, as a witness: only an answer of a `voice.*` verb carries it so
/// (the hub's forms carry a clip in base64).
fn handed_out(text: &str) -> Vec<u8> {
    sound_of(text)
}

// Sentence 7.
#[test]
fn a_member_with_no_grant_that_names_voice_session_is_refused_by_the_gate_and_the_body_is_not_called_and_the_owners_call_starts() {
    let mut vault = vault();
    let member = vault.let_in("member-a", Some(home()));
    let first = SessionPart { state: None, at_ms: 0, part: PartIn::Start(start()) };
    // The member's part is one the body would take: the Owner's same part, below, is done.
    let refusal = refused(vault.call_as(&member.key, verbs::SESSION, &first, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "the Gate refused, not the body: {refusal}");
    assert!(refusal.why.contains("voice.session"), "the refusal names the power that is missing: {refusal}");
    // The same member holds `voice.sessions` and `voice.say` by the role preset, at the place they are a member of.
    let live = vault.call_as(&member.key, verbs::SESSIONS, &(), home());
    assert!(matches!(live, CallAnswer::Done { .. }), "{live:?}");
    let said = vault.call_as(&member.key, verbs::SAY, &SayAsked { text: "hello there".to_string(), voice: None }, home());
    assert!(matches!(said, CallAnswer::Done { .. }), "a member says a text aloud: {said:?}");
    // A member of another place, with the preset's powers there, does not say a word here.
    let other = vault.let_in("member-b", Some(elsewhere()));
    let refusal = refused(vault.call_as(&other.key, verbs::SAY, &SayAsked { text: "hello".to_string(), voice: None }, home()));
    assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    let (started, receipt) = part(&mut vault, None, 0, PartIn::Start(start()), &[]);
    assert!(started.parts.is_empty() && !started.state.is_empty() && receipt.verb == verbs::SESSION, "the Owner's call starts");
}

// Reading lines 6 and 7, through the real Gate and the real Setting: with `voice.transcripts.keep` off nothing of a
// call may be kept, and the pack does not yet prove that no inner call of a call keeps it; so such a call does not start,
// and a live call whose keeping the Owner switches off hears no more. No request of it reaches a filler.
#[test]
fn with_voice_transcripts_keep_off_a_call_does_not_start_or_hear_and_a_text_is_not_said_and_the_refusal_names_the_key_and_no_request_reaches_a_filler() {
    let mut vault = vault();
    let (live, _) = part(&mut vault, None, 0, PartIn::Start(start()), &[]);
    set(&mut vault, keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let first = SessionPart { state: None, at_ms: 0, part: PartIn::Start(start()) };
    let refusal = refused(vault.owner_answer(verbs::SESSION, &first, home()));
    assert_eq!(refusal.word, words::KEEPING_OFF_NOT_SERVED);
    assert!(refusal.why.contains("voice.transcripts.keep") && refusal.why.contains("no inner call"), "the refusal names the key that lets the call through, and why: {refusal}");
    let sound = SessionPart { state: Some(live.state.clone()), at_ms: 1_000, part: utterance() };
    assert_eq!(refused(vault.owner_answer(verbs::SESSION, &sound, home())).word, words::KEEPING_OFF_NOT_SERVED);
    // One rule for both doors: a text is not said aloud either (the kept answer of the speech call would hold it).
    let said = vault.owner_answer(verbs::SAY, &SayAsked { text: "hello there".to_string(), voice: None }, home());
    assert_eq!(refused(said).word, words::KEEPING_OFF_NOT_SERVED);
    assert_eq!(asked(&mut vault), Vec::new(), "nothing was heard and nothing spoken: no request reached a filler");
    assert_eq!(vault.tables_holding(&vec![7_u8; 64]), Vec::<String>::new(), "and the sound handed in is in no stored row");
    vault.reopen();
    // The live call is still ended, and its row goes.
    let (ended, _) = part(&mut vault, Some(live.state), 2_000, PartIn::HangUp, &[]);
    assert_eq!(ended.parts, [PartOut::Ended]);
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::CALL));
    vault.reopen();
}

// Sentence 5, as far as it holds: `voice.sessions` reads the calls' rows, so this door can fail. After a close, a
// reopen and a tick, a call that ENDED is not listed and no ask and no row of it is left. TODAY a call that was live
// at the close is still listed after it: its state is with its caller, who goes on where it was, and no act stays
// open for the length of a call to end with the process (the core's G75). The turns are the stand-in's for `talk`.
#[test]
fn voice_sessions_lists_a_live_call_and_today_still_after_a_close_a_reopen_and_a_tick_and_once_the_call_ended_no_call_no_ask_and_no_row_of_it_is_left() {
    let mut vault = vault();
    let with = [Audience::Person(vault.let_in("guest-a", Some(home())).person.into())];
    let none: SessionsLive = vault.owner(verbs::SESSIONS, &(), home());
    assert_eq!(none, SessionsLive::default(), "no call was started");
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &with);
    let (answered, _) = part(&mut vault, Some(started.state), 1_000, utterance(), &with);
    vault.reopen();
    vault.ticks(1);
    let live: SessionsLive = vault.owner(verbs::SESSIONS, &(), home());
    assert_eq!(live.calls.iter().map(|call| call.place).collect::<Vec<_>>(), [home()], "TODAY: the call is still live, and it is listed at its place");
    assert!(vault.open_asks().is_empty(), "no ask of the call is open");
    // The call lives in the state its caller holds: the next part is taken as before the close, once.
    let (ended, receipt) = part(&mut vault, Some(answered.state), 2_000, PartIn::HangUp, &with);
    assert_eq!((ended.parts, receipt.word), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(asked(&mut vault).len(), 4, "one hearing call, one reply and two clauses: the reopen and the tick started none again");
    vault.reopen();
    vault.ticks(1);
    let live: SessionsLive = vault.owner(verbs::SESSIONS, &(), home());
    assert_eq!(live, SessionsLive::default(), "the ended call is not listed");
    assert!(vault.open_asks().is_empty() && vault.stored_rows().iter().all(|(key, _)| key.table != kinds::CALL), "no ask and no row of the call is left");
}

// Sentence 9, its second clause, through the real pack `egress-policy`: a pattern the Owner wrote decides "stop".
#[test]
fn with_a_rule_of_egress_policy_in_force_a_verdict_stop_cuts_the_reply_with_voice_cut_by_verdict() {
    let mut vault = vault_with(true);
    set(&mut vault, keys::CLAUSE_MAX_BYTES, Value::Int(45));
    let pattern: BTreeMap<String, Value> = [("name", "no-second-answer"), ("expression", "answer-9a2f"), ("action", "stop"), ("role", "decide")].into_iter().map(|(field, value)| (field.to_string(), Value::Text(value.to_string()))).collect();
    set(&mut vault, Name::new("egress.patterns"), Value::List(vec![Value::Map(pattern)]));
    let with = [Audience::Person(vault.let_in("guest-a", Some(home())).person.into())];
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &with);
    // The pattern is in the reply's second sentence. Every sentence is judged whole when the reply is made, before
    // any state is answered: the first state, answered one part before the stop is told, holds no byte of the
    // stopped sentence, and the state after the stop holds none.
    let holds_the_stopped = |state: &[u8]| state.windows(11).any(|bytes| bytes == b"answer-9a2f");
    let (first_part, _) = one_part(&mut vault, Some(started.state), 1_000, utterance(), &with);
    assert!(!holds_the_stopped(&first_part.state), "the state answered before the stop holds the stopped sentence");
    let (rest, receipt) = part(&mut vault, Some(first_part.state), 1_000, PartIn::More { epoch: 1 }, &with);
    assert!(!holds_the_stopped(&rest.state), "the state answered with the stop holds the stopped sentence");
    let answered = SessionParts { state: rest.state, parts: first_part.parts.into_iter().chain(rest.parts).collect() };
    // The first sentence was spoken, and the verdict on the second cut the reply before any speech call of it.
    let (first, _) = REPLY_WORDS.split_at(REPLY_WORDS.find(" The second").expect("two sentences"));
    let spoken_first = PartOut::Sound { epoch: 1, sound: SoundPart { clause: 0, sample_rate: SAMPLE_RATE, pcm: handed_out(first) } };
    assert_eq!(answered.parts, [PartOut::Heard { text: HEARD_WORDS.to_string() }, spoken_first, PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_VERDICT }], "no sound of the stopped sentence is handed out");
    assert_eq!(receipt.word, Some(receipt_words::CUT_BY_VERDICT), "the receipt ends in voice.cut_by_verdict");
    assert_eq!(asked(&mut vault).iter().map(|asked| asked.kind).collect::<Vec<_>>(), [CallKind::Transcribe, CallKind::Generate, CallKind::Speak], "the stopped sentence reached no speech call");
    // The same vault with the pattern taken away: the same question is answered in sound.
    set(&mut vault, Name::new("egress.patterns"), Value::List(Vec::new()));
    let (spoken, receipt) = part(&mut vault, Some(answered.state), 2_000, utterance(), &with);
    assert_eq!(spoken.parts.iter().filter(|out| matches!(out, PartOut::Sound { .. })).count(), 2, "{:?}", spoken.parts.len());
    assert_eq!(receipt.word, None);
}

// The fourth of the four every pack owes, for the pack's one row: a member starts a call under a Grant of the
// Owner's that names `voice.session`; the call's row is keyed by that member and goes with them. The Owner erases
// the person: no row of the pack is left, and the state the member holds finds no call.
#[test]
fn an_erase_of_the_person_whose_call_it_is_takes_the_calls_row_and_no_row_of_the_pack_is_left() {
    let mut vault = vault();
    let member = vault.let_in("member-c", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::SESSION], core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let first = SessionPart { state: None, at_ms: 0, part: PartIn::Start(start()) };
    let answer = vault.call_as(&member.key, verbs::SESSION, &first, home());
    let CallAnswer::Done { output, .. } = answer else { panic!("the member's call starts: {answer:?}") };
    let started: SessionParts = proofs_host::decode(&output);
    let person: core_pack_api::base::fingerprint::Id = member.person.into();
    let rows = vault.stored_rows();
    vault.reopen();
    let of_the_member = |rows: &[(core_pack_api::rows::store::RowKey, core_pack_api::rows::store::Row)]| rows.iter().filter(|(key, row)| key.table == kinds::CALL && key.key.starts_with(&person.to_stored()) && !row.body.is_empty()).count();
    assert_eq!(of_the_member(&rows), 1, "the call's row is keyed by the member whose call it is");
    // A person's row sits at the vault's own place: the Owner erases it there.
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, person), core_vault::log::log_place());
    let rows = vault.stored_rows();
    vault.reopen();
    assert_eq!(of_the_member(&rows), 0, "the erase of the person took the call's row");
    assert!(rows.iter().all(|(key, row)| key.table != kinds::CALL || row.body.is_empty()), "no row of the pack is left");
    let _ = started;
}
