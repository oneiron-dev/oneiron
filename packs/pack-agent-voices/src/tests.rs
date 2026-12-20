//! The pure parts and the declaration: the ported rules of the old bank as properties (FIX 10177, 10220, 1567).

use crate::bank::{CEILING_CLIPS, check_pack, ref_key, settled, target_key};
use crate::forms::{Clip, CloneMade, IntakeRow, Origin, RefAdd, TargetState};
use crate::intake::{ROWS, default_rows, in_force, measure};
use crate::{declaration, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::key_in_parts;
use proptest::prelude::*;

fn place(n: u8) -> Place {
    Place::whole_world(Id::of(Purpose::new("agentvoice.tests"), &[&[n]]))
}

fn pack(clips: Vec<Clip>, register: String, origin: Origin) -> RefAdd {
    RefAdd { voice: "narrator".into(), register, origin, clips }
}

fn clip_of(audio: usize, words: usize) -> Clip {
    Clip { media_type: "audio/wav".into(), audio: vec![7; audio.max(1)], words: "w".repeat(words) }
}

#[test]
fn the_owners_confirmation_is_a_risky_vault_key_that_starts_false_and_restores_live() {
    use core_pack_api::decls::setting::{Restore, SetBy, Sync};
    let d = declaration();
    let key = d.keys.iter().find(|key| key.name == crate::keys::RIGHTS_CONFIRMED).expect("the Owner's confirmation is declared");
    assert_eq!((&key.default, &key.strictest), (&Value::Bool(false), &Value::Bool(false)));
    assert_eq!((key.set_by, key.sync, key.restore), (SetBy::Risky, Sync::Vault, Restore::Live));
}

#[test]
fn a_pack_that_is_not_the_row_it_says_it_is_is_refused() {
    let good = pack(vec![clip_of(4, 4)], "calm".into(), Origin::Generated);
    assert!(check_pack(&good).is_ok());
    let cases = [
        pack(Vec::new(), "calm".into(), Origin::Generated),
        pack(vec![Clip { media_type: "text/plain".into(), ..clip_of(4, 4) }], "calm".into(), Origin::Generated),
        pack(vec![Clip { audio: Vec::new(), ..clip_of(4, 4) }], "calm".into(), Origin::Generated),
        pack(vec![clip_of(4, 4)], " ".into(), Origin::Generated),
        pack(vec![clip_of(4, 4)], "calm".into(), Origin::Designed { vendor: "a\0b".into() }),
        RefAdd { voice: "nar\0rator".into(), ..good.clone() },
        pack(vec![clip_of(1, 1); CEILING_CLIPS + 1], "calm".into(), Origin::Generated),
    ];
    for case in cases {
        assert_eq!(check_pack(&case).unwrap_err().word, words::REF_INVALID, "{case:?}");
    }
}

proptest! {
    /// FIX 10177: a new pack past an intake row is kept whole; the crossing is reported, in row order, and nothing else.
    #[test]
    fn a_pack_past_an_intake_row_is_kept_whole_and_the_crossing_is_reported(clips in 1usize..40, audio in 1usize..64, words in 0usize..64, register in 1usize..40, clip_row in 1i64..40, audio_row in 1i64..2000, words_row in 1i64..64, register_row in 1i64..40) {
        let add = pack(vec![clip_of(audio, words); clips], "r".repeat(register), Origin::Generated);
        prop_assert!(check_pack(&add).is_ok(), "the intake rows refuse nothing");
        let rows = Value::Map([("max_clips_per_pack", clip_row), ("max_audio_bytes_per_pack", audio_row), ("max_transcript_bytes", words_row), ("max_register_bytes", register_row)].into_iter().map(|(k, v)| (k.to_owned(), Value::Int(v))).collect());
        let added = measure(&add, &in_force(Some(&rows)));
        let mut expected = Vec::new();
        if clips as i64 > clip_row { expected.push(IntakeRow::ClipsPerPack) }
        if (clips * audio) as i64 > audio_row { expected.push(IntakeRow::AudioBytesPerPack) }
        if register as i64 > register_row { expected.push(IntakeRow::RegisterBytes) }
        if words as i64 > words_row { expected.push(IntakeRow::WordsBytes) }
        prop_assert_eq!(added.crossed, expected);
        prop_assert_eq!((added.clips as usize, added.audio_bytes as usize), (clips, clips * audio));
    }

    /// A row of zero, a negative row or a row of another type is no row (old `VoiceRefLimits::decode`).
    #[test]
    fn an_intake_row_that_is_not_a_number_above_zero_limits_nothing(row in -5i64..=0) {
        let rows = Value::Map([("max_clips_per_pack".to_owned(), Value::Int(row)), ("max_register_bytes".to_owned(), Value::Text("1".into()))].into_iter().collect());
        let added = measure(&pack(vec![clip_of(1, 1); 3], "calm".into(), Origin::Generated), &in_force(Some(&rows)));
        prop_assert!(added.crossed.is_empty());
    }

    /// FIX 1567: a voice the provider holds for verification is awaiting, not made; an answer with no id is making.
    #[test]
    fn a_voice_held_for_verification_is_awaiting_and_an_answer_with_no_id_is_making(id in "[a-zA-Z0-9]{1,24}", state in prop_oneof![Just(TargetState::Making), Just(TargetState::Awaiting), Just(TargetState::Verified)]) {
        prop_assert_eq!(settled(&CloneMade { provider_voice_id: None, state }).unwrap(), TargetState::Making);
        prop_assert_eq!(settled(&CloneMade { provider_voice_id: Some(id), state }).unwrap(), state);
        let blank = CloneMade { provider_voice_id: Some(" ".into()), state };
        prop_assert!(settled(&blank).is_err(), "an empty id is no voice");
    }

    /// Two voices, registers, providers or places never share a row, and every key hangs in parts on the voice.
    #[test]
    fn two_voices_or_registers_never_share_a_row(a in "[a-z]{1,8}", b in "[a-z]{1,8}", r in "[a-z/]{1,8}", s in "[a-z/]{1,8}") {
        let (one, two) = (ref_key(&kinds::REF, &place(1), &a, &r), ref_key(&kinds::REF, &place(1), &b, &s));
        prop_assert_eq!(one == two, a == b && r == s);
        prop_assert_ne!(ref_key(&kinds::REF, &place(1), &a, &r), ref_key(&kinds::REF, &place(2), &a, &r));
        prop_assert!(key_in_parts(&one.key));
        let provider = Name::parse(&format!("p-{b}")).unwrap();
        prop_assert!(key_in_parts(&target_key(&kinds::TARGET, &place(1), &a, &provider).key));
    }
}

#[test]
fn the_intake_defaults_are_todays_six_rows() {
    assert_eq!(in_force(Some(&default_rows())), [32, 16 * 1024 * 1024, 128, 16_384, 4_096, 4_096]);
    assert_eq!(ROWS.len(), 6);
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 5e114ed2494787e2de3e4292b513b02b76f936e42d944649b77e1a78413c860c",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
