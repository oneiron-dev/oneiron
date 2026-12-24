//! What every pack owes (the guide, part 6), sentence 5 as the Owner's own machine reads it, and the doors of the
//! ported rules of the old bank.

use super::stand_in_cloner::{Answers, ProviderVoice, TABLE_VOICES};
use super::{captured, designed, home, make, name, priced, voice_for, vault_with};
use core_pack_api::decls::setting::Value;
use pack_agent_voices::forms::{RefAdded, RefRemove, TargetRow, TargetState, TargetStateSeen, VoiceGiven};
use pack_agent_voices::{keys, kinds, verbs, words};
use proofs_host::{Vault, decode, done, refused};

fn made(vault: &mut Vault, voice: &str) -> TargetStateSeen {
    decode(&done(vault.owner_frame(verbs::TARGET_MAKE, priced(&make(voice), 500), home()), &verbs::TARGET_MAKE).0)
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
    // The member preset holds the verb and not its act power, which no role ships: the call is held
    // for the Owner's yes to that power, whatever the mode of the class. On his no it never runs.
    let remove = RefRemove {
        voice: "guide".into(),
        register: "calm".into(),
    };
    let held = vault.call_as(&reader.key, verbs::REF_REMOVE, &remove, home());
    vault.deny_held_power(held, &verbs::REF_REMOVE);
    assert_eq!(
        vault.tables_holding(marker).len(),
        1,
        "the removal the Owner said no to removed nothing"
    );
    vault.reopen();
    // The Owner's removal goes through. The subject's own removal is pinned by the test of need G95 above: today the
    // subject is not shown a row whose source is their own, so it ends in `agentvoice.no_such_ref` before this check.
    let removed: pack_agent_voices::forms::RefRemoved = vault.owner(verbs::REF_REMOVE, &RefRemove { voice: "guide".into(), register: "bright".into() }, home());
    assert_eq!(removed.clips, 1);
    assert!(vault.tables_holding(b"captured-owners-removal-audio").is_empty(), "the Owner's removal took the clip");
}
