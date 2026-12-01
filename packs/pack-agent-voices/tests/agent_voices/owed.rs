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

#[test]
fn a_lowered_intake_row_reports_a_new_pack_and_leaves_a_stored_pack_whole() {
    use core_pack_api::decls::setting::Value;
    use pack_agent_voices::forms::{IntakeRow, RefAdd};
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let three = |voice: &str, marker: &str| RefAdd { clips: vec![super::clip(&format!("{marker}-1")), super::clip(&format!("{marker}-2")), super::clip(&format!("{marker}-3"))], ..designed(voice, "calm", marker) };
    let stored: RefAdded = vault.owner(verbs::REF_ADD, &three("narrator", "stored"), home());
    assert!(stored.crossed.is_empty(), "three clips are under today's 32");
    // FIX 10177 and 10220: the Owner lowers the row to one clip; a new pack is kept whole and the crossing reported,
    // and the stored pack is not judged again.
    let lowered = Value::Map([("max_clips_per_pack".to_owned(), Value::Int(1))].into_iter().collect());
    let set = vault.set(None, pack_agent_voices::keys::REF_INTAKE, lowered);
    vault.done_or_confirmed(set, &name("setting.set"));
    let new: RefAdded = vault.owner(verbs::REF_ADD, &three("guide", "new"), home());
    assert_eq!((new.clips, new.crossed), (3, vec![IntakeRow::ClipsPerPack]));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref clips, .. } if clips.len() == 3), "{given:?}");
}

#[test]
fn s8_data_with_no_copy_ref_remove_of_a_captured_clip_goes_through_as_the_mode_in_force_says() {
    use pack_agent_voices::forms::RefRemove;
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let bea = vault.let_in("Bea", None);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", bea.person.id(), "captured-remove"), home());
    let marker = b"RIFF-captured-remove-audio";
    assert_eq!(super::tables_holding(&mut vault, marker), vec![pack_agent_voices::kinds::REF], "before the removal the clip sits in its row");
    vault.reopen();
    let answer = vault.owner_answer(verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home());
    // The Owner's own removal: done, or held for his own confirm, as the shipped mode says for `delete_items`.
    vault.done_or_confirmed(answer, &verbs::REF_REMOVE);
    assert!(super::tables_holding(&mut vault, marker).is_empty(), "the clip is gone from every stored row");
}

#[test]
fn a_pointer_still_making_is_looked_up_by_its_act_before_the_drop_and_the_providers_copy_goes() {
    use pack_agent_voices::forms::{TargetDrop, TargetDropped};
    let mut vault = vault_with(Answers::NotYet);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-drop"), home());
    let make = TargetMake { voice: "narrator".into(), provider: name("example-provider"), filler: super::stand_in_cloner::STAND_IN, name: "Narrator".into(), language: "en".into() };
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, super::priced(&make, 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Making);
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "the provider holds the voice");
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: name("example-provider") }, home());
    assert!(dropped.asked_provider, "the id was found by the make's act and the copy asked to go");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty());
}
