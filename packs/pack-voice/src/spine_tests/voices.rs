//! Doors of the spine on the bench of `spine_tests`: `voice.say`, and a voice bound to its own provider.

use super::*;

#[test]
fn say_speaks_a_long_text_as_several_calls_in_order_in_the_agents_voice_and_refuses_a_text_with_no_word() {
    let mut call = Call::new(Script { voice: Some("provider-voice-0001"), ..Script::default() });
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    let wanted = VoiceWanted { label: "narrator".into(), provider: Name::new("provider") };
    let say = |call: &Call, text: &str, voice: Option<VoiceWanted>| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: text.into(), voice }).unwrap(), &[]);
    // A text is cut after a sentence where one falls inside the bound (the copied `speakable`), not by the cadence.
    let (one, two) = ("The first sentence is here. ", "The second one follows it.");
    let said: Said = postcard::from_bytes(&say(&call, &format!("{one}{two}"), Some(wanted.clone())).unwrap().output).unwrap();
    assert_eq!(said.parts.iter().map(|p| (p.clause, p.sample_rate, p.pcm.len())).collect::<Vec<_>>(), [(0, RATE, one.len() * 320), (1, RATE, two.len() * 320)]);
    let voice = Some("provider-voice-0001".to_string());
    assert_eq!(call.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers, Made::Speak { text: one.into(), voice: voice.clone() }, Made::Offers, Made::Speak { text: two.into(), voice }], "the offer that would speak is asked of the hub before each clause");
    assert_eq!(say(&call, " \n ", None).unwrap_err().word, words::TEXT_EMPTY);
    // With the pack `agent-voices` not installed a text is said in the speech offer's own voice.
    let plain = Call::new(Script::default());
    assert!(say(&plain, "hello there", Some(wanted.clone())).is_ok());
    assert_eq!(plain.made(), [Made::Speak { text: "hello there".into(), voice: None }]);
    // A voice that was asked for and is withdrawn, evicted or stale says nothing: never in another voice.
    let withdrawn = Call::new(Script { voice: Some(""), ..Script::default() });
    let refusal = say(&withdrawn, "hello there", Some(wanted.clone())).unwrap_err();
    assert!(refusal.word == words::CALL_REFUSED && refusal.why.contains("agentvoice.no_voice"), "{refusal}");
    assert_eq!(withdrawn.made(), [Made::VoiceFor { voice: "narrator".into() }], "no speech call was made");
    // In a call the voice is bound before the reply's model is asked: a withdrawn voice stops the reply there.
    let mut call = Call::new(Script { voice: Some(""), ..Script::default() });
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted) }));
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::CALL_REFUSED);
    assert_eq!(call.made(), [Made::Hear { wav_bytes: 44 + RATE as usize }, Made::VoiceFor { voice: "narrator".into() }], "no reply was asked for and nothing was said");
}

// Reading line 11: a voice's id is the id of ONE provider, and the hub's walk chooses the offer. The offer that
// speaks is bound to the voice's provider and checked again before each clause; a sound another provider's offer
// made is never handed out. The old spine handed the id to whatever offer the walk chose.
#[test]
fn a_voice_speaks_only_through_an_offer_of_its_own_provider_checked_before_each_clause_and_no_sound_of_another_offer_is_handed_out() {
    let wanted = VoiceWanted { label: "narrator".into(), provider: Name::new("provider") };
    let say = |call: &Call| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: Some(wanted.clone()) }).unwrap(), &[]);
    let voiced = |script: Script| Call::new(Script { voice: Some("provider-voice-0001"), ..script });
    // The offer the walk would start at is another provider's: nothing is sent to it.
    let elsewhere = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider"), ("offer", "provider")], ..Script::default() });
    let refusal = say(&elsewhere).unwrap_err();
    assert_eq!(refusal.word, words::VOICE_NOT_BOUND);
    assert!(refusal.why.contains("offer-elsewhere") && refusal.why.contains("another-provider") && refusal.why.contains("in another voice"), "{refusal}");
    assert_eq!(elsewhere.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers], "no speech call was made");
    // No offer can speak at all: the same refusal.
    assert_eq!(say(&voiced(Script { speaks: Vec::new(), ..Script::default() })).unwrap_err().word, words::VOICE_NOT_BOUND);
    // The walk started at the voice's provider and failed over: another provider's offer served. Its sound is dropped.
    let failed_over = voiced(Script { speaks: vec![("offer", "provider"), ("offer-elsewhere", "another-provider")], served: "offer-elsewhere", ..Script::default() });
    let refusal = say(&failed_over).unwrap_err();
    assert!(refusal.word == words::VOICE_NOT_BOUND && refusal.why.contains("its sound is dropped"), "{refusal}");
    // A text said with no voice asked for is not bound to a provider: the hub is not asked.
    let plain = Call::new(Script { speaks: vec![("offer-elsewhere", "another-provider")], served: "offer-elsewhere", ..Script::default() });
    assert!(plain.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).is_ok());
    assert_eq!(plain.made(), [Made::Speak { text: "hello there".into(), voice: None }]);
    // In a call the binding is checked again before EACH clause: the catalogue changes after the first clause,
    // and the second is never spoken.
    let mut call = voiced(Script::default());
    call.asks_for_more = false;
    call.settings.insert(keys::CLAUSE_MAX_BYTES, Value::Int(30));
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted.clone()) }));
    let (parts, _) = call.part(1_000, utterance(500));
    assert!(matches!(parts.last(), Some(PartOut::Sound { .. })), "{parts:?}");
    call.script.speaks = vec![("offer-elsewhere", "another-provider"), ("offer", "provider")];
    call.script.made.borrow_mut().clear();
    assert_eq!(call.part_heard_by(1_200, PartIn::More { epoch: 1 }, &[]).unwrap_err().word, words::VOICE_NOT_BOUND);
    assert_eq!(call.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Offers], "the second clause was not sent");
    // A reply whose voice cannot be bound at its start is stopped before its model is asked.
    let mut call = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider")], ..Script::default() });
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted.clone()) }));
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::VOICE_NOT_BOUND);
    assert!(call.made().iter().all(|made| !matches!(made, Made::Reply { .. } | Made::Speak { .. })), "{:?}", call.made());
}
