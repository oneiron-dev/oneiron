//! The declaration of the merge queue: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, WORK_MOVE, WORK_STEP, jobs, keys, kinds, leaned, port, purposes, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_RECORD};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, PlaceFrom, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version, WorkDecl};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values of the old constants, each the default of a key.
pub const SPECULATION_WIDTH: i64 = 6;
pub const CHECKS_AT_ONCE: i64 = 1;
pub const REVIEW_CRITICS: i64 = 2;
pub const BLAME_AFTER: i64 = 3;
pub const DRIVE_EVERY_MS: i64 = 1000;
/// The values of `queue.review`, the strictest last.
pub const REVIEW_LAND_ON_GREEN: &str = "land_on_green";
pub const REVIEW_REVIEW: &str = "review";
pub const REVIEW_HELD: &str = "held";
/// The strictest value of `queue.check.network`, and its default.
pub const NETWORK_NONE: &str = "none";
/// The values of `queue.reuse.peer_checks`.
pub const PEER_CHECKS_OFF: &str = "off";
pub const PEER_CHECKS_PROJECT: &str = "project";
/// The differences of a contract that `queue.contract.fails_on` may name.
pub const FAILS_ON_REMOVED_PUBLIC_NAME: &str = "removed_public_name";
pub const FAILS_ON_CHANGED_SCHEMA: &str = "changed_schema";
pub const FAILS_ON_CHANGED_COMMAND_OUTPUT: &str = "changed_command_output";

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // A move of a pointer that is held for a person fails its try with the Gate's word: the SAME work is taken
    // again, and its next try finds the held act and the person's answer (no second ask).
    d.work = vec![WorkDecl::new(WORK_STEP).may_be_taken_again(&[]), WorkDecl::new(WORK_MOVE).may_be_taken_again(&[Name::new("gate.work_entry_guarded")])];
    // One operation, inside the vault: ONE pack fills it for one call, named by the item of the repository's list.
    d.ports_offered = vec![PortDecl::new(port::CHECK, port::FORM_REQUEST, port::FORM_ANSWER).with(PortOperation::new(port::RUN, Reach::Inside, port::FORM_REQUEST, port::FORM_ANSWER))];
    d.words.purposes = purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect();
    d.words.receipt_words = words::RECEIPTS.to_vec();
    d.words.error_words = words::ERRORS.to_vec();
    d.words.role_presets = role_presets();
    // The Grant the pack asks for itself: its own work's entry, the core's read power (its step reads the rows it
    // drives through its own view), the two verbs of `code-history` its step calls, and `tasks.create`, by which a
    // real overlap is handed off as one task. A build refuses a Grant
    // that names a power nobody in it declares, so a verb is asked for here only when this body calls it.
    // CHOICE[MQ-4]: "the head is the queue's" is a Grant: the pack holds the power of `code.pointer.advance` and
    // writes no pointer row.
    // `tasks.get` proves who holds a try; `code.pointer.read` says where a pointer stands. `queue.contract.output`
    // is asked for the pack itself: a filler of the port reads a named output by a nested call inside the queue's
    // own scheduled check, and that call is judged under every holder on the way, the queue's Grant too.
    d.grant_asked.powers = [verbs::STEP, verbs::MOVE, powers::READ, leaned::CODE_COMMIT_RECORD, leaned::CODE_POINTER_ADVANCE, leaned::CODE_POINTER_READ, leaned::TASKS_CREATE, leaned::TASKS_GET, verbs::CONTRACT_OUTPUT, jobs::HOLD_ENDS, jobs::TRY_ENDS, jobs::STEP_DUE].into_iter().collect();
    // A hold ends by the guide's job armed for one row and time: the hold's own row, at the moment it names. The
    // one job that hears is told of the results AND the reports of the pack `tasks`: a try that ended holds
    // nothing, and a try that was given back ended with a report, not with a result.
    d.hears = vec![leaned::TASKS_RESULT, leaned::TASKS_REPORT];
    d.jobs = vec![JobDecl::new(jobs::HOLD_ENDS, When::PerArming).at_its_subject().under_power(jobs::HOLD_ENDS), JobDecl::hearing(jobs::TRY_ENDS).under_power(jobs::TRY_ENDS), JobDecl::new(jobs::STEP_DUE, When::PerArming).at_its_subject().under_power(jobs::STEP_DUE)];
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds. Six are tables of the pack's own with a reader rule: ids, states and moments, each row written from
/// the repository's row, so the view gives it only to the readers of that repository, and an erase of the
/// repository takes it. A check's LOG is content: it is a record of Memory's, in Memory's own table, written from
/// the repository's row too, so an erase reaches its words with this pack's body switched off.
fn declared_kinds() -> Vec<KindDecl> {
    let of_its_repository = |kind: Name| {
        KindDecl::new(kind.clone(), kind, Shape::Table).read_by(ReaderRule::ReadersOfSources)
    };
    let mut log = KindDecl::new(kinds::VERDICT_LOG, TABLE_RECORD, Shape::Record);
    log.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    vec![
        of_its_repository(kinds::PROPOSAL).both_stand(),
        of_its_repository(kinds::BATCH),
        of_its_repository(kinds::VERDICT),
        of_its_repository(kinds::HOLD).both_stand(),
        of_its_repository(kinds::CONTRACT),
        of_its_repository(kinds::PACE),
        log,
    ]
}

/// The verbs. Every one reads its place from the input's frame: it is called AT the repository's project.
fn declared_verbs() -> Vec<VerbDecl> {
    let fx = [EFFECT_ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &fx);
    let by = |verb: Name| Undo::ByVerb { verb };
    let step_calls = |verb: VerbDecl| verb.calling(port::CHECK, port::RUN);
    let mut declared = vec![
        write(verbs::ENTER, form::ENTER_ARGS, form::MOVED, by(verbs::WITHDRAW)),
        // A withdrawn change that a batch listed is not queued again by `queue.enter`: no verb undoes that.
        write(verbs::WITHDRAW, form::PROPOSAL_REF, form::MOVED, Undo::Unstated),
        write(verbs::HOLD_DECLARE, form::HOLD_ARGS, form::HOLD_MOVED, by(verbs::HOLD_RELEASE)),
        write(verbs::HOLD_RELEASE, form::HOLD_REF, form::HOLD_MOVED, by(verbs::HOLD_DECLARE)),
        // The Owner's way out of a hold whose declarer is gone, before the hold's own end: it releases a hold
        // whoever declared it, and its power is in no preset.
        write(verbs::HOLD_CLEAR, form::HOLD_REF, form::HOLD_MOVED, by(verbs::HOLD_DECLARE)),
        VerbDecl::read(verbs::STATUS, form::STATUS_ARGS, form::STATUS),
        // What a filler of the port reads of another tree's check: one named output, cut to the caller's view.
        VerbDecl::read(verbs::CONTRACT_OUTPUT, form::CONTRACT_OUTPUT_ARGS, form::CONTRACT_OUTPUT),
        // A landing is undone by a step that moves the head back to green (`DriveArgs::roll_back_to_green`): no
        // commit is deleted, and the changes are queued again.
        // CHOICE[MQ-8]: a roll-back to green is a pointer move by the queue under its own Grant, with no ask.
        step_calls(write(verbs::DRIVE, form::DRIVE_ARGS, form::DRIVEN, by(verbs::DRIVE))),
        // Its own power is in no preset. The head moves by the nested call of `code.pointer.advance`, which the Gate
        // judges under the caller's Grant too: a caller without `code.head.advance` moves no head.
        write(verbs::LAND_REVIEWED, form::PROPOSAL_REF, form::MOVED, by(verbs::DRIVE)),
        write(verbs::RECHECK, form::RECHECK_ARGS, form::RECHECKED, Undo::Unstated),
        write(verbs::CHECK_RECORD, form::RECORD_ARGS, form::RECORDED, Undo::Unstated),
        write(verbs::CHECK_REUSE, form::REUSE_ARGS, form::REUSED, Undo::Unstated),
        // The entry of the pack's own work: only the core calls it, as the pack's own act at the place of the
        // act that enqueued it.
        step_calls(VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::STEP, form::WORK_TRY, form::DRIVEN, classes::STANDING_GRANT_WORK, Undo::Unstated, &fx) }),
        // The entry of one guarded move of a pointer: its first inner call is the move, the same at every try.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(verbs::MOVE, form::WORK_TRY, form::DRIVEN, classes::STANDING_GRANT_WORK, Undo::Unstated, &fx) },
    ];
    for verb in &mut declared {
        verb.place = PlaceFrom::Input;
    }
    // A job is also a verb of its name: the core fires it at the hold's own place, and the body refuses a call
    // of it by hand. What it writes is set aside by declaring the hold again.
    declared.push(write(jobs::HOLD_ENDS, form::ARMED, form::HOLD_MOVED, by(verbs::HOLD_DECLARE)));
    // The pace: the job armed for the queue's own row of a repository. Its firing writes no row and enqueues the
    // repository's next step: there is nothing of it a verb could set aside, so it names no undo.
    declared.push(write(jobs::STEP_DUE, form::ARMED, form::DRIVEN, Undo::Unstated));
    // The entry that hears: only the core calls it, at the vault's level, under the pack's own Grant.
    declared.push(VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(jobs::TRY_ENDS, form::HEARD, form::HOLD_MOVED, classes::STANDING_GRANT_WORK, Undo::Unstated, &fx) });
    declared
}

/// The sixteen keys. One is risky: the network of a repository's own command.
fn declared_keys() -> Vec<KeyDecl> {
    let project = [PlaceKind::Vault, PlaceKind::Project];
    let text = |value: &str| Value::Text(value.to_owned());
    let texts = |values: &[&str]| Value::List(values.iter().map(|value| text(value)).collect());
    // No cap until one is set; the smaller cap is the stricter. The least is one: a window of no change and a review
    // of no vote are none.
    let no_cap = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .at(&project)
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let fails_on = texts(&[FAILS_ON_REMOVED_PUBLIC_NAME, FAILS_ON_CHANGED_SCHEMA, FAILS_ON_CHANGED_COMMAND_OUTPUT]);
    vec![
        // No order between two lists of checks. A check is there when somebody names it. CHOICE[MQ-5]: with no
        // fast check named a change owes none, waits for nobody and lands; with no slow check named the green
        // pointer follows the head.
        KeyDecl::new(keys::CHECKS_FAST, texts(&[]), texts(&[]), CompareRule::NotComparable).at(&project),
        KeyDecl::new(keys::CHECKS_SLOW, texts(&[]), texts(&[]), CompareRule::NotComparable).at(&project),
        // How many changes are staged in one window: the pace of the speculation. A window of `w` stages `2^w - 1`
        // paths; a change past the window waits in the next one.
        KeyDecl::new(keys::SPECULATION_WIDTH, Value::Int(SPECULATION_WIDTH), Value::Int(SPECULATION_WIDTH), CompareRule::NotComparable).at(&project),
        // The widest window. Not set: any width is taken. Once it is set, a wider one refuses the step, which names it.
        no_cap(keys::SPECULATION_WINDOW_MAX),
        // How many checks one step asks for. The next check waits and is not refused.
        KeyDecl::new(keys::CHECKS_AT_ONCE, Value::Int(CHECKS_AT_ONCE), Value::Int(CHECKS_AT_ONCE), CompareRule::NotComparable).at(&project),
        // RISKY: a repository's own command is foreign code that reads the tree it checks (a secret leaving).
        KeyDecl::new(keys::CHECK_NETWORK, text(NETWORK_NONE), text(NETWORK_NONE), CompareRule::NotComparable).at(&project).risky(),
        // Which differences of a contract fail the check: fewer named is less strict.
        KeyDecl::new(keys::CONTRACT_FAILS_ON, fails_on.clone(), fails_on, CompareRule::SupersetIsStricter).at(&project),
        KeyDecl::new(keys::PERSON_SEES_REMOVED_PUBLIC_NAME, Value::Bool(true), Value::Bool(true), CompareRule::TrueIsStricter).at(&project),
        // CHOICE[MQ-9]: `queue.review` and its two numbers are carried: the Setting exists today.
        // A value that does not read is `held`.
        KeyDecl::new(keys::REVIEW, text(REVIEW_LAND_ON_GREEN), text(REVIEW_HELD), CompareRule::NotComparable).at(&project),
        KeyDecl::new(keys::REVIEW_CRITICS, Value::Int(REVIEW_CRITICS), Value::Int(REVIEW_CRITICS), CompareRule::LargerIsStricter).at(&project),
        // The most votes one review collects. Not set: a review collects any number.
        no_cap(keys::REVIEW_VOTES),
        // The filler whose verdicts are review votes (the old vault's review policy): no default filler, and an
        // empty or unreadable value names none, so under `review` the change waits for a person.
        KeyDecl::new(keys::REVIEW_FILLER, text(""), text(""), CompareRule::NotComparable).at(&project),
        KeyDecl::new(keys::REUSE_WORLD_CHECKS, Value::Bool(false), Value::Bool(false), CompareRule::FalseIsStricter).at(&project),
        KeyDecl::new(keys::REUSE_PEER_CHECKS, text(PEER_CHECKS_PROJECT), text(PEER_CHECKS_OFF), CompareRule::NotComparable).at(&project),
        KeyDecl::new(keys::BLAME_AFTER, Value::Int(BLAME_AFTER), Value::Int(BLAME_AFTER), CompareRule::NotComparable).at(&project),
        // The wait between two steps of one repository, in milliseconds: an act that owes a step arms the job
        // `queue.step.due` for the repository's row of `queue.pace` at its own moment plus this value, and that
        // job's firing enqueues the step (`body/step.rs`, `owing_a_step`).
        KeyDecl::new(keys::DRIVE_EVERY, Value::Int(DRIVE_EVERY_MS), Value::Int(DRIVE_EVERY_MS), CompareRule::NotComparable).at(&project),
    ]
}

/// A member enters a change, takes back a change of their own (`queue.withdraw` refuses anyone but the one who
/// entered it), reads the queue, and reads a check's named output (a filler's nested read inside a member's act).
/// Every other verb is held by the Owner or under a Grant that names it: `queue.recheck` makes a verdict stand for
/// nothing, a hold orders other people's changes, and a recorded check is a run's.
fn role_presets() -> Vec<RolePreset> {
    vec![RolePreset { role: roles::MEMBER, powers: vec![verbs::ENTER, verbs::WITHDRAW, verbs::STATUS, verbs::CONTRACT_OUTPUT] }]
}
