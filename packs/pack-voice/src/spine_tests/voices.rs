//! Doors of the spine on the bench of `spine_tests`: `voice.say`, and a voice bound to its own provider.

use super::*;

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
