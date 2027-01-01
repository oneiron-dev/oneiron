use super::*;
use pack_personal_asr::forms::{
    AdaptersListed, ClipCorrectArgs, ClipCorrected, ClipKept, ClipRef, ClipsListed,
};
use pack_personal_asr::rows::{LabelBy, split_of};
use pack_personal_asr::{kinds, verbs::*, words};
use proofs_host::{
    models::{BodyAlone, Rows, call_of_a_person, encode},
    refused,
};

fn recording() -> Vault {
    let mut v = installed(base());
    set_own(&mut v, keys::RETAIN_AUDIO, Value::Bool(true));
    v
}

fn list(v: &mut Vault) -> ClipsListed {
    v.owner(CLIPS_LIST, &(), place())
}

#[test]
fn installed_with_the_hub_and_used_with_no_step_by_hand() {
    let mut v = recording();
    let kept: ClipKept = v.owner(CLIP_KEEP, &clip("first"), place());
    let mine = list(&mut v);
    assert_eq!(mine.unlabelled, 1);
    let [seen] = mine.clips.as_slice() else {
        panic!("one clip")
    };
    assert_eq!(
        (seen.clip, seen.microphone.as_str(), seen.split),
        (kept.clip, "desk", split_of(&kept.clip))
    );
    let correction = ClipCorrectArgs {
        clip: kept.clip,
        text: "a name the person said".into(),
    };
    let changed: ClipCorrected = v.owner(CLIP_CORRECT, &correction, place());
    assert_eq!(
        changed,
        ClipCorrected {
            clip: kept.clip,
            replaced: None
        }
    );
    assert_eq!(
        list(&mut v).clips[0].label,
        Some((LabelBy::Person, correction.text))
    );
}

#[test]
fn while_asr_retain_audio_is_off_nothing_of_the_persons_speech_is_kept() {
    let mut v = installed(base());
    let off = refused(v.owner_answer(CLIP_KEEP, &clip("while-off"), place()));
    assert_eq!(off.word, words::AUDIO_NOT_RETAINED);
    assert!(off.why.contains("asr.retain_audio"));
    assert!(rows_in(&mut v, &kinds::CLIP).is_empty());
}

#[test]
fn closed_reopened_and_ticked_the_clips_and_labels_stand_once() {
    let mut v = recording();
    let kept: ClipKept = v.owner(CLIP_KEEP, &clip("reopen"), place());
    let correction = ClipCorrectArgs {
        clip: kept.clip,
        text: "kept across restarts".into(),
    };
    let _: ClipCorrected = v.owner(CLIP_CORRECT, &correction, place());
    let before = list(&mut v);
    assert_eq!(before.unlabelled, 0);
    assert_eq!(before.clips[0].label, Some((LabelBy::Person, correction.text)));
    v.reopen();
    v.ticks(2);
    assert_eq!(before, list(&mut v));
    for table in [kinds::CLIP, kinds::LABEL] {
        assert_eq!(rows_in(&mut v, &table).len(), 1, "{table}");
    }
}

#[test]
fn members_only_read_and_change_their_own_speech() {
    let mut v = recording();
    let owners: ClipKept = v.owner(CLIP_KEEP, &clip("owners"), place());
    let correction = ClipCorrectArgs {
        clip: owners.clip,
        text: "owners-own-words".into(),
    };
    let _: ClipCorrected = v.owner(CLIP_CORRECT, &correction, place());
    let member = v.let_in("member-a", Some(place()));
    let who = Some(member.key);
    member_setting(
        &mut v,
        member.key,
        member.person.id(),
        keys::RETAIN_AUDIO,
        Value::Bool(true),
    );
    let theirs: ClipKept = v.done_by(who, CLIP_KEEP, &clip("member"), place());
    let seen: ClipsListed = v.done_by(who, CLIPS_LIST, &(), place());
    assert_eq!(seen.clips.len(), 1);
    assert_eq!((seen.clips[0].clip, &seen.clips[0].label), (theirs.clip, &None));
    let reference = ClipRef { clip: owners.clip };
    let change = ClipCorrectArgs {
        clip: owners.clip,
        text: "member's words".into(),
    };
    let drop = v.call_as(&member.key, CLIP_DROP, &reference, place());
    let edit = v.call_as(&member.key, CLIP_CORRECT, &change, place());
    for denied in [drop, edit] {
        assert_eq!(refused(denied).word, words::NO_SUCH_CLIP);
    }
    let empty: AdaptersListed = v.done_by(who, ADAPTERS_LIST, &(), place());
    assert!(empty.adapters.is_empty());
    let back = v.call_as(&member.key, ADAPTER_BACK, &(), place());
    assert_eq!(refused(back).word, words::NO_EARLIER_VERSION);
    let his = list(&mut v);
    assert_eq!(his.clips.len(), 1);
    assert_eq!(his.clips[0].clip, owners.clip);
    assert_eq!(his.clips[0].label, Some((LabelBy::Person, correction.text)));
    let stranger = v.let_in("member-b", None);
    let missing = v.call_as(&stranger.key, CLIPS_LIST, &(), place());
    assert_eq!(refused(missing).word, core_grant::words::MISSING_POWER);
}

#[test]
fn recording_admits_only_bounded_audio_with_a_valid_tag_and_header() {
    let mut v = recording();
    let wav = |rate, claimed, len| wave(rate, claimed, &vec![0; len]);
    let longest = 120_000 * 8;
    for size in [4_000, longest] {
        let input = wav(8_000, size, size as usize);
        let kept: ClipKept = v.owner(CLIP_KEEP, &input, place());
        let seen = list(&mut v)
            .clips
            .into_iter()
            .find(|c| c.clip == kept.clip)
            .unwrap();
        assert_eq!(seen.length_ms, u64::from(size / 8));
    }
    let mut cx = call_of_a_person(place(), 1, Default::default());
    cx.settings.insert(keys::RETAIN_AUDIO, Value::Bool(true));
    let pack = body();
    let b = BodyAlone::new(&pack, cx, Rows::default(), []);
    let valid = || wav(8_000, 4_000, 4_000);
    for bad in [
        ClipKeepArgs {
            audio: vec![],
            ..valid()
        },
        ClipKeepArgs {
            audio: b"RIFF-made-up-audio".to_vec(),
            ..valid()
        },
        wav(8_000, 30 * 60 * 8_000, 4_000),
        wav(8_000, longest + 8, longest as usize + 8),
        wav(1_000, 0, 0),
        wav(0, 4_000, 4_000),
        wav(8_000, 4_000, 8 * 1024 * 1024),
        ClipKeepArgs {
            media_type: "text/plain".into(),
            ..valid()
        },
        ClipKeepArgs {
            microphone: "Desk Mic".into(),
            ..valid()
        },
        ClipKeepArgs {
            microphone: "m".repeat(65),
            ..valid()
        },
    ] {
        let error = b.call(&CLIP_KEEP, encode(&bad)).unwrap_err();
        assert_eq!(error.word, words::BAD_CLIP);
    }
}
