//! The sentences of the gate (the brief's section 6) and the four doors every pack owes, through the base host.

use super::{installed, keep, kept, place, rows_in, set_own};
use core_pack_api::decls::setting::Value;
use pack_personal_asr::forms::{ClipCorrectArgs, ClipCorrected, ClipRef, ClipsListed};
use pack_personal_asr::rows::LabelBy;
use pack_personal_asr::{kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn listed(answer: core_gate::types::CallAnswer) -> ClipsListed {
    decode(&done(answer, &verbs::CLIPS_LIST).0)
}

#[test]
fn installed_with_the_hub_and_used_with_no_step_by_hand() {
    let mut vault = installed();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let clip = kept(keep(&mut vault, None, "first"));
    let mine = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    assert_eq!(mine.clips.iter().map(|c| c.clip).collect::<Vec<_>>(), vec![clip.clip]);
    assert_eq!((mine.unlabelled, mine.clips[0].microphone.as_str()), (1, "desk"));
    let corrected: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &ClipCorrectArgs { clip: clip.clip, text: "a name the person said".into() }, place());
    assert_eq!(corrected, ClipCorrected { clip: clip.clip, replaced: None });
    let mine = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    assert_eq!(mine.clips[0].label, Some((LabelBy::Person, "a name the person said".to_string())));
}

// Guards against keeping a person's speech the vault was told not to keep.
#[test]
fn while_asr_retain_audio_is_off_nothing_of_the_persons_speech_is_kept() {
    let mut vault = installed();
    let off = refused(keep(&mut vault, None, "while-off"));
    assert_eq!(off.word, words::AUDIO_NOT_RETAINED, "the refusal names the guard: {off:?}");
    assert!(off.why.contains("asr.retain_audio"), "the refusal names the key: {off:?}");
    assert!(rows_in(&mut vault, &kinds::CLIP).is_empty(), "no clip row holds the speech");
}

#[test]
fn closed_reopened_and_ticked_the_clips_and_labels_stand_once() {
    let mut vault = installed();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let clip = kept(keep(&mut vault, None, "reopen"));
    let before = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    vault.reopen();
    vault.ticks(2);
    let after = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    assert_eq!(before, after);
    assert_eq!(rows_in(&mut vault, &kinds::CLIP).len(), 1, "one clip row, {:?}", clip.clip);
}

#[test]
fn s2_another_member_reads_none_of_the_first_persons_clips_labels_adapters_or_numbers() {
    let mut vault = installed();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let owners = kept(keep(&mut vault, None, "owners"));
    let _: ClipCorrected = vault.owner(verbs::CLIP_CORRECT, &ClipCorrectArgs { clip: owners.clip, text: "owners-own-words".into() }, place());
    let member = vault.let_in("member-a", Some(place()));
    set_own(&mut vault, Some((&member.key, member.person.id())), pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let theirs = kept(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip("members"), place()));
    // The member, holding every power of the pack by the member's preset, at the same place: only their own clip.
    let seen = listed(vault.call_as(&member.key, verbs::CLIPS_LIST, &(), place()));
    assert_eq!(seen.clips.iter().map(|c| c.clip).collect::<Vec<_>>(), vec![theirs.clip]);
    assert!(seen.clips.iter().all(|c| c.label.is_none()), "no label of the Owner's");
    // Named by its id, the Owner's clip is not there for the member: no correct, no drop.
    let ref_owners = ClipRef { clip: owners.clip };
    assert_eq!(refused(vault.call_as(&member.key, verbs::CLIP_DROP, &ref_owners, place())).word, words::NO_SUCH_CLIP);
    let correct = ClipCorrectArgs { clip: owners.clip, text: "a member's words".into() };
    assert_eq!(refused(vault.call_as(&member.key, verbs::CLIP_CORRECT, &correct, place())).word, words::NO_SUCH_CLIP);
    // Adapters and numbers: none of the Owner's; the way back has nothing of the member's to walk.
    let adapters: pack_personal_asr::forms::AdaptersListed = decode(&done(vault.call_as(&member.key, verbs::ADAPTERS_LIST, &(), place()), &verbs::ADAPTERS_LIST).0);
    assert!(adapters.adapters.is_empty());
    assert_eq!(refused(vault.call_as(&member.key, verbs::ADAPTER_BACK, &(), place())).word, words::NO_EARLIER_VERSION);
    // The Owner's list is still his own, his label untouched.
    let his = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    assert_eq!(his.clips.iter().map(|c| c.clip).collect::<Vec<_>>(), vec![owners.clip]);
    assert_eq!(his.clips[0].label, Some((LabelBy::Person, "owners-own-words".to_string())));
    // A person with no Grant at all is refused for the missing power.
    let stranger = vault.let_in("member-b", None);
    assert_eq!(refused(vault.call_as(&stranger.key, verbs::CLIPS_LIST, &(), place())).word, core_grant::words::MISSING_POWER);
}
