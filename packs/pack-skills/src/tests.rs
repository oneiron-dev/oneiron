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
    assert_eq!(risky, [keys::PROTECTED_AGENT_ADMIT, keys::FIT_KIND, keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, keys::FIT_ADVISORY_ASK]);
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

/// The undo `skills.mark_stale` declares is true (the old lifecycle's documented reversal `Stale -> Active`, the
/// owner's, in `write_envelope/skill_record/lifecycle.rs`; `skill_convert/stale.rs`: a fresh episode replaces the
/// note of the one the owner reversed). The rule alone: no birth writes a source yet, so no verb reaches it.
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
    let hex: String = pinned.0.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(content_hash(TRIAGE, &[]), hex);
    assert_ne!(content_hash(&TRIAGE.replace("ten", "two"), &[]), hex);
    let part = |path: &str, bytes: &[u8]| FilePart { path: path.into(), bytes: bytes.to_vec() };
    let (a, b) = (part("a.txt", b"one"), part("b.txt", b"two"));
    assert_eq!(content_hash(TRIAGE, &[a.clone(), b.clone()]), content_hash(TRIAGE, &[b.clone(), a.clone()]), "the order handed in decides nothing");
    assert_ne!(content_hash(TRIAGE, &[a.clone()]), content_hash(TRIAGE, &[part("a.txt", b"onf")]));
    assert_ne!(content_hash(TRIAGE, &[a]), content_hash(TRIAGE, &[part("c.txt", b"one")]), "a file's path is part of the tree");
}

mod properties {
    use crate::body::content_hash;
    use crate::forms::{FilePart, SkillState};
    use crate::life::{LIFE, Move, loads, next, restored};
    use crate::skill_file::{DESCRIPTION_MAX_BYTES, NAME_MAX_BYTES, capability_list, frontmatter_scalar, read_skill_file};
    use proptest::prelude::*;

    const STATES: [SkillState; 6] = [SkillState::Candidate, SkillState::InUse, SkillState::Replaced, SkillState::Archived, SkillState::Rejected, SkillState::Stale];
    const MOVES: [Move; 8] = [Move::Admit, Move::Replace, Move::Reject, Move::Revert, Move::ComeBack, Move::Archive, Move::MarkStale, Move::Restore];

    proptest! {
        /// Hostile bytes: the reader of a skill file ends on every text, and what it accepts is within its bounds.
        #[test]
        fn the_reader_of_a_skill_file_ends_on_any_text_and_accepts_nothing_past_its_bounds(text in "(---\n)?([a-z-]{0,12}: ?[ -~]{0,40}\n| {2}[a-z]{0,9}: ?[ -~]{0,20}\n|[ -~]{0,30}\n){0,12}(---\n)?[ -~\n]{0,60}") {
            if let Ok(file) = read_skill_file(&text) {
                prop_assert!(!file.name.is_empty() && file.name.len() <= NAME_MAX_BYTES);
                prop_assert!(!file.description.is_empty() && file.description.len() <= DESCRIPTION_MAX_BYTES);
                prop_assert_eq!(file.call.is_some(), file.role == crate::skill_file::FileRole::Callable);
            }
        }

        /// A quoted scalar reads back as what was quoted, and a bare scalar with a YAML sign is refused, not guessed.
        #[test]
        fn a_scalar_reads_back_what_was_quoted_and_a_bare_yaml_sign_is_refused(value in "[ -~]{1,40}") {
            prop_assert_eq!(frontmatter_scalar(&serde_json::to_string(&value).unwrap()), Ok(value.clone()));
            let single = format!("'{}'", value.replace('\'', "''"));
            prop_assert_eq!(frontmatter_scalar(&single), Ok(value.clone()));
            let bare = frontmatter_scalar(&value);
            if !value.starts_with(['"', '\'']) {
                prop_assert_eq!(bare.is_err(), value.chars().any(|c| "&*!{[|>#".contains(c)));
            }
        }

        /// A separator inside parentheses belongs to its entry; unbalanced parentheses are refused.
        #[test]
        fn a_plain_list_of_needs_splits_at_spaces_and_commas_outside_parentheses(entries in proptest::collection::vec("[A-Za-z]{1,6}(\\([a-z :,*]{0,8}\\))?", 1..6)) {
            prop_assert_eq!(capability_list(&entries.join(", ")), Ok(entries.clone()));
            prop_assert_eq!(capability_list(&entries.join(" ")), Ok(entries.clone()));
            let unbalanced = format!("{})", entries.join(" "));
            prop_assert!(capability_list(&unbalanced).is_err());
        }

        /// The life: at most one state follows a state and a move; a version that loads is in use, or replaced
        /// and loaded before; nothing is restored from a state that stands; a restore never lands a second
        /// version of a name in use.
        #[test]
        fn the_life_is_a_function_and_only_a_version_in_use_loads_for_a_new_run(from in 0usize..6, by in 0usize..8, before in proptest::option::of(0usize..6), another in any::<bool>(), loaded in any::<bool>()) {
            let (from, by) = (STATES[from], MOVES[by]);
            prop_assert!(LIFE.iter().filter(|(state, mv, _)| *state == from && *mv == by).count() <= 1);
            if let Some(to) = next(from, by) {
                prop_assert_ne!(to, from);
            }
            prop_assert_eq!(loads(from, false), from == SkillState::InUse);
            prop_assert!(!loads(from, loaded) || matches!(from, SkillState::InUse | SkillState::Replaced));
            match restored(from, before.map(|state| STATES[state]), another) {
                None => prop_assert!(!matches!(from, SkillState::Archived | SkillState::Rejected | SkillState::Stale)),
                Some(to) => prop_assert!(to == SkillState::Candidate || (to == SkillState::InUse && !another)),
            }
        }

        /// One changed byte of any file, and one changed path, move the content hash.
        #[test]
        fn a_changed_byte_or_path_of_any_file_moves_the_hash(text in "[ -~]{1,40}", bytes in proptest::collection::vec(any::<u8>(), 1..24), at in any::<prop::sample::Index>()) {
            let part = |path: &str, bytes: &[u8]| FilePart { path: path.to_owned(), bytes: bytes.to_vec() };
            let mut changed = bytes.clone();
            let at = at.index(changed.len());
            changed[at] ^= 1;
            let whole = content_hash(&text, &[part("a.bin", &bytes)]);
            prop_assert_ne!(&whole, &content_hash(&text, &[part("a.bin", &changed)]));
            prop_assert_ne!(&whole, &content_hash(&text, &[part("b.bin", &bytes)]));
            prop_assert_ne!(&whole, &content_hash(&format!("{text}!"), &[part("a.bin", &bytes)]));
            prop_assert_ne!(&whole, &content_hash(&text, &[]));
        }
    }
}

/// The hook `skills.admit.ask_on_more_needs`, on a bench: through the base host its ask and Check-in's own hold of
/// an agent's write are one ask, so the hook's own answer is proved here, over rows as the body stores them.
mod hook_bench {
    use crate::body::{FIELD, Meta, skill_key, state_key};
    use crate::forms::{Needs, Origin, Role, SkillState, StateRow, VersionArgs};
    use crate::{HOOK_ASK_ON_MORE_NEEDS, body, declaration, keys, kinds, verbs};
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::Name;
    use core_pack_api::decls::grant::{Holder, HolderKind};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::EntityBody;
    use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
    use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
    use core_pack_api::{ActContext, ActInput, CompiledBody, HookOutcome, HookPoint, OutcomeKind, Phase, check_outcomes};
    use std::collections::BTreeMap;

    const TEST: Purpose = Purpose::new("skills.hook_bench");

    struct Rows(BTreeMap<RowKey, Row>);

    impl View for Rows {
        fn get(&self, key: &RowKey) -> Option<Row> {
            self.0.get(key).cloned()
        }
        fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
            self.0.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix)).map(|(key, row)| (key.key.clone(), row.clone())).collect()
        }
        fn seq(&self) -> u64 {
            0
        }
    }

    fn place() -> Place {
        Place::whole_world(Id::of(TEST, &[b"a workshop"]))
    }

    fn version(rows: &mut Rows, name: &str, number: u8, tools: &[&str], state: SkillState) -> Id {
        version_after(rows, name, number, tools, state, None)
    }

    fn version_after(rows: &mut Rows, name: &str, number: u8, tools: &[&str], state: SkillState, earlier: Option<Id>) -> Id {
        let id = Id::of(TEST, &[&[number]]);
        let stamp = Stamp { who: id, when: Moment(1), basis: id, machine: id };
        let needs = Needs { allowed_tools: tools.iter().map(|tool| (*tool).to_owned()).collect(), ..Needs::default() };
        let meta = Meta { version: number.to_string(), description: "one line".into(), hash: "0".repeat(64), parent: None, role: Role::Knowledge, needs, origin: Origin::Written, protected: None, call: None, fit: String::new() };
        let entity = EntityBody::new(kinds::SKILL, name).with(FIELD, crate::body::field_of(&meta));
        rows.0.insert(skill_key(id), Row::new(kinds::SKILL, place(), stamp, postcard::to_allocvec(&entity).expect("plain data")));
        let standing = StateRow { state, since: Moment(1), by: id, earlier, before: None, hits: 0, gone_seen: 0 };
        let (key, row) = Draft::in_form(state_key(id), kinds::STATE, place(), &standing).expect("the stored form").stamped(&stamp);
        rows.0.insert(key, row);
        id
    }

    fn asked(rows: &Rows, candidate: Id, setting_on: Option<bool>) -> Vec<HookOutcome> {
        let agent = Holder { kind: HolderKind::Person, id: Id::of(TEST, &[b"an agent"]) };
        let settings = setting_on.map(|on| (keys::ASK_ON_MORE_NEEDS, Value::Bool(on))).into_iter().collect();
        let cx = ActContext { actor: agent, for_whom: agent, place: place(), settings, at: Moment(2), act: Id::of(TEST, &[b"an act"]), scope: ScopeValue::nothing(agent.id, Moment(2)) };
        // The Gate hands a hook the call's whole input frame.
        let frame = ActInput { args: postcard::to_allocvec(&VersionArgs { skill: candidate }).expect("plain data"), ..ActInput::default() }.encode();
        let point = HookPoint { verb: verbs::ADMIT, phase: Phase::Before, args: frame, result: None };
        let outcomes = body().hook(&HOOK_ASK_ON_MORE_NEEDS, &cx, rows, &point).expect("the hook answers");
        let declared = declaration().hooks.into_iter().find(|hook| hook.name == HOOK_ASK_ON_MORE_NEEDS).expect("the hook is declared");
        check_outcomes(&declared, &outcomes).expect("the hook answers only what it declared");
        outcomes
    }

    #[test]
    fn the_hook_before_an_admit_asks_only_for_a_candidate_that_names_more_needs_and_only_while_the_setting_is_on() {
        let mut rows = Rows(BTreeMap::new());
        let _in_use = version(&mut rows, "triage-inbox", 1, &["mail.message.list"], SkillState::InUse);
        let same = version(&mut rows, "triage-inbox", 2, &["mail.message.list"], SkillState::Candidate);
        let wider = version(&mut rows, "triage-inbox", 3, &["mail.message.list", "mail.message.send"], SkillState::Candidate);
        let first_of_its_name = version(&mut rows, "sort-piles", 4, &["mail.message.list"], SkillState::Candidate);
        let needs_nothing = version(&mut rows, "plain-advice", 5, &[], SkillState::Candidate);
        let kinds_of = |outcomes: Vec<HookOutcome>| outcomes.iter().map(HookOutcome::kind).collect::<Vec<_>>();
        assert_eq!(kinds_of(asked(&rows, same, None)), [OutcomeKind::Continue], "no more needs than the version in use: no ask");
        assert_eq!(kinds_of(asked(&rows, wider, None)), [OutcomeKind::Ask], "one need more: a person is asked");
        assert_eq!(kinds_of(asked(&rows, first_of_its_name, None)), [OutcomeKind::Ask], "no version in use: any need is a widening");
        assert_eq!(kinds_of(asked(&rows, needs_nothing, None)), [OutcomeKind::Continue]);
        assert_eq!(kinds_of(asked(&rows, wider, Some(false))), [OutcomeKind::Continue], "the Setting is off: nobody is asked");
        assert_eq!(kinds_of(asked(&rows, Id::of(TEST, &[b"no such version"]), None)), [OutcomeKind::Continue], "a version that is not shown is the verb's to refuse");
        // The ask says which Setting asked, and no word of the skill.
        let HookOutcome::Ask { question } = &asked(&rows, wider, None)[0] else { panic!("an ask") };
        assert!(question.contains("skills.admit.ask_on_more_needs") && !question.contains("mail.message.send") && !question.contains("triage"));
    }

    /// Design choice 9 of the brief, over rows as two machines would leave them after they met.
    #[test]
    fn when_the_rows_hold_two_versions_of_a_name_in_use_the_version_both_saw_is_in_use_and_both_newcomers_are_candidates() {
        use crate::body::{version_at, versions_at};
        let mut rows = Rows(BTreeMap::new());
        let both_saw = version(&mut rows, "triage-inbox", 1, &[], SkillState::Replaced);
        let here = version_after(&mut rows, "triage-inbox", 2, &[], SkillState::InUse, Some(both_saw));
        let there = version_after(&mut rows, "triage-inbox", 3, &[], SkillState::InUse, Some(both_saw));
        let alone = version(&mut rows, "sort-piles", 4, &[], SkillState::InUse);
        let first_here = version(&mut rows, "plain-advice", 5, &[], SkillState::InUse);
        let first_there = version(&mut rows, "plain-advice", 6, &[], SkillState::InUse);
        let state = |id: Id| version_at(&rows, &place(), id).expect("shown").state.state;
        assert_eq!((state(both_saw), state(here), state(there)), (SkillState::InUse, SkillState::Candidate, SkillState::Candidate));
        assert_eq!(state(alone), SkillState::InUse, "one version in use of a name is in use");
        assert_eq!((state(first_here), state(first_there)), (SkillState::Candidate, SkillState::Candidate), "two first versions: neither is in use until a person admits one");
        let in_use: Vec<Id> = versions_at(&rows, &place()).into_iter().filter(|version| version.state.state == SkillState::InUse).map(|version| version.id).collect();
        assert_eq!(in_use.len(), 2, "one version in use for each name that has one: {in_use:?}");
        assert!(in_use.contains(&both_saw) && in_use.contains(&alone));
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.2.0 b977e0df7d30302db1ce39c5a617dcaeb9499a423e004a8cab0aa18334458610");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
