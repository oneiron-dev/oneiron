//! The declaration of the heal pack: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{EFFECT_ROWS, PACK, heard, jobs, keys, kinds, purposes, receipts, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, ReaderRule, Shape, Travel};
use core_pack_api::{BodyForm, Callers, Declaration, EffectDecl, FileDecl, GrantAsked, RolePreset, Undo, VerbDecl, Version, Words};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The text for models: what a diagnostic, a case, an issue and a repair are.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Today's values, the defaults of the keys (the brief's section 2; the old constants it names).
pub mod defaults {
    /// The cadence of `heal.detect` and `heal.prove`: once a day (the old scheduled sweep).
    pub const DETECT_EVERY_MS: u64 = 86_400_000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[S1-Q3]: a compiled body (the fixed rules and the test of the automatic arm are fixed code).
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    // CHOICE[heal-4]: the fixed rules and the proof are this pack's jobs with no agent woken.
    d.jobs = vec![
        JobDecl::new(jobs::DETECT, When::Setting(keys::DETECT_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::new(jobs::PROVE, When::Setting(keys::DETECT_EVERY)).on_the_home_machine().may_be_taken_again(),
        JobDecl::hearing(jobs::CASE_OPEN).under_power(jobs::CASE_OPEN),
    ];
    d.hears = vec![heard::TASKS_RESULT];
    d.words = Words {
        purposes: purposes::ALL.iter().map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name")).collect(),
        receipt_words: receipts::ALL.to_vec(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The Grant the pack asks for itself: its jobs and its entry that hears, the core's read of the rows they read,
    // the read of the heard result's task, and `tasks.ask` for a case handed to a person (every holder on the way
    // narrows an inner call: a person's `heal.case.hand` reaches `tasks.ask` only when this Grant holds it too).
    // NAMES[agent-dispatch]: `dispatch.wake` joins this Grant when that pack stands in the build (a build refuses a
    // power no pack in it declares); until then no case wakes anyone (sentence 2, NOT PASSED).
    d.grant_asked = GrantAsked { powers: [jobs::DETECT, jobs::PROVE, jobs::CASE_OPEN, crate::calls::TASKS_GET, crate::calls::TASKS_ASK, powers::READ].into_iter().collect() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// The kinds, in the brief's shapes. The case and the issue are Memory's Entities; the diagnostic and the label are
/// Memory's Records and the repair an Entity, each written from the rows it is kept under (a case, an issue, the
/// actor it names, the finding, the link): a reader not shown those rows is shown none of it, and their erase takes it.
/// Nothing of a record is written again: a close, a later label and a settle are later rows beside the first.
fn declared_kinds() -> Vec<KindDecl> {
    let memory = |name: Name, table: Name, shape: Shape| {
        let mut kind = KindDecl::new(name, table, shape);
        kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        kind
    };
    let case = memory(kinds::CASE, TABLE_ENTITY, Shape::Entity { document: None });
    let mut issue = memory(kinds::ISSUE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    issue.indexed = Indexed { words: true, vector: false, graph: false };
    // CHOICE[heal-6]: a diagnostic stays on the machine that observed it; a second machine reads it through the list.
    let mut diagnostic = memory(kinds::DIAGNOSTIC, TABLE_RECORD, Shape::Record);
    diagnostic.travel = Travel::StaysOnOneMachine { reason: "a diagnostic is read on the machine that observed it (design choice 6)".into() };
    let repair = memory(kinds::REPAIR, TABLE_ENTITY, Shape::Entity { document: None });
    let label = memory(kinds::LABEL, TABLE_RECORD, Shape::Record);
    // The lead's ruling on HEAL-RECORD-OF-ACTOR: a finding about a person or an agent stays a row under that one's id
    // (it goes with their erase), read by the readers of the case it is kept under, else of its place's anchor.
    let mut of_actor = KindDecl::new(kinds::DIAGNOSTIC_OF_ACTOR, kinds::DIAGNOSTIC_OF_ACTOR, Shape::Table).goes_with(&[Name::new("people.person")]).read_by(ReaderRule::ReadersOfSources);
    of_actor.travel = Travel::StaysOnOneMachine { reason: "a diagnostic is read on the machine that observed it (design choice 6)".into() };
    let place = KindDecl::new(kinds::PLACE, kinds::PLACE, Shape::Table).read_by(ReaderRule::AnyoneInThePlace);
    vec![diagnostic, of_actor, place, case.both_stand(), issue.both_stand(), repair, label]
}

/// The verbs. Every one acts at the call's place and reaches the one effect `heal.rows`; none reaches a guarded
/// effect, none erases or rewrites, none touches a Grant, a roster or a key (sentence 9).
fn declared_verbs() -> Vec<VerbDecl> {
    let write = |name: Name, input: Name, output: Name, undo: Undo| VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, undo, &[EFFECT_ROWS]);
    let by = |verb: Name| Undo::ByVerb { verb };
    let read = VerbDecl::read;
    vec![
        write(verbs::OBSERVE, form::OBSERVE_ARGS, form::OBSERVED, by(verbs::DIAGNOSTIC_CLOSE)),
        // A later diagnostic stands beside a closed one: the close names no way back.
        write(verbs::DIAGNOSTIC_CLOSE, form::DIAGNOSTIC_REF, form::DIAGNOSTIC_CLOSED, Undo::Unstated),
        write(verbs::REPORT, form::REPORT_ARGS, form::REPORTED, by(verbs::ISSUE_CLOSE)),
        write(verbs::REPORT_BLOCKED, form::BLOCKED_ARGS, form::REPORTED, by(verbs::ISSUE_CLOSE)),
        // A closed issue is not opened again: a new report follows it (`ReportArgs::follows`). The reporter
        // withdraws (`close`); a diagnoser closes it as no fault (`dismiss`), a power apart from the reporter's.
        write(verbs::ISSUE_CLOSE, form::ISSUE_REF, form::ISSUE_MOVED, by(verbs::REPORT)),
        write(verbs::ISSUE_DISMISS, form::ISSUE_REF, form::ISSUE_MOVED, by(verbs::REPORT)),
        // A later note stands over the earlier one.
        write(verbs::CASE_NOTE, form::CASE_NOTE_ARGS, form::CASE_MOVED, Undo::Unstated),
        // The ask it makes is a row of `tasks`, withdrawn there (`tasks.ask.withdraw`); no verb of this pack takes a
        // hand back, so it names none (the brief's ByVerb `heal.case.reopen` reopens only a closed case).
        write(verbs::CASE_HAND, form::CASE_HAND_ARGS, form::CASE_MOVED, Undo::Unstated),
        write(verbs::CASE_CLOSE, form::CASE_REF, form::CASE_MOVED, by(verbs::CASE_REOPEN)),
        write(verbs::CASE_REOPEN, form::CASE_REF, form::CASE_MOVED, by(verbs::CASE_CLOSE)),
        // The settle that declines a repair is not its proposer's: the author of a link cannot run it, so the link
        // names no undo of its own.
        write(verbs::REPAIR_LINK, form::REPAIR_LINK_ARGS, form::REPAIR_MOVED, Undo::Unstated),
        // A later settle sets an applied repair aside (declined, reverted); a declined one stays declined: no verb
        // undoes every settle, so it names none.
        write(verbs::REPAIR_SETTLE, form::REPAIR_SETTLE_ARGS, form::REPAIR_MOVED, Undo::Unstated),
        // It writes compensating acts: one way.
        write(verbs::REVERT_RUN, form::REVERT_ARGS, form::REVERTED, Undo::OneWay),
        // A later label stands over the earlier one.
        write(verbs::LABEL, form::LABEL_ARGS, form::LABELLED, Undo::Unstated),
        read(verbs::CASE_GET, form::CASE_REF, form::CASE_SEEN),
        read(verbs::DIAGNOSTICS_LIST, form::DIAGNOSTICS_ARGS, form::DIAGNOSTICS),
        read(verbs::ISSUES_LIST, form::ISSUES_ARGS, form::ISSUES),
        read(verbs::RESIDUE, form::RESIDUE_ARGS, form::RESIDUE),
        read(verbs::FAILURES_REVIEW, form::REVIEW_ARGS, form::FAILURE_GROUPS),
        // The jobs: each a verb of its name. What they write is set aside by a later row (a close, a reopen).
        write(jobs::DETECT, form::JOB_ARGS, form::JOB_DONE, by(verbs::DIAGNOSTIC_CLOSE)),
        write(jobs::PROVE, form::JOB_ARGS, form::JOB_DONE, Undo::Unstated),
        // The entry that hears a try's end: only the core calls it; never held, no guarded effect.
        VerbDecl { callers: Callers::CoreOnly, ..VerbDecl::write(jobs::CASE_OPEN, form::HEARD, form::JOB_DONE, classes::STANDING_GRANT_WORK, Undo::Unstated, &[EFFECT_ROWS]) },
    ]
}

/// The Setting keys: only a key some code reads. `heal.detect.every` is read by Schedule to fire the two jobs; it is
/// NORMAL and sits at the vault. The brief's other twelve keys (the window, the four rule bounds, the three of the
/// typed question, the case's count and route, the proof's clean windows, and the RISKY `heal.auto`) are declared
/// with the code that reads them (HEAL-UNREAD-KEYS; their needs are on the names page).
fn declared_keys() -> Vec<KeyDecl> {
    let daily = Trigger::Every { period_ms: defaults::DETECT_EVERY_MS, first: None }.to_value();
    vec![KeyDecl::new(keys::DETECT_EVERY, daily.clone(), daily, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![jobs::DETECT, jobs::PROVE], waits_cleared: Vec::new() })]
}

/// Who gets the pack's verbs (the brief's section 2): a Guest and a Member file and close their own reports and read;
/// a Steward also observes, notes, hands and links; an Admin also reverts, labels, settles, closes and reopens. The
/// Owner holds every power. An agent's Grant (delegate) is what a Steward holds: a diagnoser observes and links.
fn role_presets() -> Vec<RolePreset> {
    let base: Vec<Name> = [verbs::REPORT, verbs::REPORT_BLOCKED, verbs::ISSUE_CLOSE].into_iter().chain(verbs::READS.iter().cloned()).collect();
    let steward: Vec<Name> = base.iter().cloned().chain([verbs::OBSERVE, verbs::DIAGNOSTIC_CLOSE, verbs::ISSUE_DISMISS, verbs::CASE_NOTE, verbs::CASE_HAND, verbs::REPAIR_LINK]).collect();
    let admin: Vec<Name> = steward.iter().cloned().chain([verbs::REVERT_RUN, verbs::LABEL, verbs::REPAIR_SETTLE, verbs::CASE_CLOSE, verbs::CASE_REOPEN]).collect();
    vec![
        RolePreset { role: roles::GUEST, powers: base.clone() },
        RolePreset { role: roles::MEMBER, powers: base },
        RolePreset { role: roles::STEWARD, powers: steward.clone() },
        RolePreset { role: roles::DELEGATE, powers: steward },
        RolePreset { role: roles::ADMIN, powers: admin },
    ]
}
