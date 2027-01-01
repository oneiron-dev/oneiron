//! The declaration and the pure parts: the word error rate, the vocabulary recall, the rule of promotion, the
//! comparison a promotion makes, the splits and the keys of the rows.

use crate::body::adapters::compared_with;
use crate::body::clips::clip_admitted;
use crate::forms::ClipKeepArgs;
use crate::rows::{self, AdapterRow, AdapterState, Numbers, Split};
use crate::scoring::{self, NotBetter, Pair};
use crate::{declaration, keys, kinds, other, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::rows::store::BlobHash;
use crate::{
    LocalLmPolicy, PostEditFallback, PostEditOptions, PostEditRoute, build_local_post_edit_prompt,
    post_edit_deterministic, post_edit_with_local_lm, verify_local_post_edit_reply,
};
use proptest::prelude::*;

const TEST: Purpose = Purpose::new("asr.pure_test");

fn id(n: u8) -> Id {
    Id::of(TEST, &[&[n]])
}

#[test]
fn the_declaration_validates_and_says_what_is_true() {
    let d = declaration();
    assert_eq!(core_pack::validate::validate(&d), Ok(()));
    // Every row goes with the erase of its person.
    assert!(d.kinds.iter().all(|k| k.goes_with == vec![other::PERSON]), "every kind goes with the person");
    // The two risky keys: a voice leaving the machine for a label, and the code handed every person's voice.
    let risky: Vec<_> = d.keys.iter().filter(|k| k.set_by == SetBy::Risky).map(|k| k.name.clone()).collect();
    assert_eq!(risky, vec![keys::TEACHER_OUTSIDE, keys::RUNTIME_FILLED_BY]);
    // The serve's answer is the person's words: never kept by the Gate.
    let serve = d.verbs.iter().find(|v| v.name == verbs::SLOT_SERVE).expect("declared");
    assert!(serve.answer_not_kept && serve.fills.is_some());
    // No job, filler entry or Owner's key in a member's preset.
    let member = &d.words.role_presets[0].powers;
    for not in [verbs::LABEL_OWED, verbs::TUNE_DUE, verbs::RUN_SETTLE, verbs::SLOT_SERVE, verbs::SLOT_DESCRIBE] {
        assert!(!member.contains(&not), "{not} is in no preset");
    }
    // The base is named by no code: the key's default is empty.
    let base = d.keys.iter().find(|k| k.name == keys::BASE).expect("declared");
    assert_eq!(base.default.as_text(), Some(""));
    // Each key is read by code, or not declared: no code reads a count of corrections, so none is declared.
    assert!(!d.keys.iter().any(|k| k.name.as_str() == "asr.tune.after_corrections"), "a key no code reads");
    let retain = d.keys.iter().find(|k| k.name == keys::RETAIN_AUDIO).expect("declared");
    assert_eq!(retain.default.as_bool().unwrap_or(false), false, "nothing is kept until the person turns it on (absent reads off)");
    assert!(d.kinds.iter().any(|k| k.name == kinds::CLIP));
    // The one undo named is true: a dropped clip is the kept one taken back whole.
    let undo_of = |verb| d.verbs.iter().find(|v| v.name == verb).map(|v| v.access.clone());
    assert!(matches!(undo_of(verbs::CLIP_KEEP), Some(core_pack_api::Access::Write { undo: core_pack_api::Undo::ByVerb { verb }, .. }) if verb == verbs::CLIP_DROP));
    assert!(matches!(undo_of(verbs::ADAPTER_PROMOTE), Some(core_pack_api::Access::Write { undo: core_pack_api::Undo::Unstated, .. })));
}

#[test]
fn the_word_error_rate_counts_substitutions_insertions_and_deletions() {
    assert_eq!(scoring::word_edits("a b c", "a b c"), 0);
    assert_eq!(scoring::word_edits("a b c", "a x c"), 1);
    assert_eq!(scoring::word_edits("a b c", "a c"), 1);
    assert_eq!(scoring::word_edits("a b c", "a b c d"), 1);
    assert_eq!(scoring::word_edits("", "a b"), 2);
    assert_eq!(scoring::word_edits("Termzq Termxv", "termzq termxv"), 0, "case is not a word's difference");
    let n = scoring::numbers(&[Pair { reference: "call termzq now", hypothesis: "call cuba now" }], &["Termzq".to_string()]);
    assert_eq!(n, Numbers { word_error: 3_333, vocabulary_recall: 0, clips: 1 });
    let n = scoring::numbers(&[Pair { reference: "call termzq now", hypothesis: "call termzq now" }], &["Termzq".to_string()]);
    assert_eq!(n, Numbers { word_error: 0, vocabulary_recall: 10_000, clips: 1 });
    assert_eq!(scoring::numbers(&[], &[]), Numbers { word_error: 0, vocabulary_recall: 10_000, clips: 0 });
}

fn words() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(vec!["a", "b", "termzq", "termxv", "c"]), 0..12).prop_map(|w| w.join(" "))
}

fn numbers() -> impl Strategy<Value = Numbers> {
    (0u32..10_001, 0u32..10_001).prop_map(|(word_error, vocabulary_recall)| Numbers { word_error, vocabulary_recall, clips: 5 })
}

proptest! {
    #[test]
    fn the_edit_distance_is_symmetric_and_bounded(r in words(), h in words()) {
        let (rl, hl) = (r.split_whitespace().count() as u64, h.split_whitespace().count() as u64);
        let d = scoring::word_edits(&r, &h);
        prop_assert_eq!(d, scoring::word_edits(&h, &r));
        prop_assert!(d <= rl.max(hl) && d >= rl.abs_diff(hl));
        prop_assert_eq!(scoring::word_edits(&r, &r), 0);
    }

    #[test]
    fn a_candidate_is_promoted_exactly_when_no_number_is_worse_and_one_is_better(c in numbers(), f in numbers()) {
        let better = c.word_error <= f.word_error && c.vocabulary_recall >= f.vocabulary_recall && (c.word_error < f.word_error || c.vocabulary_recall > f.vocabulary_recall);
        let verdict = scoring::verdict(&c, &f);
        prop_assert_eq!(verdict.is_ok(), better);
        match verdict {
            Err(NotBetter::WordErrorWorse) => prop_assert!(c.word_error > f.word_error),
            Err(NotBetter::RecallWorse) => prop_assert!(c.vocabulary_recall < f.vocabulary_recall && c.word_error <= f.word_error),
            Err(NotBetter::NeitherBetter) => prop_assert!(c.word_error == f.word_error && c.vocabulary_recall == f.vocabulary_recall),
            _ => {}
        }
    }

    #[test]
    fn a_clips_split_is_fixed_by_its_id_and_its_person_is_read_back_from_every_key(n in any::<u8>(), m in any::<u8>()) {
        let (person, clip) = (id(n), id(m.wrapping_add(1)));
        prop_assert_eq!(rows::split_of(&clip), rows::split_of(&clip));
        for key in [rows::clip_key(person, clip), rows::label_key(person, clip), rows::adapter_key(person, clip), rows::run_key(person, clip)] {
            prop_assert_eq!(rows::person_of(&key.key), Some(person));
            prop_assert!(key.key.starts_with(&person.to_stored()) && key.key[33] == b'/', "the key hangs on the person's whole key");
        }
    }
}

#[test]
fn numbers_measured_on_other_clips_are_not_compared() {
    assert_eq!(scoring::verdict(&Numbers { clips: 4, ..Numbers::default() }, &Numbers { clips: 5, ..Numbers::default() }), Err(NotBetter::OtherClips));
    assert_eq!(scoring::verdict(&Numbers::default(), &Numbers::default()), Err(NotBetter::NoNumbers), "no held-out clip: nothing to promote on");
    let none = AdapterRow { numbers: Numbers::default(), ..adapter(1, AdapterState::Candidate, None) };
    assert_eq!(compared_with(&none, None), Err(NotBetter::NoNumbers), "an adapter with no numbers is compared with nothing");
}

fn adapter(version: u32, state: AdapterState, against: Option<(u32, Numbers)>) -> AdapterRow {
    let n = Numbers { word_error: 500, vocabulary_recall: 9_000, clips: 5 };
    AdapterRow { version, base: "base".into(), run: id(9), blob: BlobHash::of(b"adapter"), bytes: 7, numbers: n, stock: Numbers { word_error: 900, ..n }, state, before: None, against }
}

#[test]
fn a_candidate_is_compared_with_the_stock_base_or_with_the_adapter_in_force_it_was_measured_against() {
    let fresh = adapter(1, AdapterState::Candidate, None);
    assert_eq!(compared_with(&fresh, None).map(|n| n.word_error), Ok(900), "no adapter in force: the stock base");
    let now = adapter(1, AdapterState::InForce, None);
    let measured = Numbers { word_error: 600, vocabulary_recall: 8_000, clips: 5 };
    assert_eq!(compared_with(&adapter(2, AdapterState::Candidate, Some((1, measured))), Some(&now)), Ok(measured));
    let other_now = adapter(3, AdapterState::InForce, None);
    assert_eq!(compared_with(&adapter(2, AdapterState::Candidate, Some((1, measured))), Some(&other_now)), Err(NotBetter::OtherClips), "the one in force changed since");
}

#[test]
fn a_clip_is_admitted_only_with_sound_a_length_an_audio_type_and_a_tag() {
    use crate::body::clips::{CLIP_BYTES_MAX, CLIP_MS_MAX};
    // A RIFF/WAVE sound of `rate` bytes a second whose `data` chunk says `said` bytes and holds `held`.
    let wav = |rate: u32, said: u32, held: usize| {
        let fmt = [&1u16.to_le_bytes()[..], &1u16.to_le_bytes(), &rate.to_le_bytes(), &rate.to_le_bytes(), &1u16.to_le_bytes(), &8u16.to_le_bytes()].concat();
        [&b"RIFF"[..], &0u32.to_le_bytes(), b"WAVE", b"fmt ", &16u32.to_le_bytes(), &fmt, b"data", &said.to_le_bytes(), &vec![0u8; held]].concat()
    };
    let ok = ClipKeepArgs { audio: wav(8_000, 4_000, 4_000), media_type: "audio/wav".into(), microphone: "desk-2".into() };
    assert_eq!(clip_admitted(&ok), Ok(500), "the length is the header's: 4,000 bytes at 8,000 a second");
    let longest = (CLIP_MS_MAX * 8) as u32;
    assert_eq!(clip_admitted(&ClipKeepArgs { audio: wav(8_000, longest, longest as usize), ..ok.clone() }), Ok(CLIP_MS_MAX));
    for bad in [
        ClipKeepArgs { audio: Vec::new(), ..ok.clone() },
        ClipKeepArgs { audio: b"RIFF-made-up-audio".to_vec(), ..ok.clone() },
        ClipKeepArgs { audio: wav(8_000, 30 * 60 * 8_000, 4_000), ..ok.clone() },
        ClipKeepArgs { audio: wav(8_000, longest + 8, longest as usize + 8), ..ok.clone() },
        ClipKeepArgs { audio: wav(1_000, 0, 0), ..ok.clone() },
        ClipKeepArgs { audio: wav(0, 4_000, 4_000), ..ok.clone() },
        ClipKeepArgs { audio: wav(8_000, 4_000, CLIP_BYTES_MAX), ..ok.clone() },
        ClipKeepArgs { media_type: "text/plain".into(), ..ok.clone() },
        ClipKeepArgs { microphone: "Desk Mic".into(), ..ok.clone() },
        ClipKeepArgs { microphone: "m".repeat(65), ..ok.clone() },
    ] {
        assert!(clip_admitted(&bad).is_err(), "{:?}", (bad.audio.len(), &bad.media_type, &bad.microphone));
    }
    assert_eq!(rows::split_of(&id(1)), rows::split_of(&id(1)));
    assert!([Split::Train, Split::Dev, Split::HeldOut].contains(&rows::split_of(&id(2))));
}

#[test]
fn personal_asr_form_walker_covers_every_declared_verb() {
    let mut probe = core_pack_api::FormNames::default();
    crate::forms(&mut probe);
    probe.against(&crate::declaration()).unwrap();
}

#[test]
fn false_starts_drop_out_but_an_ordinary_stutter_keeps_one_word() {
    let options = PostEditOptions::default();
    let raw = "um the the uh Blink build";
    let edit = post_edit_deterministic(raw, &[], &options);
    assert_eq!(edit.raw_text, raw);
    assert_eq!(edit.edited_text, "Blink build");
    assert_eq!(edit.fillers_removed, 4);
    assert!(edit.changed && !edit.used_local_lm && edit.fallback_reason.is_none());

    let raw = "erm, take the THE umbrella, UHM, go go ahead ah with `uh_var`";
    let edit = post_edit_deterministic(raw, &[], &options);
    assert_eq!(
        edit.edited_text,
        "Take the umbrella, go ahead with `uh_var`"
    );
    assert_eq!(edit.fillers_removed, 5);
}

#[test]
fn hyphenated_fillers_belong_to_the_compound() {
    for (raw, expected) in [
        ("Uh-huh, that works", "Uh-huh, that works"),
        ("uh-oh", "Uh-oh"),
        ("uh-uh", "Uh-uh"),
        ("say well-uh and well‑um", "Say well-uh and well‑um"),
    ] {
        let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
        assert_eq!(edit.edited_text, expected);
        assert_eq!(edit.fillers_removed, 0);
    }
}

#[test]
fn a_removed_hesitation_leaves_no_stray_punctuation() {
    for (raw, expected) in [
        ("Okay. Um. Let's go.", "Okay. Let's go."),
        ("Um. Hello there.", "Hello there."),
        ("I went, um. Then left.", "I went. Then left."),
        ("Uh... Erm? Ah! Um, yes.", "Yes."),
    ] {
        let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
        assert_eq!(edit.edited_text, expected);
    }
}

#[test]
fn token_stream_keeps_sentence_stop_after_non_word_and_protected_literals() {
    for (raw, expected) in [
        (
            "Sales rose 50% um. Then they fell.",
            "Sales rose 50%. Then they fell.",
        ),
        ("Did you run `cargo test` um?", "Did you run `cargo test`?"),
        ("Did you run `cargo test`, um?", "Did you run `cargo test`?"),
        ("Check (draft) uh! Next step.", "Check (draft)! Next step."),
        (
            "See src/post_edit.rs, um. Done.",
            "See src/post_edit.rs. Done.",
        ),
        ("Okay. Um. Let's go.", "Okay. Let's go."),
        ("Um? Start now.", "Start now."),
        (
            "Use `foo bar` uh, then run `.env` check.",
            "Use `foo bar` then run `.env` check.",
        ),
        (
            "See https://example.org/um, uh",
            "See https://example.org/um",
        ),
        ("Note: um? try again.", "Note: try again."),
        (
            "Check `uh  oh`, um the the uh! next.",
            "Check `uh  oh`! Next.",
        ),
    ] {
        let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
        assert_eq!(edit.edited_text, expected, "{raw}");
    }
}

#[test]
fn a_dot_prefix_keeps_its_space_but_a_full_stop_does_not() {
    for (raw, expected) in [
        ("open the .env file", "Open the .env file"),
        ("about .5 percent", "About .5 percent"),
        ("see ._cache", "See ._cache"),
        ("hello .", "Hello."),
    ] {
        let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
        assert_eq!(edit.edited_text, expected);
    }
}

#[test]
fn only_function_words_collapse_across_case_and_grammatical_pairs_survive() {
    for (raw, expected, removed) in [
        ("ask Mark mark the file", "Ask Mark mark the file", 0),
        ("the THE", "The", 1),
        ("I know that that works.", "I know that that works.", 0),
        ("He had had enough.", "He had had enough.", 0),
    ] {
        let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
        assert_eq!(edit.edited_text, expected);
        assert_eq!(edit.fillers_removed, removed);
    }
}

#[test]
fn verified_replies_get_only_glossary_and_spacing_edits() {
    for (reply, expected) in [
        ("He had had enough.", "He had had enough."),
        ("Uh-huh, that works.", "Uh-huh, that works."),
        ("open the .env file", "open the .env file"),
        ("um, go go  to oneiron .", "um, go go to Oneiron."),
    ] {
        let edit = post_edit_with_local_lm(
            &format!("um {reply}"),
            &["Oneiron".into()],
            &PostEditOptions::default(),
            PostEditRoute::LocalOnThisMachine,
            LocalLmPolicy::default(),
            |_| Some(reply.to_owned()),
        );
        assert!(edit.used_local_lm);
        assert_eq!(edit.edited_text, expected);
        assert_eq!(edit.fillers_removed, 0);
    }
}

#[test]
fn glossary_matches_inside_and_across_compounds_on_both_routes() {
    let options = PostEditOptions::default();
    let check = |raw: &str, reply: &str, term: &str, expected: &str| {
        let names = [term.to_owned()];
        let edit = post_edit_deterministic(raw, &names, &options);
        let local = post_edit_with_local_lm(
            raw,
            &names,
            &options,
            PostEditRoute::LocalOnThisMachine,
            LocalLmPolicy::default(),
            |_| Some(reply.to_owned()),
        );
        assert!(local.used_local_lm);
        for result in [edit, local] {
            assert_eq!(result.edited_text, expected, "{raw}");
            assert_eq!(result.glossary_hits, [term], "{raw}");
        }
    };
    check(
        "the blink-based build",
        "The blink-based build",
        "Blink",
        "The Blink-based build",
    );
    for joiner in ['-', '\u{2010}', '\u{2011}', '\u{2013}', '\u{ad}'] {
        let raw = format!("non{joiner}oneiron");
        check(&raw, &raw, "Oneiron", &format!("non{joiner}Oneiron"));
    }
    for (raw, term, expected) in [
        ("blink team-wide", "Blink Team", "Blink Team-wide"),
        ("cross-entropy loss", "Cross-Entropy", "Cross-Entropy loss"),
    ] {
        check(raw, raw, term, expected);
    }

    for (raw, expected, removed) in [
        ("uh-huh, um, okay", "Uh-huh, okay", 1),
        ("foo-bar and uh-huh", "foo-bar and uh-huh", 0),
    ] {
        let edit = post_edit_deterministic(raw, &[], &options);
        assert_eq!(edit.edited_text, expected);
        assert_eq!(edit.fillers_removed, removed);
    }
}

#[test]
fn adjacent_literals_and_words_need_a_space_only_when_a_filler_separated_them() {
    let options = PostEditOptions::default();
    for (raw, expected) in [
        ("The `Token`s are ready.", "The `Token`s are ready."),
        ("pre`x` value", "Pre`x` value"),
        ("`x`um foo", "`x` foo"),
        ("foo um`x`", "Foo `x`"),
        ("`cargo test` um?", "`cargo test`?"),
        ("50% um.", "50%."),
    ] {
        let edit = post_edit_deterministic(raw, &[], &options);
        assert_eq!(edit.edited_text, expected, "{raw}");

        let local = post_edit_with_local_lm(
            raw,
            &[],
            &options,
            PostEditRoute::LocalOnThisMachine,
            LocalLmPolicy::default(),
            |_| Some(raw.to_owned()),
        );
        assert!(local.used_local_lm);
        assert_eq!(local.edited_text, raw);
    }
}

#[test]
fn literals_are_opaque_to_filler_glossary_spacing_and_case_edits() {
    let raw = "`um  blink , uh` and http://um/blink https://uh/blink?a=ah /blink/um `uh_var`";
    let edit = post_edit_deterministic(raw, &["Blink".into()], &PostEditOptions::default());
    assert_eq!(edit.edited_text, raw);
    assert!(!edit.changed);
    assert_eq!(edit.fillers_removed, 0);
    assert!(edit.glossary_hits.is_empty());
}

#[test]
fn dictation_spacing_and_sentence_case_preserve_line_breaks_and_identifiers() {
    let raw = "  hello\t there , friends  ! how  are you ?\n\nmy_var  : ok ; done .\nfoo.rs";
    let edit = post_edit_deterministic(raw, &[], &PostEditOptions::default());
    assert_eq!(
        edit.edited_text,
        "Hello there, friends! How are you?\n\nmy_var: ok; done.\nfoo.rs"
    );
}

#[test]
fn hotwords_match_whole_words_and_longest_first_regardless_of_vault_order() {
    let mut names = [
        "Tiny",
        "TinyLID",
        "Oneiron",
        "Hegel",
        "Anneal",
        "Blink",
        "Blink Team",
        "TinyLID",
    ]
    .map(String::from);
    let options = PostEditOptions::default();
    let raw = "tiny lid and oneiron with hegel and anneal";
    let edit = post_edit_deterministic(raw, &names, &options);
    assert_eq!(
        edit.edited_text,
        "TinyLID and Oneiron with Hegel and Anneal"
    );
    assert_eq!(
        edit.glossary_hits,
        ["Anneal", "Hegel", "Oneiron", "TinyLID"]
    );

    let raw = "the blink team blinked at tinyLID, tinylid and unblink, not blink_2";
    let edit = post_edit_deterministic(raw, &names, &options);
    assert_eq!(
        edit.edited_text,
        "The Blink Team blinked at TinyLID, TinyLID and unblink, not blink_2"
    );
    assert_eq!(edit.glossary_hits, ["Blink Team", "TinyLID"]);
    names.reverse();
    assert_eq!(post_edit_deterministic(raw, &names, &options), edit);
}

#[test]
fn cleanup_switches_can_leave_a_transcript_alone() {
    let raw = "\tuh hi hi  oneiron !\n";
    let options = PostEditOptions {
        remove_fillers: false,
        normalize_glossary: false,
        clean_punctuation: false,
        ..Default::default()
    };
    let edit = post_edit_deterministic(raw, &["Oneiron".into()], &options);
    assert_eq!(edit.edited_text, raw);
    assert!(edit.glossary_hits.is_empty());
    assert_eq!(edit.fillers_removed, 0);
}

proptest! {
    #[test]
    fn an_outside_route_by_default_never_receives_a_prompt(s in any::<String>()) {
        let raw = format!("\t um oneiron {s}\r\n");
        let names = ["Oneiron".into()];
        let options = PostEditOptions::default();
        let mut calls = 0;
        let edit = post_edit_with_local_lm(
            &raw,
            &names,
            &options,
            PostEditRoute::OutsideCloud,
            LocalLmPolicy::default(),
            |_| {
                calls += 1;
                Some("outside".into())
            },
        );
        prop_assert_eq!(calls, 0);
        prop_assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
        prop_assert_eq!(edit.changed, edit.edited_text != raw);
        prop_assert!(!edit.used_local_lm);
        let mut expected = post_edit_deterministic(&raw, &names, &options);
        expected.fallback_reason = Some(PostEditFallback::OutsideRouteRefused);
        prop_assert_eq!(edit, expected);
    }
}

#[test]
fn the_prompt_limits_are_bytes_and_term_count_and_precede_invocation() {
    let options = PostEditOptions {
        max_input_bytes: 4,
        max_glossary_terms: 1,
        ..Default::default()
    };
    assert!(build_local_post_edit_prompt("éé", &["Name".into()], &options).is_ok());
    assert!(build_local_post_edit_prompt("a", &["A".into(), "B".into()], &options).is_err());
    assert!(build_local_post_edit_prompt("a", &["Oversized".into()], &options).is_err());
    let raw = "éé!";
    let edit = post_edit_with_local_lm(
        raw,
        &[],
        &options,
        PostEditRoute::LocalOnThisMachine,
        LocalLmPolicy::default(),
        |_| panic!("an over-limit transcript reached the model"),
    );
    assert_eq!(edit.fallback_reason, Some(PostEditFallback::PromptTooLarge));
    assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
    assert!(!edit.used_local_lm);
}

#[test]
fn a_verified_edit_gets_vault_spelling_and_spacing_but_undo_is_the_original() {
    let raw = "\t um, tiny lid are ready for café\r\n";
    let edit = post_edit_with_local_lm(
        raw,
        &["TinyLID".into()],
        &PostEditOptions::default(),
        PostEditRoute::LocalOnThisMachine,
        LocalLmPolicy::default(),
        |prompt| {
            assert!(prompt.contains(raw) && prompt.contains("TinyLID"));
            Some("tiny  lid is\t ready for café .".into())
        },
    );
    assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
    assert_eq!(edit.edited_text, "TinyLID is ready for café.");
    assert_eq!(edit.glossary_hits, ["TinyLID"]);
    assert!(edit.changed && edit.used_local_lm);
    assert_eq!(edit.fallback_reason, None);
}

#[test]
fn only_explicit_opt_in_permits_an_outside_attempt() {
    let raw = "No change.";
    let edit = post_edit_with_local_lm(
        raw,
        &[],
        &PostEditOptions::default(),
        PostEditRoute::OutsideCloud,
        LocalLmPolicy {
            allow_outside: true,
        },
        |_| Some(raw.to_owned()),
    );
    assert!(edit.used_local_lm && !edit.changed);
    assert_eq!(edit.raw_text, raw);
    assert_eq!(edit.fallback_reason, None);
}

#[test]
fn every_failed_attempt_keeps_undo_and_reports_why_it_used_deterministic_cleanup() {
    use PostEditFallback::*;
    let raw = " um, please send the café notes to oneiron before lunch today\n";
    let options = PostEditOptions::default();
    let names = ["Oneiron".into()];
    let expansion = "é".repeat(150);
    for (reply, reason) in [
        (None, ModelUnavailable),
        (Some(" \n\t"), EmptyReply),
        (Some(" Sure, here you go"), MetaChatterRejected),
        (Some("Here is the cleaned transcript:"), MetaChatterRejected),
        (Some("I cannot help"), MetaChatterRejected),
        (Some("AS AN AI ..."), MetaChatterRejected),
        (Some("```text\nnotes\n```"), MetaChatterRejected),
        (Some(expansion.as_str()), HallucinatedExpansion),
        (Some("Send notes"), TruncatedReply),
        (
            Some("Send the café notes to /tmp before lunch today"),
            ProtectedSpanChanged,
        ),
    ] {
        let edit = post_edit_with_local_lm(
            raw,
            &names,
            &options,
            PostEditRoute::LocalOnThisMachine,
            LocalLmPolicy::default(),
            |_| reply.map(String::from),
        );
        assert_eq!(edit.fallback_reason, Some(reason));
        assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
        assert!(!edit.used_local_lm);
        assert_eq!(
            edit.edited_text,
            "Please send the café notes to Oneiron before lunch today\n"
        );
    }
}

#[test]
fn reply_limits_count_characters_not_bytes_and_discount_filler_words() {
    let raw = "um um um uh uh uh erm ah um uh uh ah café now";
    let reply = "Café now";
    assert_eq!(
        verify_local_post_edit_reply(raw, reply).as_deref(),
        Ok(reply)
    );
    let edge = "é".repeat(61);
    assert!(verify_local_post_edit_reply(&"a".repeat(20), &edge).is_ok());
    assert_eq!(
        verify_local_post_edit_reply(&"é".repeat(20), &(edge + "!")),
        Err(PostEditFallback::HallucinatedExpansion)
    );
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.3.0 7da77f39aafdffcc98a20550042cef19142d90ed0479b97d598f41f8f01e4689");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
