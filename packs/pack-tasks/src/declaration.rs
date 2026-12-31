//! The declaration of the tasks pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, consult, jobs, keys, kinds, ports, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Loss, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape, Travel};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use core_pack_api::{Citation, VerbMark};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 16, 0);

/// The text for models: what a task, a brief and an ask are.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values, the defaults of the keys.
pub mod defaults {
    /// A new task is open: a member takes it without an assign.
    pub const OPEN_TO_TAKE: bool = true;
    /// The partner of a task a person leads: the person's own companion, else the project's lead.
    pub const PARTNER: &str = "companion";
    /// The refusal dial: no level set, so the default of the vault's kind holds (a personal vault and a bond:
    /// veto; else voice). The other words are the four levels: `none`, `voice`, `veto`, `full`.
    pub const REFUSAL: &str = "by_vault_kind";
    /// No reminder.
    pub const ASK_REMIND_AFTER_MS: i64 = 0;
    /// The guard on an ask's text is on.
    pub const ASK_SECRET_LABEL_GUARD: bool = true;
    /// No tracker: tasks live in the vault only.
    pub const TRACKER_FILLER: &str = "";
    /// How many tasks a list gives.
    pub const LIST_DEFAULT_COUNT: i64 = 256;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[S1-Q3]: a compiled body.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        JobDecl::new(jobs::ASK_CUTOFF, When::PerArming).at_its_subject().under_power(jobs::ASK_CUTOFF),
        JobDecl::new(jobs::WATCH, When::PerArming).at_its_subject().under_power(jobs::WATCH),
        JobDecl::new(jobs::DUE, When::PerArming).at_its_subject().under_power(jobs::DUE),
        // The one job that hears: the pack's own kinds, for the tracker's filler, and its reports for the reviewers.
        JobDecl::hearing(jobs::TRACKER_TELL).under_power(jobs::TRACKER_TELL),
    ];
    d.hears = vec![kinds::TASK, kinds::FACT, kinds::RESULT, kinds::REPORT];
    d.ports_offered = vec![PortDecl::new(ports::TRACKER, form::TRACKER_CHANGED, form::TRACKER_TOLD).with(PortOperation::new(ports::TRACKER_CHANGED, Reach::Inside, form::TRACKER_CHANGED, form::TRACKER_TOLD))];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its four jobs, its entry for the board, and the read of the rows they read.
    d.ports_filled = vec![ports::BOARD_SECTION];
    d.grant_asked = GrantAsked { powers: [jobs::ASK_CUTOFF, jobs::WATCH, jobs::TRACKER_TELL, verbs::BOARD_SECTION, powers::READ, crate::HAND_IN_CUT].into_iter().collect() };
    d.grant_asked.powers.insert(jobs::DUE);
    // The companion of the task's maker is the default partner.
    d.grant_asked.powers.insert(Name::new("people.read"));
    // A wake, a reviewer's or the one at a task's due moment, is the pack's own act: held, it is asked of the
    // holders of the power, then of the Owners.
    d.grant_asked.powers.insert(crate::DISPATCH_WAKE);
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    // A task names its parent task by its id in hex (`Meta::fields`): Memory's delete and erase of a parent take
    // the person's pick for its children (cascade or promote), and a leaf goes at once with no pick.
    d.parent_fields = vec![(kinds::TASK, "parent".to_string())];
    let lists = |verb| (verb, VerbMark::ListsRows);
    d.verb_marks = [verbs::LIST, verbs::TREE, verbs::QUESTIONS, verbs::BY_ORIGIN]
        .map(lists)
        .to_vec();
    d.cited = vec![(kinds::TASK, Citation::As("tk".to_string()))];
    d
}

/// Durable parts of the table. The streak is a derived local cache, not a revision.
pub(crate) const TABLE_PARTS: [Name; 6] = [
    kinds::FACT,
    kinds::RESULT,
    kinds::REPORT,
    kinds::ANSWER,
    kinds::SETTLEMENT,
    kinds::ENTRY,
];

/// The kinds. A task is an Entity of Memory's (the line is its label, the brief and the rest its small facts): an
/// erase reaches it with this body switched off. Every other kind is a plain table of the pack's own whose rows are
/// keyed by the stored id of their task, are read by anyone the task's place admits and go with the task on a
/// delete and an erase (`erased_with`).
fn declared_kinds() -> Vec<KindDecl> {
    // The brief is the entity's text document: its revisions are Memory's edits and go with the entity's erase.
    let mut task = KindDecl::new(kinds::TASK, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    task.indexed = Indexed { words: true, vector: false, graph: false };
    task.erased_with = TABLE_PARTS.to_vec();
    task.erased_with.extend([kinds::STREAK, KIND_LINEAGE, KIND_ARCHIVE_MARK]);
    let of_a_task = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    let mut streak = of_a_task(kinds::STREAK);
    streak.travel = Travel::StaysOnOneMachine { reason: "a habit's streak is made again from its check-in children".into() };
    let mut kinds = vec![task.both_stand()];
    // The words a holder handed in stand beside another machine's; every other part is a mark of the task's course.
    kinds.extend(TABLE_PARTS.map(|part| {
        let part = of_a_task(part);
        if part.name == kinds::RESULT { part.both_stand() } else { part }
    }));
    kinds.push(streak);
    kinds
}

/// The verbs. Every one acts at the call's place and reaches the one effect `tasks.rows`; none reaches a guarded
/// effect, so no word on an ask of this pack allows anything.
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &[EFFECT_ROWS]);
    let by = |verb: Name| Undo::ByVerb { verb };
    let asks = |name: Name, input: Name| VerbDecl { losses: vec![Loss::SecretLeaving], ..write(name, input, form::ASKED, by(verbs::ASK_WITHDRAW)) };
    vec![
        write(verbs::CREATE, form::CREATE_ARGS, form::CREATED, by(verbs::CANCEL)),
        // An assignment is taken back by naming someone else (`tasks.reassign`); a cancel ends the task, it undoes none.
        write(verbs::ASSIGN, form::ASSIGN_ARGS, form::MOVED, by(verbs::REASSIGN)),
        // CHOICE[S3-Q2]: the current reviewer can hand off a waiting review, even if they also own the task.
        // Otherwise only the task's owner can reassign it; the body cannot identify the project's lead.
        write(verbs::REASSIGN, form::ASSIGN_ARGS, form::MOVED, by(verbs::REASSIGN)),
        write(verbs::ACCEPT, form::TASK_REF, form::MOVED, by(verbs::GIVE_BACK)),
        write(verbs::TAKE, form::TAKE_ARGS, form::MOVED, by(verbs::GIVE_BACK)),
        write(verbs::DECLINE, form::NOTE_ARGS, form::MOVED, Undo::OneWay),
        write(verbs::REPORT, form::REPORT_ARGS, form::MOVED, Undo::OneWay),
        write(verbs::GIVE_BACK, form::GIVE_BACK_ARGS, form::MOVED, by(verbs::ACCEPT)),
        VerbDecl {
            power: verbs::GIVE_BACK,
            ..write(verbs::PAUSE, form::PAUSE_ARGS, form::MOVED, by(verbs::STEER))
        },
        // Explicit non-preset power for a non-holder exit adapter: releases one handed-in try and pauses admission.
        write(verbs::PAUSE_HANDED_IN, form::PAUSE_HANDED_IN_ARGS, form::MOVED, by(verbs::STEER)),
        write(verbs::REFUSE, form::NOTE_ARGS, form::MOVED, Undo::OneWay),
        write(verbs::FINISH, form::FINISH_ARGS, form::MOVED, by(verbs::REDO)),
        write(verbs::REDO, form::NOTE_ARGS, form::MOVED, by(verbs::FINISH)),
        write(verbs::FAIL, form::NOTE_ARGS, form::MOVED, Undo::OneWay),
        write(verbs::CANCEL, form::NOTE_ARGS, form::MOVED, Undo::OneWay),
        // PORTED RULE (task_verb/cancel_settlement.rs, FIX 11105): the vault's Owner may force a cancel of a task he
        // did not make. The power is the verb's own name and sits in no role preset.
        write(verbs::CANCEL_FORCE, form::NOTE_ARGS, form::MOVED, Undo::OneWay),
        // The giving of a table's rows: several assigns in one act. Its power is the verb's own name and sits in no
        // role preset; a gift is taken back as an assignment is, by naming someone else.
        write(verbs::DISPATCH, form::DISPATCH_ARGS, form::DISPATCHED, by(verbs::REASSIGN)),
        // The steering of a table's rows (row m3-steer-table-inside): its power is the giving's, `tasks.dispatch`, the
        // ONE grant of the table's steering, in no role preset. An act is set aside by the next one (an order by an
        // order, a close by a reopen).
        VerbDecl { power: verbs::DISPATCH, ..write(verbs::STEER, form::STEER_ARGS, form::STEERED, by(verbs::STEER)) },
        asks(verbs::ASK, form::ASK_ARGS),
        asks(verbs::CONSULT, form::CONSULT_ARGS),
        // A later word is evidence, not a change: these four name no way back.
        write(verbs::ASK_WITHDRAW, form::TASK_REF, form::MOVED, Undo::Unstated),
        write(verbs::ANSWER, form::ANSWER_ARGS, form::ANSWERED, Undo::Unstated),
        write(verbs::WAIT, form::WAIT_ARGS, form::MOVED, Undo::Unstated),
        write(verbs::CHECKIN, form::CHECKIN_ARGS, form::CHECKED_IN, Undo::Unstated),
        VerbDecl::read(verbs::GET, form::TASK_REF, form::TASK_SEEN),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::TASKS_SEEN),
        VerbDecl::read(verbs::TREE, form::TREE_ARGS, form::TASKS_SEEN),
        // A revision is set aside by the next one: the way back is the verb itself.
        write(verbs::REVISE, form::REVISE_ARGS, form::REVISED, by(verbs::REVISE)),
        VerbDecl::read(verbs::BRIEF, form::BRIEF_REF, form::BRIEF_SEEN),
        VerbDecl::read(verbs::TRIES, form::TASK_REF, form::TRIES_SEEN),
        VerbDecl::read(verbs::QUESTIONS, form::QUESTIONS_ARGS, form::QUESTIONS_SEEN),
        VerbDecl { power: verbs::LIST, ..VerbDecl::read(verbs::BY_ORIGIN, form::BY_ORIGIN_ARGS, form::BY_ORIGIN_SEEN) },
        // A job is also a verb of its name. Each is armed for one row and settles it once; what it writes can be
        // set aside by a person (an ask asked again, a redo), and it names no verb for that.
        write(jobs::ASK_CUTOFF, form::ARMED, form::JOB_DONE, Undo::Unstated),
        write(jobs::WATCH, form::ARMED, form::JOB_DONE, Undo::Unstated),
        write(jobs::DUE, form::ARMED, form::JOB_DONE, Undo::Unstated),
        // The entry that hears: only the core calls it, it is never held and reaches no guarded effect. It may call
        // the tracker's filler.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(jobs::TRACKER_TELL, form::HEARD, form::JOB_DONE, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) }.calling(ports::TRACKER, ports::TRACKER_CHANGED),
        // The entry that fills the board's port with the TASKS section: a read, which never waits and keeps no row.
        VerbDecl::read(verbs::BOARD_SECTION, ports::BOARD_FORM_REQUEST, ports::BOARD_FORM_ANSWER).filling(ports::BOARD_SECTION, ports::BOARD_SECTION_FILL),
    ]
}

/// The Setting keys: every one a default that is today's value.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let text = |name: Name, value: &str| KeyDecl::new(name, Value::Text(value.into()), Value::Text(value.into()), CompareRule::NotComparable);
    let menu = consult::default_menu();
    vec![
        crate::fork_choice::key(),
        KeyDecl::new(
            keys::OPEN_TO_TAKE,
            Value::Bool(OPEN_TO_TAKE),
            Value::Bool(false),
            CompareRule::NotComparable,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project]),
        text(keys::PARTNER, PARTNER).at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
        text(keys::REFUSAL, REFUSAL).at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
        KeyDecl::new(keys::ASK_REMIND_AFTER, Value::Int(ASK_REMIND_AFTER_MS), Value::Int(ASK_REMIND_AFTER_MS), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Person]),
        KeyDecl::new(keys::CONSULT_EXPIRY_RECOVERY, menu.clone(), menu, CompareRule::NotComparable),
        // RISKY: a guard before a secret leaving. Only the Owner, or a Grant of his that names the key, changes it.
        KeyDecl::new(keys::ASK_SECRET_LABEL_GUARD, Value::Bool(ASK_SECRET_LABEL_GUARD), Value::Bool(true), CompareRule::TrueIsStricter).risky(),
        KeyDecl::new(keys::ASK_SECRET_LABEL_QUALIFIER_WORDS, Value::Int(crate::ask_label_guard::DEFAULT_QUALIFIER_WORDS), Value::Int(crate::ask_label_guard::DEFAULT_QUALIFIER_WORDS), CompareRule::NotComparable).risky(),
        // RISKY: the pack named here is handed every changed task of the vault with its text, to mirror it outside.
        text(keys::TRACKER_FILLER, TRACKER_FILLER).risky(),
        KeyDecl::new(keys::LIST_DEFAULT_COUNT, Value::Int(LIST_DEFAULT_COUNT), Value::Int(LIST_DEFAULT_COUNT), CompareRule::NotComparable).at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person]),
    ]
}

/// Who gets the pack's verbs: an admin, a member and a delegate (an agent's Grant) at their projects. The Owner
/// holds every power.
fn role_presets() -> Vec<RolePreset> {
    let all: Vec<Name> = verbs::WRITES.iter().chain(verbs::READS).cloned().collect();
    [roles::ADMIN, roles::MEMBER, roles::DELEGATE].into_iter().map(|role| RolePreset { role, powers: all.clone() }).collect()
}
