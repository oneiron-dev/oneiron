//! The declaration of the skills pack: data only. The core installs it, pins it and judges every call from it.

use crate::experiment_forms as target;
use crate::forms::names as form;
use crate::training_forms;
use crate::{
    EFFECT_SKILL_ROWS, HOOK_ASK_ON_MORE_NEEDS, HUB_TAKER, HUB_TAKER_TAKE, KIND_TRIAL_OUTPUT,
    NO_FILLER, PACK, fit_kinds, keys, kinds, port, receipt_words, verbs, words,
};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::roles;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{ActorClass, BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, HookAt, HookDecl, OutcomeKind, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, VerbPattern, VerbSelector, Version, Words};
use core_pack_api::{Citation, KindMark};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 11, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's defaults, read from the old code.
pub const INDEX_LINE_TOKENS_DEFAULT: i64 = 100;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_SKILL_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.hooks = vec![ask_on_more_needs_hook()];
    d.ports_offered = vec![PortDecl::new(port::RANK, form::RANK_REQUEST, form::RANK_ANSWER)
        .with(PortOperation::new(port::SCORE, Reach::Inside, form::RANK_REQUEST, form::RANK_ANSWER))];
    d.words = Words {
        purposes: Vec::new(),
        receipt_words: receipt_words::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The board's port, filled by one entry, and the experiment loop's, filled by three. An entry runs under the
    // pack's own Grant: its own power, the core's read power, which the board's rules for a filler ask the filler to
    // hold itself, and the two reads of the training pack by which the answer of a trained version is found: every
    // holder on the way of a nested call holds its power.
    d.ports_filled = vec![crate::board_section::PORT, target::PORT, HUB_TAKER];
    d.grant_asked = GrantAsked {
        powers: [
            verbs::BOARD_SECTION,
            verbs::TARGET_MAKE,
            verbs::TARGET_RUN,
            verbs::TARGET_COMPARE,
            verbs::TAKE_FETCHED,
            core_pack_api::decls::grant::powers::READ,
            training_forms::LIST,
            training_forms::READ,
        ]
        .into_iter()
        .collect(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // Book-keeping: a run was shown a version of a skill. The skill itself is cited.
    d.kind_marks = vec![(kinds::SKILL, KindMark::ArmersProgramSkill)];
    d.cited = vec![(kinds::LOAD, Citation::NotAThing)];
    d
}

/// One version is an Entity of Memory with an indexed text document. The four
/// tables of the pack's own hold ids, states, moments and a file's path, and each row goes with its version: its
/// key starts with the version's stored id, and the version's kind names all four as erased with it.
/// Each row is read by the readers of the version's Entity: it names the version as its source (put in the same
/// batch at a birth). A load is also a Record of Memory's, written from the version: the kind another pack hears.
fn declared_kinds() -> Vec<KindDecl> {
    let mut skill = KindDecl::new(kinds::SKILL, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    skill.indexed.words = true;
    skill.erased_with = vec![
        kinds::STATE,
        kinds::LOAD_ROW,
        kinds::FILE,
        KIND_TRIAL_OUTPUT,
        KIND_LINEAGE,
        KIND_ARCHIVE_MARK,
    ];
    let beside = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources);
    let load = KindDecl::new(kinds::LOAD, TABLE_RECORD, Shape::Record);
    vec![
        skill,
        load,
        beside(kinds::STATE).both_stand(),
        beside(kinds::LOAD_ROW),
        beside(kinds::FILE),
        beside(KIND_TRIAL_OUTPUT),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_SKILL_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    let by = |verb: Name| Undo::ByVerb { verb };
    let moved = |name: Name, undo: Name| write(name, form::VERSION_ARGS, form::MOVED, by(undo));
    vec![
        VerbDecl::read(verbs::GET, form::GET_ARGS, form::GOT),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::SEEN_LIST),
        VerbDecl::read(verbs::FIND, form::FIND_ARGS, form::FOUND_LIST).calling(port::RANK, port::SCORE),
        VerbDecl::read(verbs::LOADS, form::LOADS_ARGS, form::LOAD_LIST),
        VerbDecl::read(verbs::CALL, form::CALL_ARGS, form::RESOLVED),
        // The entry that fills the board's section of found skills: a read, reached through the port alone.
        VerbDecl::read(verbs::BOARD_SECTION, form::SECTION_REQUEST, form::SECTION_ANSWER).filling(crate::board_section::PORT, crate::board_section::FILL),
        // The entries that fill the experiment loop's port. Each is a read: the fork was saved and the answers were
        // measured before the loop asks for them.
        VerbDecl::read(verbs::TARGET_MAKE, target::names::MAKE_REQUEST, target::names::MADE).filling(target::PORT, target::MAKE),
        VerbDecl::read(verbs::TARGET_RUN, target::names::RUN_REQUEST, target::names::RAN).filling(target::PORT, target::RUN),
        VerbDecl::read(verbs::TARGET_COMPARE, target::names::COMPARE_REQUEST, target::names::COMPARE_BYTES).filling(target::PORT, target::COMPARE),
        // A load records what a run was shown: no verb takes that back. These answers name the content hash, a
        // fingerprint of the text: they are not kept for a repeat of the call, so an erase leaves none behind.
        VerbDecl { answer_not_kept: true, ..write(verbs::LOAD, form::LOAD_ARGS, form::LOADED, Undo::OneWay) },
        VerbDecl { answer_not_kept: true, ..write(verbs::SAVE, form::SAVE_ARGS, form::SAVED, by(verbs::ARCHIVE)) },
        VerbDecl {
            answer_not_kept: true,
            ..write(
                verbs::FROM_TALK,
                form::FROM_TALK_ARGS,
                form::FROM_TALK_SAVED,
                by(verbs::ARCHIVE),
            )
        },
        VerbDecl {
            answer_not_kept: true,
            ..write(
                verbs::RECORD_OUTPUT,
                form::RECORD_OUTPUT_ARGS,
                form::OUTPUT_RECORDED,
                Undo::OneWay,
            )
        },
        VerbDecl { answer_not_kept: true, ..write(verbs::FORK, form::FORK_ARGS, form::SAVED, by(verbs::ARCHIVE)) },
        // The entry that fills `hubs.taker` / `hubs.taker.take` for fetched skills.
        write(
            verbs::TAKE_FETCHED,
            form::FETCHED,
            form::TAKEN,
            by(verbs::ARCHIVE),
        )
        .filling(HUB_TAKER, HUB_TAKER_TAKE),
        moved(verbs::ADMIT, verbs::REVERT),
        moved(verbs::REJECT, verbs::RESTORE),
        moved(verbs::REVERT, verbs::ADMIT),
        moved(verbs::ARCHIVE, verbs::RESTORE),
        moved(verbs::RESTORE, verbs::ARCHIVE),
        moved(verbs::MARK_STALE, verbs::RESTORE),
    ]
}

/// Every number and switch the old code held as a constant. None that holds or cuts what somebody asked is on by
/// default (23 Dec 2026).
fn declared_keys() -> Vec<KeyDecl> {
    let vault = [PlaceKind::Vault];
    let flag = |name: Name, default: bool, strictest: bool, rule: CompareRule| KeyDecl::new(name, Value::Bool(default), Value::Bool(strictest), rule).at(&vault);
    vec![
        KeyDecl::new(keys::INDEX_LINE_TOKENS, Value::Int(INDEX_LINE_TOKENS_DEFAULT), Value::Int(0), CompareRule::SmallerIsStricter).at(&[PlaceKind::Vault, PlaceKind::Project]),
        // Off: more needs than the version in use ask nobody by this key (Check-in's own hold of the admit is its own).
        flag(
            keys::ASK_ON_MORE_NEEDS,
            false,
            true,
            CompareRule::TrueIsStricter,
        )
        .risky(),
        // CHOICE[skills-risky-keys]: text of the identity tier and text and code from outside steer an agent, so the
        // four keys that let them land with no person's word are risky.
        flag(
            keys::PROTECTED_AGENT_ADMIT,
            true,
            false,
            CompareRule::FalseIsStricter,
        )
        .risky(),
        KeyDecl::new(keys::FIT_KIND, Value::Name(fit_kinds::RULE_FIT), Value::Name(fit_kinds::OWNER_ASKED), CompareRule::NotComparable).at(&vault).risky(),
        flag(keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, false, true, CompareRule::TrueIsStricter).risky(),
        flag(
            keys::FIT_ADVISORY_ASK,
            false,
            true,
            CompareRule::TrueIsStricter,
        )
        .risky(),
        // Not set: the analysis is kept whole. (No call could read what a cut left out.)
        KeyDecl::new(
            keys::FIT_ANALYSIS_BYTES,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&vault),
        KeyDecl::new(keys::RANK_FILLER, Value::Name(NO_FILLER), Value::Name(NO_FILLER), CompareRule::NotComparable).at(&vault),
    ]
}

/// Before `skills.admit` by an agent or by the system: a candidate that names more needs than the version in use
/// asks a person. A hook gives no power.
fn ask_on_more_needs_hook() -> HookDecl {
    HookDecl {
        name: HOOK_ASK_ON_MORE_NEEDS,
        at: HookAt::Before(VerbSelector { verbs: vec![VerbPattern::Exact(verbs::ADMIT)], keys: Vec::new() }),
        actors: vec![ActorClass::Agent, ActorClass::System],
        priority: 0,
        outcomes: vec![OutcomeKind::Continue, OutcomeKind::Ask],
    }
}

/// A member or delegate reads, loads, saves and retires. An admin also admits, rejects,
/// reverts and marks a version stale
/// (the brief gives `skills.mark_stale` to no member: it is the pack's own act on a deleted source, and until the
/// pack hears that delete a person who administers the place calls it).
fn role_presets() -> Vec<RolePreset> {
    let member = [
        verbs::GET,
        verbs::LIST,
        verbs::FIND,
        verbs::LOADS,
        verbs::CALL,
        verbs::LOAD,
        verbs::SAVE,
        verbs::FROM_TALK,
        verbs::RECORD_OUTPUT,
        verbs::FORK,
        verbs::ARCHIVE,
        verbs::RESTORE,
    ];
    let admin = [verbs::ADMIT, verbs::REJECT, verbs::REVERT, verbs::MARK_STALE];
    vec![
        RolePreset { role: roles::MEMBER, powers: member.to_vec() },
        RolePreset { role: roles::DELEGATE, powers: member.to_vec() },
        RolePreset { role: roles::ADMIN, powers: member.iter().chain(&admin).cloned().collect() },
    ]
}
