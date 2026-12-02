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
    assert_eq!(risky, [keys::PROTECTED_AGENT_ADMIT, keys::FIT_KIND, keys::FIT_CODE_LANDS_IN_USE, keys::FIT_ADVISORY_ASK]);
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
    let hex: String = pinned.0.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(content_hash(TRIAGE, &[]), hex);
    assert_ne!(content_hash(&TRIAGE.replace("ten", "two"), &[]), hex);
    let part = |path: &str, bytes: &[u8]| FilePart { path: path.into(), bytes: bytes.to_vec() };
    let (a, b) = (part("a.txt", b"one"), part("b.txt", b"two"));
    assert_eq!(content_hash(TRIAGE, &[a.clone(), b.clone()]), content_hash(TRIAGE, &[b.clone(), a.clone()]), "the order handed in decides nothing");
    assert_ne!(content_hash(TRIAGE, &[a.clone()]), content_hash(TRIAGE, &[part("a.txt", b"onf")]));
    assert_ne!(content_hash(TRIAGE, &[a]), content_hash(TRIAGE, &[part("c.txt", b"one")]), "a file's path is part of the tree");
}
