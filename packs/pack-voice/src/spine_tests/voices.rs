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
    let voice = Some("provider/provider-voice-0001".to_string());
    assert_eq!(call.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Speak { text: one.into(), voice: voice.clone() }, Made::Speak { text: two.into(), voice }], "each clause names the voice with its provider");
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

// Reading line 11 and the hub's rule for a named voice: a voice's id is the id of ONE provider. Every speech call
// names the voice with its provider, `<provider>/<voice>`, and the hub's walk keeps it there and never fails over to
// another provider (proven through the hub's real pack in `tests/voice/gate.rs`). The old spine handed the id alone
// to whatever offer the walk chose.
#[test]
fn a_voice_is_named_with_its_provider_in_every_speech_call_and_a_reply_no_offer_of_that_provider_can_speak_is_stopped_before_its_model_is_asked() {
    let wanted = VoiceWanted { label: "narrator".into(), provider: Name::new("provider") };
    let say = |call: &Call| call.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: Some(wanted.clone()) }).unwrap(), &[]);
    let voiced = |script: Script| Call::new(Script { voice: Some("provider-voice-0001"), ..script });
    // The offer the walk could start at is another provider's: the clause is sent, and names the voice's provider.
    let elsewhere = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider"), ("offer", "provider")], ..Script::default() });
    assert!(say(&elsewhere).is_ok());
    assert_eq!(elsewhere.made(), [Made::VoiceFor { voice: "narrator".into() }, Made::Speak { text: "hello there".into(), voice: Some("provider/provider-voice-0001".into()) }]);
    // A text said with no voice asked for names no provider, and the hub's offers are not asked.
    let plain = Call::new(Script { speaks: vec![("offer-elsewhere", "another-provider")], served: "offer-elsewhere", ..Script::default() });
    assert!(plain.body_call(&verbs::SAY, postcard::to_allocvec(&SayAsked { text: "hello there".into(), voice: None }).unwrap(), &[]).is_ok());
    assert_eq!(plain.made(), [Made::Speak { text: "hello there".into(), voice: None }]);
    // A reply whose voice no offer of its provider can speak is stopped before its model is asked.
    let mut call = voiced(Script { speaks: vec![("offer-elsewhere", "another-provider")], ..Script::default() });
    call.part(0, PartIn::Start(CallStart { sample_rate: RATE, channels: 1, language: "en".into(), thread: None, voice: Some(wanted.clone()) }));
    assert_eq!(call.part_heard_by(1_000, utterance(500), &[]).unwrap_err().word, words::VOICE_NOT_BOUND);
    assert!(call.made().iter().all(|made| !matches!(made, Made::Reply { .. } | Made::Speak { .. })), "{:?}", call.made());
}
