//! The sentences of the gate (the brief's section 6) and the four doors every pack owes, through the base host.

use super::{installed, keep, kept, place, rows_in, set_own};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_personal_asr::forms::{ClipCorrectArgs, ClipCorrected, ClipRef, ClipsListed, InForce, Vocabulary};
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
fn s3_with_asr_retain_audio_off_for_a_person_nothing_of_their_speech_is_kept_and_turned_off_later_no_new_clip_is_kept_and_the_clips_kept_before_stay() {
    let mut vault = installed();
    // Off by default: refused with the key that would let it through, and no stored row holds the sound.
    let off = refused(keep(&mut vault, None, "while-off"));
    assert_eq!(off.word, words::AUDIO_NOT_RETAINED);
    assert!(off.why.contains("asr.retain_audio"), "the refusal names the key");
    assert!(vault.tables_holding(b"made-up-audio-while-off").is_empty(), "no row holds the speech");
    vault.reopen();
    assert!(vault.large_bytes_holding(b"made-up-audio-while-off").is_empty(), "no large bytes hold the speech");
    vault.reopen();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let before = kept(keep(&mut vault, None, "while-on"));
    assert!(!vault.large_bytes_holding(b"made-up-audio-while-on").is_empty(), "the kept clip's sound is stored");
    vault.reopen();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(false));
    assert_eq!(refused(keep(&mut vault, None, "off-again")).word, words::AUDIO_NOT_RETAINED);
    let mine = listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place()));
    assert_eq!(mine.clips.iter().map(|c| c.clip).collect::<Vec<_>>(), vec![before.clip], "the clip kept before stays");
    assert!(vault.large_bytes_holding(b"made-up-audio-off-again").is_empty());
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

#[test]
fn s7_an_erase_of_the_person_takes_every_clip_label_and_their_bytes_also_with_the_body_switched_off() {
    let mut vault = installed();
    let member = vault.let_in("member-a", Some(place()));
    set_own(&mut vault, Some((&member.key, member.person.id())), pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let theirs = kept(vault.call_as(&member.key, verbs::CLIP_KEEP, &super::clip("erase-me"), place()));
    let correct = ClipCorrectArgs { clip: theirs.clip, text: "label-words-to-erase-5f1e".into() };
    done(vault.call_as(&member.key, verbs::CLIP_CORRECT, &correct, place()), &verbs::CLIP_CORRECT);
    // Before: the sound and the label sit in stored rows.
    assert_eq!(vault.large_bytes_holding(b"made-up-audio-erase-me").len(), 1, "the sound is stored, used by the clip's row");
    vault.reopen();
    assert!(!vault.tables_holding(b"label-words-to-erase-5f1e").is_empty(), "the label is stored");
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    let switched = vault.owner_answer(off.clone(), &pack_personal_asr::PACK, place());
    vault.done_or_confirmed(switched, &off);
    vault.erase(&RowKey::by_id(TABLE_ENTITY, member.person.id()), place());
    let left = vault.large_bytes_holding(b"made-up-audio-erase-me");
    assert!(left.is_empty(), "no large bytes hold the sound: {left:?}");
    vault.reopen();
    assert!(vault.tables_holding(b"made-up-audio-erase-me").is_empty(), "no stored row holds the sound");
    vault.reopen();
    assert!(vault.tables_holding(b"label-words-to-erase-5f1e").is_empty(), "no stored row holds the label");
    vault.reopen();
    assert!(rows_in(&mut vault, &kinds::CLIP).is_empty() && rows_in(&mut vault, &kinds::LABEL).is_empty(), "no row of the person's stays");
}

#[test]
fn s8_the_vocabulary_holds_only_names_from_rows_the_person_is_shown() {
    use core_gate::core_body::part_a::memory::{PUT_ENTITY, PutEntityInput};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::{Axis, Place};
    let mut vault = installed();
    // Two facets of the vault's world: the member reaches the first alone.
    let facet = |name: &[u8]| Place { facet: Axis::One(Id::of(Purpose::new("asr.test_facet"), &[name])), ..place() };
    let (theirs, apart) = (facet(b"shared"), facet(b"apart"));
    let member = vault.let_in("member-a", Some(theirs));
    let put = |label: &str| PutEntityInput { kind: core_pack_api::base::register::Name::new("memory.contact"), origin: format!("origin-of-{}", label.len() + label.as_bytes()[0] as usize).into_bytes(), label: label.into(), fields: Default::default(), level: 0, written_from: Vec::new() };
    for (label, at) in [("shown-name-a1", theirs), ("hidden-name-b2", apart)] {
        let frame = core_pack_api::ActInput { place: Some(at), args: postcard::to_allocvec(&put(label)).expect("plain data"), ..Default::default() };
        done(vault.owner_frame(PUT_ENTITY, frame, at), &PUT_ENTITY);
    }
    let texts = |v: &Vocabulary| v.hotwords.iter().map(|h| h.text.clone()).collect::<Vec<_>>();
    // First: the hidden name IS a hotword for the Owner, who is shown its row.
    let owners: Vocabulary = vault.owner(verbs::VOCABULARY_READ, &(), place());
    assert!(texts(&owners).contains(&"hidden-name-b2".to_string()) && texts(&owners).contains(&"shown-name-a1".to_string()), "{owners:?}");
    // The member, at the place they reach: the name they are shown, not the other.
    let seen: Vocabulary = decode(&done(vault.call_as(&member.key, verbs::VOCABULARY_READ, &(), theirs), &verbs::VOCABULARY_READ).0);
    assert_eq!(texts(&seen), vec!["shown-name-a1".to_string()]);
    assert_eq!(seen.score, None, "no score is set: the runtime's own");
}

#[test]
fn the_way_back_with_no_adapter_in_force_says_there_is_no_earlier_version() {
    let mut vault = installed();
    assert_eq!(refused(vault.owner_answer(verbs::ADAPTER_BACK, &(), place())).word, words::NO_EARLIER_VERSION);
    let promote = pack_personal_asr::forms::AdapterRef { version: 1 };
    assert_eq!(refused(vault.owner_answer(verbs::ADAPTER_PROMOTE, &promote, place())).word, words::NO_SUCH_ADAPTER);
    let _ = InForce { version: 0, before: None };
}



#[test]
fn a_clips_length_is_read_from_its_own_header_and_a_clip_over_a_bound_or_with_no_header_is_refused_with_asr_bad_clip() {
    let mut vault = installed();
    set_own(&mut vault, None, pack_personal_asr::keys::RETAIN_AUDIO, Value::Bool(true));
    let _ = kept(keep(&mut vault, None, "four-seconds"));
    assert_eq!(listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place())).clips[0].length_ms, 4_000, "the header's four seconds");
    // A header that says thirty minutes over four seconds of data: refused, so no clip claims minutes it lacks.
    let mut claims = super::clip("claims-thirty-minutes");
    claims.audio[40..44].copy_from_slice(&(30 * 60 * 8_000u32).to_le_bytes());
    assert_eq!(refused(vault.owner_answer(verbs::CLIP_KEEP, &claims, place())).word, words::BAD_CLIP);
    // Bytes with no header of a sound: refused.
    let raw = pack_personal_asr::forms::ClipKeepArgs { audio: b"RIFF-made-up-audio".to_vec(), ..super::clip("no-header") };
    assert_eq!(refused(vault.owner_answer(verbs::CLIP_KEEP, &raw, place())).word, words::BAD_CLIP);
    assert_eq!(listed(vault.owner_answer(verbs::CLIPS_LIST, &(), place())).clips.len(), 1, "nothing more was kept");
}
