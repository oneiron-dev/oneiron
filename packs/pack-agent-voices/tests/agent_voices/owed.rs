//! What every pack owes (the guide, part 6), and sentence 5 as the owner's ruling of 1 Dec 2026 reads it.

use super::stand_in_cloner::{Answers, ProviderVoice, TABLE_VOICES};
use super::{captured, designed, home, name, vault_with};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_agent_voices::forms::{RefAdded, TargetMake, TargetState, TargetStateSeen, VoiceFor, VoiceGiven};
use pack_agent_voices::verbs;
use proofs_host::{decode, done, refused};

fn voice_for(voice: &str, clip_each_call: bool) -> VoiceFor {
    VoiceFor { voice: voice.into(), provider: name("example-provider"), clip_each_call, register: None }
}

#[test]
fn s5_on_the_owners_own_machine_a_captured_clip_with_no_grant_of_its_subject_is_added_and_rendered() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    // Bea gave no Grant of any kind: the owner's ruling of 1 Dec 2026 takes the subject check away.
    let bea = vault.let_in("Bea", None);
    let added: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", bea.person.id(), "captured-five"), home());
    assert_eq!(added.clips, 1);
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref voice, .. } if voice == "guide"), "{given:?}");
}

#[test]
fn close_reopen_and_tick_give_the_same_voice_and_one_make_at_the_provider() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-owed"), home());
    let make = TargetMake { voice: "narrator".into(), provider: name("example-provider"), filler: super::stand_in_cloner::STAND_IN, name: "Narrator".into(), language: "en".into() };
    let _: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, super::priced(&make, 500), home()), &verbs::TARGET_MAKE).0);
    let before: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    vault.reopen();
    vault.tick_after(1_000);
    let after: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert_eq!(before, after);
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "the tick sent no second make");
}

#[test]
fn a_reader_without_the_power_here_or_with_it_elsewhere_gets_no_voice() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-reader"), home());
    let elsewhere = Place::whole_world(Id::of(Purpose::new("agentvoice.tests"), &[b"elsewhere"]));
    let no_role = vault.let_in("Dee", None);
    let other_place = vault.let_in("Eli", Some(elsewhere));
    let here = refused(vault.call_as(&no_role.key, verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert!(!here.word.as_str().starts_with("agentvoice."), "refused by the Gate before the body: {here}");
    let there = refused(vault.call_as(&other_place.key, verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert!(!there.word.as_str().starts_with("agentvoice."), "refused by the Gate before the body: {there}");
    // At the place his power reaches, the voice of another place is no voice.
    let none = refused(vault.call_as(&other_place.key, verbs::VOICE_FOR, &voice_for("narrator", true), elsewhere));
    assert_eq!(none.word, pack_agent_voices::words::NO_VOICE, "{none}");
}
