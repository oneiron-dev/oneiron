//! The declaration of the code mode pack: data the core carries it by.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, checker, keys, kinds, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::{DELEGATE, MEMBER};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::runner;
use core_pack_api::{PortDecl, PortOperation, Reach};
use core_pack_api::{
    ActPowerDecl, BodyForm, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl, Version,
    Words, act_power_name,
};
use core_pack_api::{Citation, VerbMark};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 15, 0);

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values (brief code-mode, section 2; the old `code_run` constants).
pub mod defaults {
    /// `codemode.result.inline_bytes`: 512 KiB.
    pub const RESULT_INLINE_BYTES: i64 = 524_288;
    /// `codemode.result.search_context_bytes`: the old `code_run.result_search.max_context` default.
    pub const RESULT_SEARCH_CONTEXT_BYTES: i64 = 1_024;
    /// `codemode.typecheck`: a type check gives feedback and refuses nothing.
    pub const TYPECHECK: &str = "feedback";
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    let mut run = KindDecl::new(kinds::RUN, TABLE_RECORD, Shape::Record);
    run.erased_with = vec![kinds::CALL, kinds::RESULT, KIND_LINEAGE, KIND_ARCHIVE_MARK];
    // R6: the saved program (`codemode.program`, OF-624) has no settled home: not declared (CHOICE[CMODE-5] waits).
    d.kinds = vec![run, from_the_run(kinds::CALL), from_the_run(kinds::RESULT)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.ports_offered = vec![
        PortDecl::new(checker::PORT, form::CHECKER_REQUEST, form::TYPE_DIAGNOSTICS).with(
            PortOperation::new(
                checker::CHECK,
                Reach::Inside,
                form::CHECKER_REQUEST,
                form::TYPE_DIAGNOSTICS,
            ).host_filled(),
        ),
    ];
    d.verbs = declared_verbs();
    d.runs_caller_program = vec![verbs::EXECUTE, verbs::RESUME, verbs::VIEW];
    d.verb_marks = vec![(verbs::EXECUTE, VerbMark::RunsArmersProgram)];
    d.keys = declared_keys();
    d.act_powers = vec![
        ActPowerDecl::open(verbs::STATUS),
        ActPowerDecl::open(verbs::EXECUTE),
        ActPowerDecl::open(verbs::RESUME),
    ];
    // CHOICE[CMODE-2]: the pack asks for no Grant of its own; it adds no power to a call and takes none away (G34).
    d.words = Words {
        purposes: vec![Name::new(purposes::RUN_SEED.as_str())],
        receipt_words: Vec::new(),
        error_words: words::ERROR_ALL.to_vec(),
        // Code Mode is the default way an agent works (good defaults, 28 Dec 2026): a member and a delegate (the
        // engine's resident agent role) hold every verb of it; Admin and Deputy take the member's (role_table.rs).
        role_presets: [MEMBER, DELEGATE]
            .map(|role| RolePreset {
                role,
                powers: [
                    verbs::EXECUTE,
                    verbs::RESUME,
                    verbs::CANCEL,
                    verbs::STATUS,
                    verbs::RESULT_READ,
                    verbs::CALLS_READ,
                    verbs::VIEW,
                    act_power_name(verbs::STATUS.as_str()).expect("codemode.power.status"),
                    act_power_name(verbs::EXECUTE.as_str()).expect("codemode.power.execute"),
                    act_power_name(verbs::RESUME.as_str()).expect("codemode.power.resume"),
                ]
                .into_iter()
                .collect(),
            })
            .to_vec(),
    };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d.cited = vec![(kinds::RUN, Citation::As("rn".to_string()))];
    d
}

/// A row written from the run's record: shown to the run's readers, taken with its erase and its delete.
fn from_the_run(name: Name) -> KindDecl {
    KindDecl::new(name.clone(), name, Shape::Table).read_by(ReaderRule::ReadersOfSources)
}

fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    // CHOICE[CMODE-UNDO]: the brief names `codemode.cancel` as the undo of execute and resume; cancel ends a run
    // that has not ended and takes back no call's effect, so it undoes neither: the undo is `Unstated`.
    let runs = |name: Name, input: Name| {
        let mut verb = VerbDecl::write(name, input, form::RUN_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &fx)
            .calling(runner::PORT, runner::START)
            .calling(runner::PORT, runner::RESUME)
            .calling(runner::PORT, runner::DROP);
        // The answer carries the program's output, content: the Gate keeps it for no repeat.
        verb.answer_not_kept = true;
        verb
    };
    vec![
        // CHOICE[CMODE-1]: the entry is execute and resume with the caller's own code.
        runs(verbs::EXECUTE, form::EXECUTE).calling(checker::PORT, checker::CHECK),
        runs(verbs::RESUME, form::RUN_NAMED),
        VerbDecl::write(verbs::CANCEL, form::RUN_NAMED, form::RUN_STATUS, REVERSIBLE_WORK, Undo::OneWay, &fx),
        VerbDecl::read(verbs::STATUS, form::RUN_NAMED, form::RUN_STATUS),
        VerbDecl::read(verbs::RESULT_READ, form::RESULT_READ, form::RESULT_SLICE),
        VerbDecl::read(verbs::CALLS_READ, form::CALLS_READ, form::CALLS_SLICE),
        VerbDecl::read(verbs::VIEW, form::VIEW, form::VIEWED)
            .calling(runner::PORT, runner::START)
            .calling(runner::PORT, runner::RESUME)
            .calling(runner::PORT, runner::DROP),
    ]
}

/// Recall reads show their inputs at the start. Unnamed branches show names alone.
fn setup_detail() -> KeyDecl {
    let reads = [
        "recall.ask",
        "recall.step",
        "notes.find",
        "notes.list",
        "notes.brief.view",
        "notes.pad.recall",
        "talk.read",
        "memory.search",
        "memory.read_document",
        "memory.read_document_at",
    ];
    let preset = Value::Map(
        reads
            .into_iter()
            .map(|name| (name.into(), Value::Text("full".into())))
            .collect(),
    );
    KeyDecl::new(
        keys::SETUP_DETAIL,
        preset,
        Value::Map(Default::default()),
        CompareRule::NotComparable,
    )
}

fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: i64| KeyDecl::new(name, Value::Int(default), Value::Int(default), CompareRule::NotComparable);

    vec![
        // Ruling (a): RISKY (outside text steering an agent); on is the strictest.
        KeyDecl::new(keys::OUTSIDE_CODE_REVIEW, Value::Bool(false), Value::Bool(true), CompareRule::TrueIsStricter)
            .at(&[PlaceKind::Vault, PlaceKind::Project])
            .risky(),
        KeyDecl::new(keys::TYPECHECK, Value::Name(Name::new(defaults::TYPECHECK)), Value::Name(Name::new(defaults::TYPECHECK)), CompareRule::NotComparable),
        setup_detail(),
        // Not set: a program ends by itself, however long it works.
        KeyDecl::new(
            keys::RUN_DEADLINE_MS,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int),
        int(keys::RESULT_INLINE_BYTES, defaults::RESULT_INLINE_BYTES),
        int(keys::RESULT_SEARCH_CONTEXT_BYTES, defaults::RESULT_SEARCH_CONTEXT_BYTES),
    ]
}
