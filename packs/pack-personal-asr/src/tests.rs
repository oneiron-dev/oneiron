use crate::rows::{self, Numbers};
use crate::scoring::{self, NotBetter, Pair};
use crate::{
    LocalLmPolicy, PostEditFallback, PostEditOptions, PostEditResult, PostEditRoute::*,
    build_local_post_edit_prompt, declaration, keys, other, post_edit_deterministic, post_edit_with_local_lm,
    verbs, verify_local_post_edit_reply,
};
use core_pack_api::decls::setting::SetBy;
use proofs_host::models::id;
use proptest::prelude::*;

#[test]
fn the_declaration_limits_retention_and_teacher_access() {
    let d = declaration();
    assert_eq!(core_pack::validate::validate(&d), Ok(()));
    let mut names = core_pack_api::FormNames::default();
    crate::forms(&mut names);
    names.against(&d).unwrap();
    assert!(d.kinds.iter().all(|k| k.goes_with == [other::PERSON]));
    let risky = d.keys.iter().filter(|k| k.set_by == SetBy::Risky);
    assert!(
        risky
            .map(|k| &k.name)
            .eq([&keys::TEACHER_OUTSIDE, &keys::RUNTIME_FILLED_BY])
    );
    let serve = d.verbs.iter().find(|v| v.name == verbs::SLOT_SERVE).unwrap();
    assert!(serve.answer_not_kept && serve.fills.is_some());
    let member = &d.words.role_presets[0].powers;
    for power in [
        verbs::LABEL_OWED,
        verbs::TUNE_DUE,
        verbs::RUN_SETTLE,
        verbs::SLOT_SERVE,
        verbs::SLOT_DESCRIBE,
    ] {
        assert!(!member.contains(&power), "{power}");
    }
    let key = |name| d.keys.iter().find(|k| k.name == name).unwrap();
    assert_eq!(key(keys::BASE).default.as_text(), Some(""));
    assert_ne!(key(keys::RETAIN_AUDIO).default.as_bool(), Some(true));
    let undo_of = |verb| d.verbs.iter().find(|v| v.name == verb).map(|v| v.access.clone());
    assert!(
        matches!(undo_of(verbs::CLIP_KEEP), Some(core_pack_api::Access::Write { undo: core_pack_api::Undo::ByVerb { verb }, .. }) if verb == verbs::CLIP_DROP)
    );
    assert!(matches!(
        undo_of(verbs::ADAPTER_PROMOTE),
        Some(core_pack_api::Access::Write {
            undo: core_pack_api::Undo::Unstated,
            ..
        })
    ));
}

#[test]
fn the_word_error_rate_counts_substitutions_insertions_and_deletions() {
    for (from, to, edits) in [
        ("a b c", "a b c", 0),
        ("a b c", "a x c", 1),
        ("a b c", "a c", 1),
        ("a b c", "a b c d", 1),
        ("", "a b", 2),
        ("Termzq Termxv", "termzq termxv", 0),
    ] {
        assert_eq!(scoring::word_edits(from, to), edits, "{from:?} {to:?}");
    }
    for (hypothesis, word_error, vocabulary_recall) in
        [("call cuba now", 3333, 0), ("call termzq now", 0, 10_000)]
    {
        let pair = Pair {
            reference: "call termzq now",
            hypothesis,
        };
        let got = scoring::numbers(&[pair], &["Termzq".to_string()]);
        assert_eq!(
            got,
            Numbers {
                word_error,
                vocabulary_recall,
                clips: 1
            }
        );
    }
    assert_eq!(
        scoring::numbers(&[], &[]),
        Numbers {
            word_error: 0,
            vocabulary_recall: 10_000,
            clips: 0
        }
    );
}

fn utterance() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop::sample::select(vec!["a", "b", "termzq", "termxv", "c"]),
        0..12,
    )
    .prop_map(|w| w.join(" "))
}

fn numbers() -> impl Strategy<Value = Numbers> {
    (0u32..10_001, 0u32..10_001).prop_map(|(word_error, vocabulary_recall)| Numbers {
        word_error,
        vocabulary_recall,
        clips: 5,
    })
}

proptest! {
    #[test]
    fn the_edit_distance_is_symmetric_and_bounded(r in utterance(), h in utterance()) {
        let (rl, hl) = (r.split_whitespace().count() as u64, h.split_whitespace().count() as u64);
        let d = scoring::word_edits(&r, &h);
        prop_assert_eq!(d, scoring::word_edits(&h, &r));
        prop_assert!(d <= rl.max(hl) && d >= rl.abs_diff(hl));
        prop_assert_eq!(scoring::word_edits(&r, &r), 0);
    }

    #[test]
    fn a_candidate_is_promoted_exactly_when_no_number_is_worse_and_one_is_better(c in numbers(), f in numbers()) {
        use std::cmp::Ordering::*;
        let compare = |new: &Numbers, old: &Numbers| {
            let errors = new.word_error.cmp(&old.word_error);
            let recall = new.vocabulary_recall.cmp(&old.vocabulary_recall);
            match (errors, recall) {
                (Greater, _) => Err(NotBetter::WordErrorWorse),
                (_, Less) => Err(NotBetter::RecallWorse),
                (Equal, Equal) => Err(NotBetter::NeitherBetter),
                _ => Ok(()),
            }
        };
        let empty = Numbers::default();
        prop_assert_eq!(scoring::verdict(&empty, &empty), Err(NotBetter::NoNumbers));
        for old in [f, c, Numbers { word_error:c.word_error,..f }, Numbers {vocabulary_recall:c.vocabulary_recall,..f}] {
            prop_assert_eq!(scoring::verdict(&c, &old), compare(&c, &old));
            for (clips, reason) in [(0, NotBetter::NoNumbers), (4, NotBetter::OtherClips)] {
                prop_assert_eq!(scoring::verdict(&Numbers {clips,..c}, &old), Err(reason));
            }
        }
    }

    #[test]
    fn person_keys_keep_both_ids(n: u8, m: u8) {
        let person=id(&n.to_string());
        let clip=id(&m.to_string());
        for key in [rows::clip_key(person, clip), rows::label_key(person, clip),
                    rows::adapter_key(person, clip), rows::run_key(person, clip)] {
            prop_assert_eq!(rows::person_of(&key.key), Some(person));
            prop_assert_eq!(&key.key[..33], &person.to_stored());
            prop_assert_eq!(key.key[33], b'/');
            prop_assert!(key.key.ends_with(&clip.to_stored()));
        }
    }

    #[test]
    fn outside_is_opt_in_and_cleanup_can_be_disabled(s in any::<String>()) {
        let raw = format!("\t um uh hi hi  oneiron {s} !\r\n");
        let names = ["Oneiron".into()];
        let normal = PostEditOptions::default();
        let edit = post_edit_with_local_lm(&raw, &names, &normal, OutsideCloud, LocalLmPolicy::default(),
            |_| panic!("outside model called without consent"));
        prop_assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
        prop_assert_eq!(edit.changed, edit.edited_text != raw);
        prop_assert!(!edit.used_local_lm);
        let mut expected = post_edit_deterministic(&raw, &names, &normal);
        expected.fallback_reason = Some(PostEditFallback::OutsideRouteRefused);
        prop_assert_eq!(edit, expected);
        let off = PostEditOptions {
            remove_fillers:false, normalize_glossary:false, clean_punctuation:false, ..normal
        };
        let edit = post_edit_deterministic(&raw, &names, &off);
        prop_assert_eq!(&edit.raw_text, &raw);
        prop_assert_eq!(&edit.edited_text, &raw);
        prop_assert!(edit.glossary_hits.is_empty() && !edit.changed && !edit.used_local_lm);
        prop_assert_eq!(edit.fillers_removed, 0);
    }
}

#[test]
fn the_first_split_version_has_one_dev_and_one_held_out_id_per_ten() {
    use crate::rows::Split::*;
    use core_pack_api::base::fingerprint::Id;
    assert_eq!(rows::SPLITS_VERSION, 1);
    let cycle = [
        HeldOut, Dev, Train, Train, Train, Train, Train, Train, Train, Train,
    ];
    let mut bytes = id("a clip").to_stored();
    for (first, split) in (0..=u8::MAX).zip(cycle.into_iter().cycle()) {
        bytes[1] = first;
        let clip = Id::from_stored(&bytes).unwrap();
        assert_eq!(rows::split_of(&clip), split, "{first}");
    }
}

fn local(raw: &str, names: &[String], reply: Option<&str>) -> PostEditResult {
    let mut calls = 0;
    let edit = post_edit_with_local_lm(
        raw,
        names,
        &PostEditOptions::default(),
        LocalOnThisMachine,
        LocalLmPolicy::default(),
        |prompt| {
            calls += 1;
            assert!(prompt.contains(raw) && names.iter().all(|term| prompt.contains(term)));
            reply.map(str::to_owned)
        },
    );
    assert_eq!(calls, 1);
    assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
    assert_eq!(edit.changed, edit.edited_text != raw);
    edit
}

#[test]
fn hesitation_cleanup_keeps_punctuation_compounds_and_code() {
    let options = PostEditOptions::default();
    for (raw, expected, removed) in [
        ("um the the uh Blink build", "Blink build", 4),
        (
            "erm, take the THE umbrella, UHM, go go ahead ah with `uh_var`",
            "Take the umbrella, go ahead with `uh_var`",
            5,
        ),
        ("Uh-huh, that works", "Uh-huh, that works", 0),
        ("uh-oh", "Uh-oh", 0),
        ("uh-uh", "Uh-uh", 0),
        ("say well-uh and well‑um", "Say well-uh and well‑um", 0),
        ("Okay. Um. Let's go.", "Okay. Let's go.", 1),
        ("Um. Hello there.", "Hello there.", 1),
        ("I went, um. Then left.", "I went. Then left.", 1),
        ("Uh... Erm? Ah! Um, yes.", "Yes.", 4),
        (
            "Sales rose 50% um. Then they fell.",
            "Sales rose 50%. Then they fell.",
            1,
        ),
        ("Did you run `cargo test` um?", "Did you run `cargo test`?", 1),
        ("Did you run `cargo test`, um?", "Did you run `cargo test`?", 1),
        ("Check (draft) uh! Next step.", "Check (draft)! Next step.", 1),
        (
            "See src/post_edit.rs, um. Done.",
            "See src/post_edit.rs. Done.",
            1,
        ),
        ("Um? Start now.", "Start now.", 1),
        (
            "Use `foo bar` uh, then run `.env` check.",
            "Use `foo bar` then run `.env` check.",
            1,
        ),
        ("See https://example.org/um, uh", "See https://example.org/um", 1),
        ("Note: um? try again.", "Note: try again.", 1),
        ("Check `uh  oh`, um the the uh! next.", "Check `uh  oh`! Next.", 4),
        ("open the .env file", "Open the .env file", 0),
        ("about .5 percent", "About .5 percent", 0),
        ("see ._cache", "See ._cache", 0),
        ("hello .", "Hello.", 0),
        ("ask Mark mark the file", "Ask Mark mark the file", 0),
        ("the THE", "The", 1),
        ("I know that that works.", "I know that that works.", 0),
        ("He had had enough.", "He had had enough.", 0),
        ("uh-huh, um, okay", "Uh-huh, okay", 1),
        ("foo-bar and uh-huh", "foo-bar and uh-huh", 0),
        (
            "  hello\t there , friends  ! how  are you ?\n\nmy_var  : ok ; done .\nfoo.rs",
            "Hello there, friends! How are you?\n\nmy_var: ok; done.\nfoo.rs",
            0,
        ),
    ] {
        let edit = post_edit_deterministic(raw, &[], &options);
        assert_eq!(
            (edit.edited_text.as_str(), edit.fillers_removed),
            (expected, removed),
            "{raw}"
        );
        assert_eq!(edit.raw_text, raw);
        assert_eq!(edit.changed, raw != expected);
        assert!(!edit.used_local_lm && edit.fallback_reason.is_none());
    }
}

#[test]
fn verified_replies_keep_hesitations_and_literal_boundaries() {
    for (reply, expected) in [
        ("He had had enough.", "He had had enough."),
        ("Uh-huh, that works.", "Uh-huh, that works."),
        ("open the .env file", "open the .env file"),
        ("um, go go  to oneiron .", "um, go go to Oneiron."),
    ] {
        let edit = local(&format!("um {reply}"), &["Oneiron".into()], Some(reply));
        assert!(edit.used_local_lm);
        assert_eq!(edit.edited_text, expected);
        assert_eq!(edit.fillers_removed, 0);
    }
    for (raw, expected) in [
        ("The `Token`s are ready.", "The `Token`s are ready."),
        ("pre`x` value", "Pre`x` value"),
        ("`x`um foo", "`x` foo"),
        ("foo um`x`", "Foo `x`"),
        ("`cargo test` um?", "`cargo test`?"),
        ("50% um.", "50%."),
    ] {
        assert_eq!(
            post_edit_deterministic(raw, &[], &PostEditOptions::default()).edited_text,
            expected
        );
        let edit = local(raw, &[], Some(raw));
        assert!(edit.used_local_lm);
        assert_eq!(edit.edited_text, raw);
    }
    let raw = "\t um, tiny lid are ready for café\r\n";
    let edit = local(raw, &["TinyLID".into()], Some("tiny  lid is\t ready for café ."));
    assert_eq!(edit.edited_text, "TinyLID is ready for café.");
    assert_eq!(edit.glossary_hits, ["TinyLID"]);
    assert!(edit.changed && edit.used_local_lm);
    assert_eq!(edit.fallback_reason, None);
}

#[test]
fn glossary_matches_inside_and_across_compounds_on_both_routes() {
    let options = PostEditOptions::default();
    let check = |raw: &str, reply: &str, term: &str, expected: &str| {
        let names = [term.to_owned()];
        let edit = post_edit_deterministic(raw, &names, &options);
        let local = local(raw, &names, Some(reply));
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
    assert_eq!(edit.edited_text, "TinyLID and Oneiron with Hegel and Anneal");
    assert_eq!(edit.glossary_hits, ["Anneal", "Hegel", "Oneiron", "TinyLID"]);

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
        LocalOnThisMachine,
        LocalLmPolicy::default(),
        |_| panic!("an over-limit transcript reached the model"),
    );
    assert_eq!(edit.fallback_reason, Some(PostEditFallback::PromptTooLarge));
    assert_eq!(edit.raw_text.as_bytes(), raw.as_bytes());
    assert!(!edit.used_local_lm);
}

#[test]
fn only_explicit_opt_in_permits_an_outside_attempt() {
    let raw = "No change.";
    let edit = post_edit_with_local_lm(
        raw,
        &[],
        &PostEditOptions::default(),
        OutsideCloud,
        LocalLmPolicy { allow_outside: true },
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
        let edit = local(raw, &names, reply);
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
    assert_eq!(verify_local_post_edit_reply(raw, reply).as_deref(), Ok(reply));
    let edge = "é".repeat(61);
    assert!(verify_local_post_edit_reply(&"a".repeat(20), &edge).is_ok());
    assert_eq!(
        verify_local_post_edit_reply(&"é".repeat(20), &(edge + "!")),
        Err(PostEditFallback::HallucinatedExpansion)
    );
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.3.0 7da77f39aafdffcc98a20550042cef19142d90ed0479b97d598f41f8f01e4689",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
