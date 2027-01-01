//! The pack's own tests of its declaration and of the pure parts that have no module of their own.

use crate::forms::SkillState as S;
use crate::forms::{FilePart, Origin};
use crate::life::{LIFE, Move, born, is_optimizer_target, loads, next, restored};
use crate::skill_file::{FileRole, SkillFileFault, read_skill_file};
use crate::*;
use core_pack::validate;
use core_pack_api::{CompiledBody, Declaration};

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    assert_eq!(body().pin(), d.pin());
    assert_eq!(Declaration::decode(&d.encode()), Ok(d.canonical()));
    // Every key that lets text or code from outside, or text of the identity tier, land with no person's word is risky.
    let risky: Vec<_> = d.keys.iter().filter(|key| !key.set_by.is_normal()).map(|key| key.name.clone()).collect();
    assert_eq!(
        risky,
        [
            keys::ASK_ON_MORE_NEEDS,
            keys::PROTECTED_AGENT_ADMIT,
            keys::FIT_KIND,
            keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS,
            keys::FIT_ADVISORY_ASK,
        ]
    );
    // Nobody set anything: no admit is held or refused by a switch, and the analysis is kept whole.
    let default = |name| {
        d.keys
            .iter()
            .find(|key| key.name == name)
            .map(|key| key.default.clone())
    };
    use core_pack_api::decls::setting::Value;
    assert_eq!(default(keys::ASK_ON_MORE_NEEDS), Some(Value::Bool(false)));
    assert_eq!(
        default(keys::PROTECTED_AGENT_ADMIT),
        Some(Value::Bool(true))
    );
    assert_eq!(default(keys::FIT_ADVISORY_ASK), Some(Value::Bool(false)));
    assert_eq!(default(keys::FIT_ANALYSIS_BYTES), Some(Value::Absent));
}

#[test]
fn the_life_has_one_state_in_use_per_move_and_no_move_from_a_closed_state() {
    assert_eq!(next(S::Candidate, Move::Admit), Some(S::InUse));
    assert_eq!(next(S::InUse, Move::Replace), Some(S::Replaced));
    assert_eq!(next(S::InUse, Move::Revert), Some(S::Candidate));
    assert_eq!(next(S::Replaced, Move::ComeBack), Some(S::InUse));
    for closed in [S::Archived, S::Rejected, S::Stale, S::Replaced] {
        assert_eq!(next(closed, Move::Admit), None, "{closed:?} is not admitted");
    }
    assert!(LIFE.iter().all(|(from, _, to)| from != to));
    assert_eq!(restored(S::Archived, Some(S::InUse), false), Some(S::InUse));
    assert_eq!(restored(S::Archived, Some(S::InUse), true), Some(S::Candidate));
    assert_eq!(restored(S::Rejected, Some(S::Candidate), false), Some(S::Candidate));
    assert_eq!(restored(S::InUse, None, false), None);
    assert_eq!((born(true, true), born(false, true), born(true, false)), (S::InUse, S::Candidate, S::Candidate));
    assert!(loads(S::InUse, false) && loads(S::Replaced, true) && !loads(S::Replaced, false) && !loads(S::Stale, true));
}

const TRIAGE: &str = "---\nname: triage-inbox\ndescription: Sorts new mail into three piles.\nversion: 1.0.0\nallowed-tools: [\"mail.message.list\"]\n---\n# Triage\nRead the newest ten.\n";

#[test]
fn up1_skills_a_call_has_one_target_and_a_verb_must_be_a_name() {
    for fields in [
        "  reference: run.js\n  verb: tally.count_notes",
        "  verb: tally..count_notes",
    ] {
        let call = format!("role: callable\ncall:\n{fields}\n  arguments: {{}}\n  returns: number");
        let file = TRIAGE.replace("version: 1.0.0", &call);
        assert!(read_skill_file(&file).is_err(), "{fields}");
    }
}

#[test]
fn up7_fork_and_archive_forms_decode_legacy_bytes_and_new_tail_fields() {
    use crate::forms::{ForkArgs, VersionArgs};
    use proofs_host::decode;
    use proofs_host::models::{encode, id};

    let parent = id("first");
    let mut fork = ForkArgs {
        parent,
        name: "sort".into(),
        version: "1".into(),
        file: None,
        files: None,
        also: None,
    };
    let first_four = (parent, "sort", "1", None::<String>);
    let old = encode(&first_four);
    assert_eq!(decode::<ForkArgs>(&old), fork);
    assert_eq!(encode(&fork), old);

    fork.files = Some(vec![FilePart {
        path: "rules.txt".into(),
        bytes: b"urgent first".to_vec(),
    }]);
    let with_files = encode(&(&first_four, &fork.files));
    assert_eq!(decode::<ForkArgs>(&with_files), fork);
    assert_eq!(encode(&fork), with_files);

    fork.also = Some(id("second"));
    for files in [fork.files.take(), None] {
        fork.files = files;
        let both = encode(&(&first_four, &fork.files, fork.also));
        assert_eq!(encode(&fork), both);
        assert_eq!(decode::<ForkArgs>(&both), fork);
    }

    let mut archive = VersionArgs {
        skill: parent,
        replaced_by: None,
    };
    let old = encode(&(parent,));
    assert_eq!(decode::<VersionArgs>(&old), archive);
    assert_eq!(encode(&archive), old);
    archive.replaced_by = Some("sort".into());
    let named = encode(&(parent, Some("sort")));
    assert_eq!(encode(&archive), named);
    assert_eq!(decode::<VersionArgs>(&named), archive);
}

proptest::proptest! {
    #[test]
    fn skills_save_args_without_trailing_written_from_decodes_empty(
        shipped in proptest::bool::ANY,
        keys in proptest::collection::vec(proptest::collection::vec(0u8..=255, 1..160), 1..5),
    ) {
        use crate::forms::SaveArgs;
        use core_pack_api::rows::memory::TABLE_RECORD;
        use core_pack_api::rows::store::RowKey;

        let mut args = SaveArgs {
            file: TRIAGE.to_owned(),
            protected: true,
            shipped_by: shipped.then_some(PACK),
            ..SaveArgs::default()
        };
        let old = (&args.file, &args.files, args.protected, &args.shipped_by);
        let bytes = postcard::to_allocvec(&old).unwrap();
        let json = serde_json::json!({
            "file": args.file, "files": args.files,
            "protected": args.protected, "shipped_by": args.shipped_by,
        });
        assert_eq!(postcard::from_bytes::<SaveArgs>(&bytes).unwrap(), args);
        assert_eq!(serde_json::from_value::<SaveArgs>(json).unwrap(), args);

        args.written_from = keys.into_iter().map(|key| RowKey::new(TABLE_RECORD, key)).collect();
        let bytes = postcard::to_allocvec(&args).unwrap();
        let json = serde_json::to_vec(&args).unwrap();
        assert_eq!(postcard::from_bytes::<SaveArgs>(&bytes).unwrap(), args);
        assert_eq!(serde_json::from_slice::<SaveArgs>(&json).unwrap(), args);
        assert!(postcard::from_bytes::<SaveArgs>(&bytes[..bytes.len() - 1]).is_err());
    }
}

#[test]
fn a_skill_file_reads_its_fields_and_refuses_what_it_does_not_know() {
    let file = read_skill_file(TRIAGE).expect("the example file reads");
    assert_eq!((file.name.as_str(), file.version.as_deref(), file.role), ("triage-inbox", Some("1.0.0"), FileRole::Knowledge));
    assert!(file.needs.allowed_tools.contains("mail.message.list"));
    assert_eq!(read_skill_file("# no frontmatter\n"), Err(SkillFileFault("SKILL.md needs frontmatter")));
    assert_eq!(read_skill_file(&TRIAGE.replace("version: 1.0.0", "admitted: true")), Err(SkillFileFault("unsupported frontmatter field; normalize before import")));
    assert_eq!(read_skill_file(&TRIAGE.replace("version: 1.0.0", "name: other")), Err(SkillFileFault("duplicate frontmatter field")));
    let callable = "---\nname: add\ndescription: Adds two numbers.\nrole: callable\ncall:\n  reference: run.js\n  arguments: {\"type\":\"object\"}\n  returns: {\"type\":\"number\"}\n---\nCall it with a and b.\n";
    let call = read_skill_file(callable).expect("a callable reads").call.expect("its call");
    assert_eq!(call.reference, "run.js");
    assert_eq!(read_skill_file(&callable.replace("role: callable\n", "")), Err(SkillFileFault("a callable names its call, and only a callable does")));
}

#[test]
fn a_persons_restore_brings_a_stale_version_back_while_its_source_is_gone_and_one_more_lost_source_makes_it_stale_again() {
    use crate::life::{restores_stale, stale_by_sources};
    assert!(stale_by_sources(1, 0), "a gone source makes a version stale");
    assert!(restores_stale(true, true), "a person's restore undoes skills.mark_stale, also while the source is gone");
    assert!(!restores_stale(false, true), "any other caller's restore waits while a source is gone");
    assert!(restores_stale(false, false));
    assert!(!stale_by_sources(1, 1), "the loss a person accepted no longer makes it stale");
    assert!(stale_by_sources(2, 1), "one more lost source is a fresh episode");
    assert_eq!(restored(S::Stale, Some(S::InUse), false), Some(S::InUse), "it comes back to the state it had");
    let d = declaration();
    let mark_stale = d.verbs.iter().find(|declared| declared.name == verbs::MARK_STALE).expect("declared");
    assert!(matches!(&mark_stale.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::ByVerb { verb }, .. } if verb == &verbs::RESTORE), "{:?}", mark_stale.access);
}

/// The old `skill_optimize/mod.rs`, lines 64 to 91: exclusion is structural and fails closed.
#[test]
fn a_protected_skill_is_not_a_target_and_a_missing_mark_is_never_read_as_standard() {
    let hub = Origin::FromHub { hub_ref: "hub.example/skills/triage".into() };
    for origin in [Origin::Written, Origin::FromTalk, hub.clone(), Origin::Shipped { pack: PACK }] {
        assert!(!is_optimizer_target(Some(true), &origin), "marked protected: never a target ({origin:?})");
        assert!(is_optimizer_target(Some(false), &origin), "marked standard: eligible ({origin:?})");
    }
    assert!(is_optimizer_target(None, &Origin::FromTalk) && is_optimizer_target(None, &hub), "unmarked, born by an ordinary road: standard by its birth");
    assert!(!is_optimizer_target(None, &Origin::Written) && !is_optimizer_target(None, &Origin::Shipped { pack: PACK }), "unmarked, and its birth cannot say: it waits for a person's mark");
}

#[test]
fn the_hash_of_one_file_is_the_hash_the_core_pins_a_declared_file_by_and_a_changed_byte_moves_it() {
    let pinned = core_pack_api::FileDecl::of("skills/triage-inbox/SKILL.md", TRIAGE.as_bytes()).hash;
    let hex = core_pack_api::base::hex::encode(&pinned.0);
    assert_eq!(content_hash(TRIAGE, &[]), hex);
    assert_ne!(content_hash(&TRIAGE.replace("ten", "two"), &[]), hex);
    let part = |path: &str, bytes: &[u8]| FilePart { path: path.into(), bytes: bytes.to_vec() };
    let (a, b) = (part("a.txt", b"one"), part("b.txt", b"two"));
    assert_eq!(content_hash(TRIAGE, &[a.clone(), b.clone()]), content_hash(TRIAGE, &[b.clone(), a.clone()]), "the order handed in decides nothing");
    assert_ne!(content_hash(TRIAGE, &[a.clone()]), content_hash(TRIAGE, &[part("a.txt", b"onf")]));
    assert_ne!(content_hash(TRIAGE, &[a]), content_hash(TRIAGE, &[part("c.txt", b"one")]), "a file's path is part of the tree");
}


// A held admit can combine several checks. Observe this hook alone over real saved versions.
mod hook_bench {
    use crate::forms::{SaveArgs, Saved, SkillState, VersionArgs};
    use crate::{HOOK_ASK_ON_MORE_NEEDS, body, declaration, keys, verbs};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::{CompiledBody, HookOutcome, HookPoint, OutcomeKind, Phase, check_outcomes};
    use proofs_host::{
        Build, Vault,
        models::{Rows, call_of_a_person, id},
        openings::plain,
    };

    #[test]
    fn the_hook_before_an_admit_asks_only_for_a_candidate_that_names_more_needs_and_only_while_the_setting_is_on()
     {
        let place = Place::whole_world(id("workshop"));
        let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
        v.install(&declaration());
        v.never_ask_for_reversible_work();
        let agent = v.let_in_agent("Writer", Some(place));
        let mut save = |name, version, tools: &[&str], state| {
            let tools = serde_json::to_string(tools).unwrap();
            let file = format!(
                "---\nname: {name}\ndescription: Sort mail.\nversion: {version}\nallowed-tools: {tools}\n---\nSort.\n"
            );
            let who = (state == SkillState::Candidate).then_some(agent.key);
            let args = SaveArgs {
                file,
                ..Default::default()
            };
            let saved: Saved = v.done_by(who, verbs::SAVE, &args, place);
            assert_eq!(saved.state, state);
            saved.skill
        };
        use SkillState::{Candidate, InUse};
        let read = ["mail.message.list"];
        save("triage-inbox", 1, &read, InUse);
        let same = save("triage-inbox", 2, &read, Candidate);
        let wider = save(
            "triage-inbox",
            3,
            &["mail.message.list", "mail.message.send"],
            Candidate,
        );
        let first = save("sort-piles", 1, &read, Candidate);
        let empty = save("plain-advice", 1, &[], Candidate);
        let at = v.now();
        let rows = Rows(v.stored_rows().into_iter().collect());
        let hook = declaration()
            .hooks
            .into_iter()
            .find(|h| h.name == HOOK_ASK_ON_MORE_NEEDS)
            .unwrap();
        use OutcomeKind::{Ask, Continue};
        for (skill, setting, expected) in [
            (same, Some(true), Continue),
            (wider, Some(true), Ask),
            (first, Some(true), Ask),
            (empty, Some(true), Continue),
            (wider, Some(false), Continue),
            (wider, None, Continue),
            (id("no such version"), Some(true), Continue),
        ] {
            let settings = setting
                .map(|on| (keys::ASK_ON_MORE_NEEDS, Value::Bool(on)))
                .into_iter()
                .collect();
            let cx = call_of_a_person(place, at, settings);
            let args = plain(&VersionArgs {
                skill,
                replaced_by: None,
            })
            .encode();
            let point = HookPoint {
                verb: verbs::ADMIT,
                phase: Phase::Before,
                args,
                result: None,
            };
            let outcomes = body().hook(&hook.name, &cx, &rows, &point).unwrap();
            check_outcomes(&hook, &outcomes).unwrap();
            assert_eq!(outcomes.len(), 1);
            assert_eq!(outcomes[0].kind(), expected);
            if let HookOutcome::Ask { question } = &outcomes[0] {
                assert!(question.contains("skills.admit.ask_on_more_needs"));
                assert!(!question.contains("mail.message.send") && !question.contains("triage"));
            }
        }
    }
}

/// Fail-closed secret scanning: when `core.first_secret_pattern` errors, `scan_born` returns a failing
/// `StaticScan` that yields `FitOutcome::NoFit` (never `Clean`), even if a standing hub scan said `Clean`.
#[test]
fn scan_born_fails_closed_when_secret_detector_errors() {
    use crate::fit_rule::{
        FitInput, FitKind, FitOutcome, ScanGovernance, ScanRisk, ScanVerdict, StaticScan,
        fit_package,
    };
    use crate::needs::CapabilitySurface;
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, id};

    let skills = body();
    let place = core_pack_api::rows::scope::Place::whole_world(id("workshop"));
    let cx = call_of_a_person(place, 0, Default::default());
    let worker = BodyAlone::new(&skills, cx, Rows::default(), []);
    let fake_clean = Some(StaticScan {
        verdict: ScanVerdict::Clean,
        risk: ScanRisk::None,
        governance: ScanGovernance::Recommended,
    });
    let scan = crate::body::scan_born(&worker, TRIAGE, &[], fake_clean);
    assert_ne!(scan.verdict, ScanVerdict::Clean);
    assert!(scan.risk >= ScanRisk::High);
    let decision = fit_package(&FitInput {
        kind: FitKind::RuleFit,
        file_paths: &[],
        surface: &CapabilitySurface::default(),
        scan: &scan,
        caller_holds: &|_| true,
        advisory_ids: &[],
        advisory_ask: false,
        analysis_bytes: 512,
        hold_code: false,
    });
    assert_eq!(decision.outcome, FitOutcome::NoFit);
}

#[test]
fn shipped_take_by_a_person_stays_a_candidate_without_local_intent() {
    use crate::forms::{Fetched, GetArgs, Got, HubTrust, SaveArgs, Saved, Taken, names};
    use core_pack_api::decls::checkin::classes;
    use core_pack_api::rows::scope::Place;
    use core_pack_api::{Undo, VerbDecl};
    use proofs_host::models::id;
    use proofs_host::openings::overlaid;
    use proofs_host::{Build, Vault, refused};

    // Exercise the filler with a human writer, without relying on a nested call
    // to prevent admission. The real entry is core-only.
    const DIRECT: Name = Name::new("skills.direct_take");
    let mut decl = declaration();
    decl.verbs.push(VerbDecl::write(
        DIRECT,
        names::FETCHED,
        names::TAKEN,
        classes::REVERSIBLE_WORK,
        Undo::ByVerb {
            verb: verbs::ARCHIVE,
        },
        &[EFFECT_SKILL_ROWS],
    ));
    let direct = overlaid(&decl, body(), |body, verb, cx, view, input, core| {
        (*verb == DIRECT).then(|| body.call(&verbs::TAKE_FETCHED, cx, view, input, core))
    });
    let mut vault = Vault::open(Build::default().with_pack(decl.clone(), direct));
    vault.install(&decl);
    let place = Place::whole_world(id("home"));
    let skill = "---\nname: triage\ndescription: Sort mail.\n---\nSort by date.\n";
    let local = SaveArgs {
        file: skill.replace("name: triage", "name: triage\nintent: Local mail only."),
        ..SaveArgs::default()
    };
    let saved: Saved = vault.owner(verbs::SAVE, &local, place);
    assert_eq!(saved.state, S::InUse);
    let fetched = |text: &str| Fetched {
        kind: kinds::SKILL,
        bytes: text.as_bytes().to_vec(),
        files: vec![],
        content_hash: content_hash(text, &[]),
        hub_ref: "shipped:demo-pack/triage".into(),
        trust: HubTrust::Untrusted,
        scan: None,
        advisory_ids: vec![],
        expected: None,
    };
    let duplicate = vault.owner_answer(DIRECT, &fetched(&local.file), place);
    assert_eq!(refused(duplicate).word, words::VERSION_KEPT);
    let taken: Taken = vault.owner(DIRECT, &fetched(skill), place);
    assert_eq!(taken.state, receipt_words::CANDIDATE);
    let get = GetArgs {
        skill: taken.version,
        text: true,
    };
    let got: Got = vault.owner(verbs::GET, &get, place);
    assert_eq!(got.seen.state, S::Candidate);
    assert_eq!(
        got.seen.origin,
        Origin::Shipped {
            pack: Name::new("demo-pack")
        }
    );
    assert_eq!((got.intent, got.continues), (None, None));

    // The prefix alone changes neither the origin nor the normal admission rule.
    for (name, reference) in [
        ("sort", "shipped:bad pack/sort"),
        ("send", "shipped:demo-pack/mail/send"),
    ] {
        let package = Fetched {
            hub_ref: reference.into(),
            ..fetched(&skill.replace("triage", name))
        };
        let taken: Taken = vault.owner(DIRECT, &package, place);
        let args = GetArgs {
            skill: taken.version,
            text: false,
        };
        let got: Got = vault.owner(verbs::GET, &args, place);
        assert_eq!(got.seen.state, S::InUse);
        assert_eq!(
            got.seen.origin,
            Origin::FromHub {
                hub_ref: package.hub_ref
            }
        );
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.11.0 e1a80f3d2db361d1ccd7eaeaac095cbef62866a673dcef27816d95105fb1b4d5");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
