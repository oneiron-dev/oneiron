//! The sentences of the gate (the brief's section 6), one test each, through the base host and the real Gate.

use super::stand_in_cloner::{Answers, ProviderVoice, STAND_IN, TABLE_VOICES};
use super::{captured, designed, home, name, priced, tables_holding, vault_with};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_agent_voices::forms::{RefAdded, RefRemove, TargetDrop, TargetDropped, TargetMake, TargetRow, TargetState, TargetStateSeen, VoiceFor, VoiceGiven};
use pack_agent_voices::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn make(voice: &str) -> TargetMake {
    TargetMake { voice: voice.into(), provider: name("example-provider"), filler: STAND_IN, name: "Narrator".into(), language: "en".into() }
}

fn voice_for(voice: &str, clip_each_call: bool) -> VoiceFor {
    VoiceFor { voice: voice.into(), provider: name("example-provider"), clip_each_call, register: None }
}

#[test]
fn s1_with_a_designed_voice_and_an_offer_that_takes_a_clip_with_each_call_voice_for_hands_the_clip() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let added: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-one"), home());
    assert_eq!((added.clips, added.crossed.len()), (1, 0));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", true), home());
    let VoiceGiven::Clips { voice, register, clips } = given else { panic!("an offer that takes a clip each call gets the clip") };
    assert_eq!((voice.as_str(), register.as_str(), clips), ("narrator", "calm", vec![super::clip("designed-one")]));
    // The same voice for an offer that renders in a voice made there: none is made, so there is no voice.
    let none = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", false), home()));
    assert_eq!(none.word, words::NO_VOICE, "{none}");
}

#[test]
fn s2_target_make_asks_as_a_send_holds_on_the_payers_line_and_the_row_goes_from_making_to_verified_on_a_second_call() {
    let mut vault = vault_with(Answers::NotYet);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-two"), home());
    let first: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(first.state, TargetState::Making, "the filler's request has not been answered: the pointer is making");
    // CHOICE[WIRE-G1]: the second call of the same verb asks the provider by the make's act id; no second make leaves.
    let second: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(second.state, TargetState::Verified);
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "one voice at the provider: no second make was sent");
    vault.reopen();
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert!(matches!(given, VoiceGiven::Target { ref provider_voice_id } if provider_voice_id.starts_with("stand-in-voice-")), "{given:?}");
}

#[test]
fn s8_money_leaving_a_make_whose_hold_is_refused_sends_nothing_and_writes_no_target() {
    let mut vault = super::vault_with_no_line(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-eight"), home());
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(refusal.word.as_str(), "gate.no_line_of_place", "{refusal}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "nothing reached the provider");
    vault.reopen();
    assert!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::DESIGNED_TARGET).is_empty(), "no pointer is written");
}

#[test]
fn s4_drop_the_pointer_and_make_it_again_the_same_clips_a_new_pointer_and_the_vaults_clips_unchanged() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-four"), home());
    let clips_before: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_REF).collect();
    assert_eq!(clips_before.len(), 1, "the designed pack sits in its table");
    vault.reopen();
    let made: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    assert_eq!(made.state, TargetState::Verified);
    let first: Vec<TargetRow> = super::rows_in_form(&mut vault, &kinds::DESIGNED_TARGET);
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &TargetDrop { voice: "narrator".into(), provider: name("example-provider") }, home());
    assert!(dropped.asked_provider);
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "the provider was asked to delete its copy");
    vault.reopen();
    let _: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()), &verbs::TARGET_MAKE).0);
    let second: Vec<TargetRow> = super::rows_in_form(&mut vault, &kinds::DESIGNED_TARGET);
    assert_eq!((first.len(), second.len()), (1, 1));
    assert_ne!(first[0].provider_voice_id, second[0].provider_voice_id, "a new pointer");
    let at_provider = vault.rows_of::<ProviderVoice>(&TABLE_VOICES);
    assert_eq!(at_provider.len(), 1);
    assert_eq!(at_provider[0].clips, 1, "made from the same clips");
    let clips_after: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::DESIGNED_REF).collect();
    assert_eq!(clips_before, clips_after, "the vault's clips are unchanged");
}

#[test]
fn s6_a_member_who_may_not_read_the_person_a_clip_was_captured_from_gets_neither_the_clip_nor_its_row() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let bea = vault.let_in("Bea", None);
    let cai = vault.let_in("Cai", Some(home()));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", bea.person.id(), "captured-six"), home());
    // The Owner, who reads Bea, gets the clip: the row is there and the read gives it.
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { .. }));
    // Cai, a member here who may not read Bea, gets no voice from it.
    let refusal = refused(vault.call_as(&cai.key, verbs::VOICE_FOR, &voice_for("guide", true), home()));
    assert_eq!(refusal.word, words::NO_VOICE, "{refusal}");
    // Nor can Cai remove it, nor overwrite it: the row is not shown to Cai.
    let refusal = refused(vault.call_as(&cai.key, verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home()));
    assert_eq!(refusal.word, words::NO_SUCH_REF, "{refusal}");
}

#[test]
fn s7_erase_the_person_the_captured_clips_and_the_targets_made_from_them_are_gone_with_the_body_switched_off() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let bea = vault.let_in("Bea", None);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", bea.person.id(), "captured-seven"), home());
    let _: TargetStateSeen = decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("guide"), 500), home()), &verbs::TARGET_MAKE).0);
    let marker = b"RIFF-captured-seven-audio";
    assert_eq!(tables_holding(&mut vault, marker), vec![kinds::REF], "before the erase the clip sits in the pack's row");
    vault.reopen();
    assert_eq!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::TARGET).len(), 1, "one pointer made from the clip");
    vault.reopen();
    // The erase reaches everything with the pack's body switched off: it is the core's, by the rows' sources.
    let off = super::name("pack.switch_off");
    let switched = vault.owner_answer(off.clone(), &pack_agent_voices::PACK, core_vault::log::log_place());
    vault.done_or_confirmed(switched, &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, bea.person.id()), core_vault::log::log_place());
    assert!(tables_holding(&mut vault, marker).is_empty(), "no stored row holds the clip's audio");
    vault.reopen();
    assert!(tables_holding(&mut vault, b"words of captured-seven").is_empty(), "no stored row holds the clip's words");
    vault.reopen();
    assert!(super::rows_in_form::<TargetRow>(&mut vault, &kinds::TARGET).is_empty(), "the pointer made from it is gone");
}
