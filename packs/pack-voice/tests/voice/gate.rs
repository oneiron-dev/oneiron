//! The sentences of the pack's gate, as doors through the base host and the real Gate, each named as what it
//! proves. A sentence the core or another pack cannot carry yet is NOT PASSED in the pack's notes; where a part
//! of it holds today, the test here is named for that part alone.

use super::stand_ins::*;
use core_gate::types::{CallAnswer, Receipt, ReceiptEnd};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::{ActInput, Audience};
use pack_model_routing::forms::CallKind;
use pack_voice::forms::{CallRow, CallStart, PartIn, PartOut, Said, SayAsked, SessionPart, SessionParts, SessionsLive, SoundPart, VoiceWanted};
use pack_voice::{keys, kinds, receipt_words, verbs, words};
use proofs_host::{Vault, refused};
use std::collections::BTreeMap;

const PIECES: [&str; 3] = ["First sentence-71aa of the text. ", "Second sentence-82bb of it. ", "Third sentence-93cc ends it."];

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

// Sentence 1: the sound comes in parts; no row holds it, and no kept answer of the Store; each part is one
// receipt of `model.speak.unkept` under the act. The speech call is asked off the record, so the Gate keeps no
// answer of it or of its attempt. NOT in it: a number on the act's own receipt (VOICE-N1).
#[test]
fn voice_say_with_a_filler_of_the_speech_slot_returns_sound_in_parts_and_no_row_and_no_kept_answer_of_a_voice_verb_holds_sound_and_each_part_is_one_speech_receipt_under_the_act() {
    let mut vault = vault();
    set(&mut vault, keys::CLAUSE_MAX_BYTES, Value::Int(40));
    let answer = vault.owner_answer(verbs::SAY, &SayAsked { text: PIECES.concat(), voice: None }, home());
    let CallAnswer::Done { output, receipt } = answer else { panic!("the Owner's say is served: {answer:?}") };
    let said: Said = proofs_host::decode(&output);
    assert_eq!(said.parts.len(), 3, "one part for each piece of at most voice.clause.max_bytes");
    for (clause, (part, piece)) in said.parts.iter().zip(PIECES).enumerate() {
        assert_eq!((part.clause, part.sample_rate, &part.pcm), (clause as u64, SAMPLE_RATE, &handed_out(piece)), "the parts come in the text's order");
    }
    // The receipts: the act's own, and one of `model.speak.unkept` under it for each part.
    let receipts: Vec<Receipt> = rows_in_form(&mut vault, &Name::new("gate.receipt"));
    let speech: Vec<_> = receipts.iter().filter(|stored| stored.verb.as_str() == "model.speak.unkept" && stored.end == ReceiptEnd::Applied).collect();
    assert_eq!(speech.len(), said.parts.len(), "the receipts count the parts: {receipts:?}");
    assert!(speech.iter().all(|stored| stored.outer == Some(receipt.call)), "each names the act as its outer act");
    assert_eq!(asked(&mut vault).iter().map(|asked| (asked.kind, asked.bytes)).collect::<Vec<_>>(), PIECES.map(|piece| (CallKind::Speak, piece.len() as u64)), "the filler was handed each piece once");
    // No stored row holds the sound as this pack handed it out, nor a word of the text: the answer of `voice.say`
    // is kept nowhere, and `voice.say` puts no row.
    for piece in PIECES {
        assert_eq!(vault.tables_holding(&handed_out(piece)), Vec::<String>::new());
        assert_eq!(vault.tables_holding(&piece.as_bytes()[..19]), Vec::<String>::new());
    }
    assert!(vault.stored_rows().iter().all(|(key, row)| !key.table.as_str().starts_with("voice.") && !row.kind.as_str().starts_with("voice.")), "the pack keeps no row");
    // No kept answer of the Store holds the clip as the hub's forms carry it: the hub's speech call keeps none.
    assert_eq!(vault.tables_holding(&clip_of(PIECES[0]).as_bytes()[..64]), Vec::<String>::new(), "no stored row holds the clip");
}

// The hub's rule for a named voice, and the failover of the second reading (`body/say.rs`): a voice is written
// with its provider, so the hub's walk asks only that provider's offers, wherever they stand in the role, hands the
// filler the voice's id alone, and never fails over to another provider. The pack's own check of the walk's offer
// is gone: this door is what proves the rule.
#[test]
fn a_voice_named_with_its_provider_is_said_by_its_offer_behind_a_paid_offer_of_another_and_never_reaches_the_other_provider_when_its_own_offer_fails() {
    let say = SayAsked { text: "hello there".to_string(), voice: Some(VoiceWanted { label: "narrator".to_string(), provider: Name::new(PROVIDER_P) }) };
    // The role [q1 paid by use, p1, q2]: its first bound offer is Q's. P's p1 says the clause, and Q is never asked.
    let mut vault = vault_of_two_providers(&["q1", "p1", "q2"]);
    let answer = vault.owner_answer(verbs::SAY, &say, home());
    let CallAnswer::Done { output, .. } = answer else { panic!("the clause is said in P's voice: {answer:?}") };
    assert_eq!(proofs_host::decode::<Said>(&output).parts.len(), 1);
    let handed: Vec<(String, Option<String>)> = asked(&mut vault).into_iter().map(|asked| (asked.model, asked.voice)).collect();
    assert_eq!(handed, [(WIRE_P1.to_string(), Some(VOICE_OF_P.to_string()))], "P's offer alone was asked, and handed the voice's id alone");
    // The role [p-fails, q2]: P's only offer fails, and the walk does not fail over to Q's able offer.
    let mut vault = vault_of_two_providers(&["p-fails", "q2"]);
    let refusal = refused(vault.owner_answer(verbs::SAY, &say, home()));
    assert!(refusal.word == words::CALL_REFUSED && refusal.why.contains("model.voice_not_served"), "{refusal}");
    assert_eq!(asked(&mut vault), Vec::new(), "no request reached Q's offer (and the failed one wrote no row)");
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

// The whole path in one vault, the turns written through the STAND-IN for the pack `talk` (`NAMES-GAP[talk]`): one
// spoken question is heard, answered and spoken clause by clause; the person cuts in; the call ends.
#[test]
fn one_spoken_question_is_heard_answered_and_spoken_a_cut_stops_the_player_and_the_end_of_the_call_leaves_no_row_of_the_pack() {
    let mut vault = vault();
    set(&mut vault, keys::CLAUSE_MAX_BYTES, Value::Int(45));
    let with = [Audience::Person(vault.let_in("guest-a", Some(home())).person.into())];
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &with);
    let (answered, receipt) = part(&mut vault, Some(started.state), 1_000, utterance(), &with);
    let (first, second) = REPLY_WORDS.split_at(REPLY_WORDS.find(" The second").expect("two sentences"));
    let sounds: Vec<_> = answered.parts.iter().filter_map(|out| if let PartOut::Sound { epoch: 1, sound } = out { Some((sound.clause, sound.pcm.clone())) } else { None }).collect();
    assert_eq!(answered.parts.first(), Some(&PartOut::Heard { text: HEARD_WORDS.to_string() }));
    assert_eq!(sounds, [(0, handed_out(first)), (1, handed_out(second))], "the reply's clauses as sound, in order, one a part");
    assert_eq!(answered.parts.last(), Some(&PartOut::ReplyRendered { epoch: 1 }));
    assert_eq!(receipt.word, None);
    assert_eq!(asked(&mut vault).iter().map(|asked| asked.kind).collect::<Vec<_>>(), [CallKind::Transcribe, CallKind::Generate, CallKind::Speak, CallKind::Speak], "one hearing call, one reply, one speech call a clause");
    // The person speaks over the reply for the cut hold with a word: the player is told to stop.
    let (quiet, _) = part(&mut vault, Some(answered.state), 2_000, PartIn::Speaking { speaking: true, words: String::new() }, &with);
    assert!(quiet.parts.is_empty());
    let (cut, receipt) = part(&mut vault, Some(quiet.state), 2_130, PartIn::Speaking { speaking: true, words: "wait stop".to_string() }, &with);
    assert_eq!(cut.parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_BY_SPEAKER }]);
    assert_eq!(receipt.word, Some(receipt_words::CUT_BY_SPEAKER), "the receipt ends in the cut's word");
    let (ended, receipt) = part(&mut vault, Some(cut.state.clone()), 3_000, PartIn::HangUp, &with);
    assert_eq!((ended.parts, receipt.word), (vec![PartOut::Ended], Some(receipt_words::ENDED)));
    assert_eq!(asked(&mut vault).len(), 4, "the cut and the end reached no filler");
    // The person's turn is written once, whole. The sound as this pack hands it out is in no stored row, and no
    // row of the pack is left: the call's row went with its end.
    // The player confirmed no count of what it played, so nothing of the reply is recorded as said (reading
    // line 9); the reply was asked off the record of the hub, so its words stand in no stored row at all.
    let kept = turns(&mut vault);
    assert_eq!(kept.iter().map(|turn| (turn.text.as_str(), turn.complete)).collect::<Vec<_>>(), [(HEARD_WORDS, true)], "{kept:?}");
    assert_eq!(vault.tables_holding(b"answer-4c1d"), Vec::<String>::new());
    assert_eq!(vault.tables_holding(&handed_out(first)), Vec::<String>::new());
    // The words heard stand in the turn alone: the hub's hearing call is asked off the record and keeps no answer.
    let holding = vault.tables_holding(b"what-was-heard-3b7e");
    assert!(!holding.is_empty() && holding.iter().all(|table| table.starts_with("talk.turn")), "{holding:?}");
    let stored = vault.stored_rows();
    assert!(stored.iter().all(|(key, row)| !key.table.as_str().starts_with("voice.") && !row.kind.as_str().starts_with("voice.")), "no row of the pack");
    vault.reopen();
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

// A live call is its person's: `voice.sessions` answers a caller ONLY their own calls. A member holds the verb by
// the role preset; one let in at another place, and one let in at the call's own place, list nothing of the
// Owner's live call (not its place, not its start), and the Owner lists his own.
#[test]
fn a_member_at_another_place_and_a_member_at_its_place_list_nothing_of_the_owners_live_call_and_the_owner_lists_his_own() {
    let mut vault = vault();
    part(&mut vault, None, 0, PartIn::Start(start()), &[]);
    for (label, place) in [("member-b", elsewhere()), ("member-a", home())] {
        let member = vault.let_in(label, Some(place));
        let answer = vault.call_as(&member.key, verbs::SESSIONS, &(), place);
        let CallAnswer::Done { output, .. } = answer else { panic!("a member holds voice.sessions where they are a member: {answer:?}") };
        assert_eq!(proofs_host::decode::<SessionsLive>(&output), SessionsLive::default(), "{label} lists a call that is not theirs");
    }
    let own: SessionsLive = vault.owner(verbs::SESSIONS, &(), home());
    assert_eq!(own.calls.iter().map(|call| call.place).collect::<Vec<_>>(), [home()], "the Owner lists his own live call");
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

// Sentence 4, its last clause, as far as one part of a call carries it: a second member who joins while a reply plays is
// in the frame's audience of the next part; the Gate judges that audience, the reply is stopped, and the receipt
// ends in `voice.cut_roster_changed`. (Whether the sound was played after the guest joined is the caller's player.)
#[test]
fn someone_who_joins_while_a_reply_plays_stops_it_and_the_receipt_ends_in_voice_cut_roster_changed() {
    let mut vault = vault();
    let first = [Audience::Person(vault.let_in("guest-a", Some(home())).person.into())];
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &first);
    let (answered, _) = part(&mut vault, Some(started.state), 1_000, utterance(), &first);
    assert_eq!(answered.parts.last(), Some(&PartOut::ReplyRendered { epoch: 1 }));
    let with_guest = [first[0], Audience::Person(vault.let_in("guest-b", Some(home())).person.into())];
    let (joined, receipt) = part(&mut vault, Some(answered.state), 2_000, PartIn::Roster, &with_guest);
    assert_eq!(joined.parts, [PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }]);
    assert_eq!(receipt.word, Some(receipt_words::CUT_ROSTER_CHANGED));
    // The same roster again is no change, and the next reply is made for the roster with the guest.
    let (same, receipt) = part(&mut vault, Some(joined.state), 2_500, PartIn::Roster, &with_guest);
    assert_eq!((same.parts.len(), receipt.word), (0, None));
    let (next, _) = part(&mut vault, Some(same.state), 3_000, utterance(), &with_guest);
    assert!(matches!(next.parts.last(), Some(PartOut::ReplyRendered { .. })), "{:?}", next.parts.len());
}

// Reading line 1 (what a caller hands back is data, never truth), through the real Gate: a state is taken once,
// at the place it was handed out at; the call's one row holds ids and a number and is deleted when the call ends.
#[test]
fn a_state_handed_in_a_second_time_or_at_another_place_is_refused_and_the_calls_one_row_holds_no_word_and_is_deleted_when_the_call_ends() {
    let mut vault = vault();
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &[]);
    let (next, _) = part(&mut vault, Some(started.state.clone()), 500, PartIn::Roster, &[]);
    let replayed = SessionPart { state: Some(started.state), at_ms: 600, part: PartIn::Roster };
    assert_eq!(refused(vault.owner_answer(verbs::SESSION, &replayed, home())).word, words::STATE_UNREADABLE, "an older state is not taken again");
    let moved = SessionPart { state: Some(next.state.clone()), at_ms: 600, part: PartIn::Roster };
    assert_eq!(refused(vault.owner_answer(verbs::SESSION, &moved, elsewhere())).word, words::STATE_UNREADABLE, "nor the current one at another place");
    let rows: Vec<CallRow> = rows_in_form(&mut vault, &kinds::CALL);
    assert_eq!(rows.iter().map(|row| row.sequence).collect::<Vec<_>>(), [2], "one row a call: the sequence of the state last handed out");
    // A close and a reopen later the call goes on from the state its caller holds, and its end deletes the row.
    let (ended, _) = part(&mut vault, Some(next.state.clone()), 700, PartIn::HangUp, &[]);
    assert_eq!(ended.parts, [PartOut::Ended]);
    assert!(vault.stored_rows().iter().all(|(key, _)| key.table != kinds::CALL), "the row of an ended call is deleted");
    vault.reopen();
    let late = SessionPart { state: Some(next.state), at_ms: 800, part: PartIn::Roster };
    assert_eq!(refused(vault.owner_answer(verbs::SESSION, &late, home())).word, words::CALL_ENDED);
}

// Reading line 10, against the STAND-IN for the pack `talk` (`NAMES-GAP[talk]`: it has published no form for a
// posted turn, so sentence 2's "two turns in the call's thread" is NOT PASSED and waits for talk's names): an
// exchange whose reply the player confirmed is two turns, each posted under a once-key of its own.
#[test]
fn an_exchange_the_player_confirmed_is_two_turns_each_posted_once_under_its_own_once_key_through_the_stand_in_for_talk() {
    let mut vault = vault();
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &[]);
    let (answered, _) = part(&mut vault, Some(started.state), 1_000, utterance(), &[]);
    let (played, _) = part(&mut vault, Some(answered.state), 2_000, PartIn::Played { epoch: 1, samples: u64::MAX }, &[]);
    let (drained, _) = part(&mut vault, Some(played.state), 2_100, PartIn::Drained { epoch: 1 }, &[]);
    let (again, _) = part(&mut vault, Some(drained.state), 2_200, PartIn::Drained { epoch: 1 }, &[]);
    assert!(drained.parts.is_empty() && again.parts.is_empty());
    let mut kept = turns(&mut vault);
    kept.sort_by_key(|turn| turn.text != HEARD_WORDS);
    assert_eq!(kept.iter().map(|turn| (turn.text.as_str(), turn.complete)).collect::<Vec<_>>(), [(HEARD_WORDS, true), (REPLY_WORDS, true)], "the person's turn and the agent's, once each");
    assert!(kept[0].once_for.is_some() && kept[1].once_for.is_some() && kept[0].once_for != kept[1].once_for, "{kept:?}");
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

// Reading lines 3 and 4, through the real Gate. Sentence 4's last clause as far as a part carries it: a clause made
// for the room before a guest joined is not even SPOKEN after the guest joined (the roster a host proves at the
// moment of playing is the core's G119). And a stop that is told with a part whose own work is then refused is
// still answered: the part is done, with the stop and `NotDone`.
#[test]
fn a_join_between_two_clauses_cuts_the_reply_before_the_next_is_spoken_and_a_stop_told_with_a_part_that_is_then_refused_is_still_answered() {
    let mut vault = vault();
    set(&mut vault, keys::CLAUSE_MAX_BYTES, Value::Int(45));
    let spoken = |vault: &mut Vault| asked(vault).iter().filter(|asked| asked.kind == CallKind::Speak).count();
    let first = [Audience::Person(vault.let_in("guest-a", Some(home())).person.into())];
    let (started, _) = part(&mut vault, None, 0, PartIn::Start(start()), &first);
    let (answered, _) = one_part(&mut vault, Some(started.state), 1_000, utterance(), &first);
    assert!(matches!(&answered.parts[..], [PartOut::Heard { .. }, PartOut::Sound { epoch: 1, sound }] if sound.clause == 0), "the part that makes the reply hands out its first clause and no more");
    assert_eq!(spoken(&mut vault), 1);
    let with_guest = [first[0], Audience::Person(vault.let_in("guest-b", Some(home())).person.into())];
    let (cut, receipt) = one_part(&mut vault, Some(answered.state), 1_200, PartIn::More { epoch: 1 }, &with_guest);
    assert_eq!((cut.parts, receipt.word), (vec![PartOut::StopPlaying { epoch: 1, word: receipt_words::CUT_ROSTER_CHANGED }], Some(receipt_words::CUT_ROSTER_CHANGED)));
    assert_eq!(spoken(&mut vault), 1, "the second clause, made before the guest joined, never reached a filler");
    // A second reply plays for the room with the guest. The Owner switches keeping off, and the next sound part
    // comes with the guest gone: the roster's stop is answered, though the part's own work (hearing) is refused.
    let (again, _) = one_part(&mut vault, Some(cut.state), 2_000, utterance(), &with_guest);
    let Some(PartOut::Sound { epoch, .. }) = again.parts.last() else { panic!("a second reply plays: {:?}", again.parts.len()) };
    let heard_before = asked(&mut vault).iter().filter(|asked| asked.kind == CallKind::Transcribe).count();
    set(&mut vault, keys::TRANSCRIPTS_KEEP, Value::Bool(false));
    let (stopped, receipt) = one_part(&mut vault, Some(again.state.clone()), 3_000, utterance(), &first);
    let [PartOut::StopPlaying { epoch: stopped_epoch, word }, PartOut::NotDone { word: not_done, .. }] = &stopped.parts[..] else { panic!("the stop and what was not done: {:?}", stopped.parts.len()) };
    assert_eq!((stopped_epoch, word, not_done), (epoch, &receipt_words::CUT_ROSTER_CHANGED, &words::KEEPING_OFF_NOT_SERVED));
    assert_eq!(receipt.word, Some(receipt_words::CUT_ROSTER_CHANGED), "the part is DONE and its receipt ends in the cut's word");
    assert_eq!(asked(&mut vault).iter().filter(|asked| asked.kind == CallKind::Transcribe).count(), heard_before, "nothing of the refused work was done: no hearing call");
    // The state of that answer is the call's state now; the one before it is not taken again.
    let stale = SessionPart { state: Some(again.state), at_ms: 3_100, part: PartIn::HangUp };
    assert_eq!(refused(vault.owner_answer(verbs::SESSION, &stale, home())).word, words::STATE_UNREADABLE);
    let (ended, _) = part(&mut vault, Some(stopped.state), 3_200, PartIn::HangUp, &first);
    assert_eq!(ended.parts, [PartOut::Ended]);
}

// The second reading, the line on a held inner act. A member's text reaches a filler that asks first: the speech call
// is held, and no act of this pack waits with it, so `voice.say` ends refused. The Gate ends a held inner act with
// an outer act that ends refused: no ask stands for an act nobody waits on, and the text is in no stored row.
// (An act of this pack that ends DONE beside a held inner act is the other case: VOICE-N3, and the bench's door
// whose name starts with `today`.)
#[test]
fn a_say_whose_speech_call_is_held_ends_refused_and_the_held_inner_act_goes_with_it_no_ask_stands_and_the_text_is_in_no_stored_row() {
    let mut vault = vault_whose_filler_asks_first();
    let member = vault.let_in("member-a", Some(home()));
    let refusal = refused(vault.call_as(&member.key, verbs::SAY, &SayAsked { text: "say-held-7d2e aloud".to_string(), voice: None }, home()));
    assert_eq!(refusal.word, words::INNER_ACT_HELD, "{refusal}");
    assert!(vault.open_asks().is_empty(), "no ask stands for the held speech call");
    assert_eq!(vault.tables_holding(b"say-held-7d2e"), Vec::<String>::new(), "the text is kept in no row");
    assert_eq!(asked(&mut vault), Vec::new(), "nothing reached the filler");
}
