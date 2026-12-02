//! What every pack owes (the guide, part 6), sentence 5 as the Owner's own machine reads it, and the doors of the
//! ported rules of the old bank.

use super::stand_in_cloner::{Answers, ProviderVoice, TABLE_VOICES};
use super::{captured, designed, holds, home, make, name, priced, voice_for, vault_with};
use core_gate::CallAnswer;
use core_line::HoldStage;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use pack_agent_voices::forms::{Clip, Origin, RefAdd, RefAdded, RefRemove, TargetDrop, TargetDropped, TargetLook, TargetLooked, TargetRow, TargetState, TargetStateSeen, VoiceGiven};
use pack_agent_voices::{keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

fn made(vault: &mut Vault, voice: &str) -> TargetStateSeen {
    decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make(voice), 500), home()), &verbs::TARGET_MAKE).0)
}

fn drop_of(voice: &str) -> TargetDrop {
    TargetDrop { voice: voice.into(), provider: name("example-provider") }
}

fn pointers(vault: &mut Vault) -> usize {
    let captured = super::rows_in_form::<TargetRow>(vault, &kinds::TARGET).len();
    vault.reopen();
    captured + super::rows_in_form::<TargetRow>(vault, &kinds::DESIGNED_TARGET).len()
}

/// The Owner's mode row for `delete_items` at the vault, for everyone: ask always, or never.
fn delete_items_mode(vault: &mut Vault, ask: bool) {
    use core_checkin::{Author, Mode, ModeRow, Subject, Whom, classes, mode_row_id};
    use core_gate::core_body::part_b::checkin::{self as checkin_verbs, ModeChange};
    let (about, whom, author) = (Subject::Class(classes::DELETE_ITEMS), Whom::Everyone, Author::PolicyHolder(vault.owner_person()));
    let mode = if ask { Mode::AlwaysAsk } else { Mode::NeverAsk };
    let row = ModeRow { id: mode_row_id(&about, &core_grant::Reach::Vault, &whom, &author), about, at: core_grant::Reach::Vault, whom, mode, author };
    let written = vault.owner_answer(checkin_verbs::WRITE_MODE_ROW, &ModeChange::Put(row), core_vault::log::log_place());
    vault.done_or_confirmed(written, &checkin_verbs::WRITE_MODE_ROW);
}

#[test]
fn s5_on_the_owners_own_machine_a_captured_clip_with_no_grant_of_its_subject_is_added_and_rendered() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    // member-1 gave no Grant of any kind: on the Owner's own machine no yes of the subject is asked.
    let subject = vault.let_in("member-1", None);
    let added: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-five"), home());
    assert_eq!(added.clips, 1);
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref voice, .. } if voice == "guide"), "{given:?}");
}

#[test]
fn close_reopen_and_tick_give_the_same_voice_and_one_make_at_the_provider() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-owed"), home());
    let _ = made(&mut vault, "narrator");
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
    let no_role = vault.let_in("member-1", None);
    let other_place = vault.let_in("member-2", Some(elsewhere));
    let here = refused(vault.call_as(&no_role.key, verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert!(!here.word.as_str().starts_with("agentvoice."), "refused by the Gate before the body: {here}");
    let there = refused(vault.call_as(&other_place.key, verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert!(!there.word.as_str().starts_with("agentvoice."), "refused by the Gate before the body: {there}");
    // At the place their power reaches, the voice of another place is no voice.
    let none = refused(vault.call_as(&other_place.key, verbs::VOICE_FOR, &voice_for("narrator", true), elsewhere));
    assert_eq!(none.word, words::NO_VOICE, "{none}");
}

#[test]
fn a_lowered_intake_row_reports_a_new_pack_and_leaves_a_stored_pack_whole() {
    use pack_agent_voices::forms::IntakeRow;
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let three = |voice: &str, marker: &str| RefAdd { clips: vec![super::clip(&format!("{marker}-1")), super::clip(&format!("{marker}-2")), super::clip(&format!("{marker}-3"))], ..designed(voice, "calm", marker) };
    let stored: RefAdded = vault.owner(verbs::REF_ADD, &three("narrator", "stored"), home());
    assert!(stored.crossed.is_empty(), "three clips are under today's 32");
    // FIX 10177 and 10220: the Owner lowers the row to one clip; a new pack is kept whole and the crossing reported,
    // and the stored pack is not judged again.
    let lowered = Value::Map([("max_clips_per_pack".to_owned(), Value::Int(1))].into_iter().collect());
    let set = vault.set(None, keys::REF_INTAKE, lowered);
    vault.done_or_confirmed(set, &name("setting.set"));
    let new: RefAdded = vault.owner(verbs::REF_ADD, &three("guide", "new"), home());
    assert_eq!((new.clips, new.crossed), (3, vec![IntakeRow::ClipsPerPack]));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref clips, .. } if clips.len() == 3), "{given:?}");
}

#[test]
fn the_sixth_intake_row_measures_the_providers_id_and_keeps_it_whole() {
    use pack_agent_voices::forms::IntakeRow;
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let lowered = Value::Map([("max_vendor_voice_id_bytes".to_owned(), Value::Int(4))].into_iter().collect());
    let set = vault.set(None, keys::REF_INTAKE, lowered);
    vault.done_or_confirmed(set, &name("setting.set"));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-long-id"), home());
    let seen = made(&mut vault, "narrator");
    assert_eq!((seen.state, seen.crossed), (TargetState::Verified, vec![IntakeRow::ProviderVoiceIdBytes]));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert!(matches!(given, VoiceGiven::Target { ref provider_voice_id } if provider_voice_id.len() > 4), "kept whole: {given:?}");
}

#[test]
fn s8_data_with_no_copy_ref_remove_of_a_captured_clip_is_held_under_the_mode_that_asks_and_done_under_the_mode_that_allows() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let subject = vault.let_in("member-1", None);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-remove"), home());
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "bright", subject.person.id(), "captured-remove-two"), home());
    let marker = b"captured-remove-audio";
    assert_eq!(vault.tables_holding(marker).len(), 1, "before the removal the clip sits in its row");
    vault.reopen();
    delete_items_mode(&mut vault, true);
    let asked = vault.owner_answer(verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home());
    assert!(matches!(asked, CallAnswer::Held { .. }), "the mode that asks holds the removal: {asked:?}");
    vault.ticks(2);
    assert_eq!(vault.tables_holding(marker).len(), 1, "the held removal removed nothing");
    vault.reopen();
    delete_items_mode(&mut vault, false);
    let allowed = vault.owner_answer(verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "bright".into() }, home());
    assert!(matches!(allowed, CallAnswer::Done { .. }), "the mode that allows does the removal at once: {allowed:?}");
    assert!(vault.tables_holding(b"captured-remove-two-audio").is_empty(), "the second clip is gone from every stored row");
}

#[test]
fn a_pointer_still_making_is_looked_up_by_its_act_before_the_drop_and_the_providers_copy_goes() {
    let mut vault = vault_with(Answers::NotYet);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-drop"), home());
    assert_eq!(made(&mut vault, "narrator").state, TargetState::Making);
    assert_eq!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).len(), 1, "the provider holds the voice");
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &drop_of("narrator"), home());
    assert_eq!(dropped, TargetDropped { asked_provider: true, deleted: Some(true), word: String::new() }, "the id was found by the make's act and the copy asked to go");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty());
}

#[test]
fn a_stewards_drop_whose_look_cannot_tell_is_refused_and_the_owners_own_drop_clears_it_with_nothing_sent() {
    use core_grant::{Holder, Reach};
    let mut vault = vault_with(Answers::NotYetThenCannotTell);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-cannot-tell"), home());
    assert_eq!(made(&mut vault, "narrator").state, TargetState::Making);
    delete_items_mode(&mut vault, false);
    let steward = vault.let_in("member-1", None);
    vault.give(Holder::person(steward.person.id()), Some(core_pack_api::decls::grant::roles::STEWARD), &[], Reach::At(home()));
    vault.ticks(2);
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&drop_of("narrator")).expect("plain data"), ..core_pack_api::ActInput::default() };
    let refusal = refused(vault.call(Some(steward.key.clone()), verbs::TARGET_DROP, frame, home()));
    assert_eq!(refusal.word, words::CANNOT_TELL, "{refusal}");
    assert_eq!(pointers(&mut vault), 1, "the pointer, the one handle to a copy the provider may hold, stays");
    vault.reopen();
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &drop_of("narrator"), home());
    assert_eq!(dropped, TargetDropped { asked_provider: false, deleted: None, word: String::new() }, "cleared on the Owner's word, nothing sent");
    assert_eq!(pointers(&mut vault), 0);
}

#[test]
fn a_look_that_the_provider_holds_none_ends_the_failed_make_and_the_pointer_goes() {
    let mut vault = vault_with(Answers::NotYetThenNotThere);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-not-there"), home());
    assert_eq!(made(&mut vault, "narrator").state, TargetState::Making);
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &TargetLook { voice: "narrator".into(), provider: name("example-provider") }, home());
    assert_eq!(looked, TargetLooked::Failed);
    assert_eq!(pointers(&mut vault), 0, "the failed make's pointer is gone");
}

#[test]
fn a_make_the_filler_refuses_writes_no_pointer_makes_no_voice_and_gives_the_hold_back() {
    let mut vault = vault_with(Answers::Refuses);
    let payer = vault.owner_person().id();
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-refused"), home());
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(refusal.word, words::MAKE_FAILED, "{refusal}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty(), "no voice at the provider");
    vault.reopen();
    assert_eq!(pointers(&mut vault), 0, "no pointer");
    vault.reopen();
    // Exactly one hold of the price was taken on the payer's line for the make, and that row is the one given back.
    let line = holds(&mut vault);
    assert_eq!(line.len(), 1, "one hold of the price on the payer's line: {line:?}");
    assert_eq!((line[0].amount, line[0].payer, line[0].stage, line[0].charged), (500, payer, HoldStage::GivenBack, 0), "{line:?}");
}

#[test]
fn fix_1567_a_voice_awaiting_the_providers_verification_is_no_voice_until_the_look_finds_it_verified() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Awaiting));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-awaiting"), home());
    assert_eq!(made(&mut vault, "narrator").state, TargetState::Awaiting);
    let none = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", false), home()));
    assert_eq!(none.word, words::NO_VOICE, "an awaiting voice is not handed: {none}");
    let looked: TargetLooked = vault.owner(verbs::TARGET_LOOK, &TargetLook { voice: "narrator".into(), provider: name("example-provider") }, home());
    assert_eq!(looked, TargetLooked::Stands { state: TargetState::Verified, crossed: Vec::new() });
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert!(matches!(given, VoiceGiven::Target { .. }), "{given:?}");
}

#[test]
fn a_pointer_whose_clips_were_removed_or_changed_is_evicted_or_stale_and_not_handed() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    delete_items_mode(&mut vault, false);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-stale"), home());
    let _ = made(&mut vault, "narrator");
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", false), home());
    assert!(matches!(given, VoiceGiven::Target { .. }), "{given:?}");
    let _: pack_agent_voices::forms::RefRemoved = vault.owner(verbs::REF_REMOVE, &RefRemove { voice: "narrator".into(), register: "calm".into() }, home());
    let removed = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", false), home()));
    assert!(removed.word == words::NO_VOICE && removed.why.contains("stale"), "{removed}");
    // Other clips in the same register: still not the clips the provider's copy was made from.
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-stale-other"), home());
    let changed = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", false), home()));
    assert!(changed.word == words::NO_VOICE && changed.why.contains("stale"), "{changed}");
    // The stale pointer still names the provider's copy, so the drop deletes it.
    let dropped: TargetDropped = vault.owner(verbs::TARGET_DROP, &drop_of("narrator"), home());
    assert_eq!(dropped, TargetDropped { asked_provider: true, deleted: Some(true), word: String::new() });
}

#[test]
fn the_subject_of_a_captured_clip_is_not_shown_its_row_today_so_their_own_removal_waits_for_need_g95() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    delete_items_mode(&mut vault, false);
    let subject = vault.let_in("member-1", Some(home()));
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-own-removal"), home());
    let _ = made(&mut vault, "guide");
    let removal = refused(vault.call_as(&subject.key, verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home()));
    assert_eq!(removal.word, words::NO_SUCH_REF, "today the subject is not a reader of a row whose source is their own: {removal}");
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("guide", false), home());
    assert!(matches!(given, VoiceGiven::Target { .. }), "the pointer stands while its clips stand: {given:?}");
}

#[test]
fn a_generated_pack_is_optional_and_never_the_only_source() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let generated = RefAdd { origin: Origin::Generated, ..designed("narrator", "calm", "generated-only") };
    let _: RefAdded = vault.owner(verbs::REF_ADD, &generated, home());
    let refusal = refused(vault.owner_frame(verbs::TARGET_MAKE, priced(&make("narrator"), 500), home()));
    assert_eq!(refusal.word, words::NO_VOICE, "a voice of generated packs only is not made: {refusal}");
    let asked = pack_agent_voices::forms::VoiceFor { include_generated: true, ..voice_for("narrator", true) };
    let refusal = refused(vault.owner_answer(verbs::VOICE_FOR, &asked, home()));
    assert_eq!(refusal.word, words::NO_VOICE, "nor handed, even when asked for: {refusal}");
    assert!(vault.rows_of::<ProviderVoice>(&TABLE_VOICES).is_empty());
    vault.reopen();
    // Beside a designed pack it goes only when asked for.
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "bright", "designed-beside"), home());
    let _ = made(&mut vault, "narrator");
    let at_provider = vault.rows_of::<ProviderVoice>(&TABLE_VOICES);
    assert_eq!(at_provider[0].clips, 1, "the make sent the designed pack alone");
}

#[test]
fn a_clip_that_is_not_a_wav_with_its_words_is_not_handed() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let not_wav = RefAdd { clips: vec![Clip { media_type: "audio/wav".into(), audio: b"not-a-wav".to_vec(), words: "words".into() }], ..designed("narrator", "calm", "x") };
    let _: RefAdded = vault.owner(verbs::REF_ADD, &not_wav, home());
    let refusal = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert!(refusal.word == words::REF_INVALID && refusal.why.contains("WAV with its transcript"), "{refusal}");
}

#[test]
fn the_same_pack_sent_again_answers_the_first_counts_and_another_pack_in_its_register_is_refused() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let first: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-retry"), home());
    let again: RefAdded = vault.owner(verbs::REF_ADD, &designed("narrator", "calm", "designed-retry"), home());
    assert_eq!(first, again, "an unchanged retry");
    let other = refused(vault.owner_answer(verbs::REF_ADD, &designed("narrator", "calm", "designed-retry-other"), home()));
    assert_eq!(other.word, words::REF_EXISTS, "{other}");
}

#[test]
fn a_fallback_voice_is_a_designed_one() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let subject = vault.let_in("member-1", None);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-fallback"), home());
    let set = vault.set(None, keys::FALLBACK_VOICE, Value::Text("guide".into()));
    vault.done_or_confirmed(set, &name("setting.set"));
    let refusal = refused(vault.owner_answer(verbs::VOICE_FOR, &voice_for("narrator", true), home()));
    assert_eq!(refusal.word, words::NO_VOICE, "a captured voice does not stand in: {refusal}");
    let _: RefAdded = vault.owner(verbs::REF_ADD, &designed("house", "calm", "designed-fallback"), home());
    let set = vault.set(None, keys::FALLBACK_VOICE, Value::Text("house".into()));
    vault.done_or_confirmed(set, &name("setting.set"));
    let given: VoiceGiven = vault.owner(verbs::VOICE_FOR, &voice_for("narrator", true), home());
    assert!(matches!(given, VoiceGiven::Clips { ref voice, .. } if voice == "house"), "{given:?}");
}

#[test]
fn a_captured_pack_names_the_row_of_a_person_of_the_vault() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    let nobody = Id::of(Purpose::new("agentvoice.tests"), &[b"no person"]);
    let refusal = refused(vault.owner_answer(verbs::REF_ADD, &captured("guide", "calm", nobody, "captured-nobody"), home()));
    assert_eq!(refusal.word, words::REF_INVALID, "{refusal}");
    assert!(vault.tables_holding(b"captured-nobody-audio").is_empty(), "nothing is kept");
}

#[test]
fn s8_a_captured_clip_is_removed_only_by_its_subject_or_an_owner_a_member_shown_the_person_is_refused_and_the_clip_stays() {
    let mut vault = vault_with(Answers::AtOnce(TargetState::Verified));
    delete_items_mode(&mut vault, false);
    let subject = vault.let_in("member-1", None);
    // A member here whom the Owner also makes a member of the whole vault, with the core's own verb: shown the person.
    let reader = vault.let_in("member-3", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(reader.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[], core_grant::Reach::Vault);
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "calm", subject.person.id(), "captured-not-theirs"), home());
    let _: RefAdded = vault.owner(verbs::REF_ADD, &captured("guide", "bright", subject.person.id(), "captured-owners-removal"), home());
    let marker = b"captured-not-theirs-audio";
    assert_eq!(vault.tables_holding(marker).len(), 1, "before the call the clip sits in its row");
    vault.reopen();
    // The reader is shown the person and the pack: the voice is handed to them, so a refusal below is not the read rule.
    let given: VoiceGiven = vault.done_by(Some(reader.key), verbs::VOICE_FOR, &voice_for("guide", true), home());
    assert!(matches!(given, VoiceGiven::Clips { .. }), "{given:?}");
    let refusal = refused(vault.call_as(&reader.key, verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "calm".into() }, home()));
    assert_eq!(refusal.word, words::NOT_SUBJECT, "the member preset holds the verb, the body refuses: {refusal}");
    assert_eq!(vault.tables_holding(marker).len(), 1, "the refused removal removed nothing");
    vault.reopen();
    // The Owner's removal goes through. The subject's own removal is pinned by the test of need G95 above: today the
    // subject is not shown a row whose source is their own, so it ends in `agentvoice.no_such_ref` before this check.
    let removed: pack_agent_voices::forms::RefRemoved = vault.owner(verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "bright".into() }, home());
    assert_eq!(removed.clips, 1);
    assert!(vault.tables_holding(b"captured-owners-removal-audio").is_empty(), "the Owner's removal took the clip");
}
