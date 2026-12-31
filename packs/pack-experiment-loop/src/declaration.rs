//! The declaration of the experiment loop: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, axis, effects, keys, kinds, target, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, PortDecl, PortOperation,
    Reach, RolePreset, Undo, VerbDecl, Version, act_power_name,
};

pub const VERSION: Version = Version::new(0, 8, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The read of the pack `codemode` a program runs through.
const CODE_VIEW: Name = Name::new("codemode.view");

/// One hour in milliseconds: the default cadence of the pack's own job.
pub const ADVANCE_EVERY_MS: u64 = 3_600_000;
/// A sealed held-out cohort serves once, then serves no more (design choice 4: a served cohort retires).
pub const COHORT_RETIRE_AFTER: i64 = 1;
/// Families of sources below which a verdict is unknown (old `MIN_FAMILIES`, the paired estimate).
pub const CONFIRM_MIN_FAMILIES: i64 = 10;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    // CHOICE[exp-3]: dominance, the statistics and the exposure rule are fixed code.
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = [
        effects::CAMPAIGN_ROWS,
        effects::CASE_ROWS,
        effects::VERDICT_ROWS,
    ]
    .into_iter()
    .map(|name| EffectDecl {
        name,
        guarded: false,
    })
    .collect();
    let inside = |operation: Name, request: Name, answer: Name| {
        PortOperation::new(operation, Reach::Inside, request, answer)
    };
    d.ports_offered = vec![
        PortDecl::new(target::PORT, form::MAKE_REQUEST, form::MADE)
            .with(inside(target::MAKE, form::MAKE_REQUEST, form::MADE))
            .with(inside(target::RUN, form::RUN_REQUEST, form::RAN))
            .with(inside(
                target::COMPARE,
                form::COMPARE_REQUEST,
                form::COMPARE_BYTES,
            )),
        PortDecl::new(axis::PORT, form::AXIS_REQUEST, form::AXIS_VALUE).with(inside(
            axis::VALUE,
            form::AXIS_REQUEST,
            form::AXIS_VALUE,
        )),
    ];
    d.verbs = declared_verbs();
    d.forms = crate::forms::preview_merge_forms();
    d.keys = declared_keys();
    d.act_powers = vec![ActPowerDecl::open(verbs::CASES_AUDIT)];
    // The job on its period, and sooner on a heard candidate or verdict of the pack's own.
    d.hears = vec![kinds::CANDIDATE, kinds::VERDICT];
    d.jobs = vec![
        JobDecl::new(verbs::ADVANCE, When::Setting(keys::ADVANCE_EVERY))
            .on_the_home_machine()
            .may_be_taken_again(),
        JobDecl::hearing(verbs::HEARD).under_power(verbs::HEARD),
    ];
    d.words.receipt_words = words::RECEIPTS.to_vec();
    d.words.error_words = words::ERRORS.to_vec();
    d.words.role_presets = role_presets();
    // The Grant it asks for itself: its job, the two scoring acts and the trade-off the job makes as nested calls
    // (CHOICE[exp-3]: the scoring on held-out cases is the pack's own act under its own Grant), and the core's read power, under which
    // a filler's entry reads the case and the version it is handed. And two verbs of the pack `tasks` its body
    // calls for the ask of a trade-off (`tasks.ask`, made once under the pack's own key, and the read `tasks.get`
    // of that ask's settlement by its id): every holder on the way of a nested call holds the verb's power. No
    // list of asks is read. And the read of the offers and the unkept free attempt of the pack `model`, which a
    // target's run over a model seat asks under a measure or a confirm (the loop is a holder on its way); the free
    // attempt SENDS the run's request (the case) to the model's filler. No paid attempt, no kept answer, no walk
    // (`model.generate` and its kin). And the two reads of the pack `train`, by which a target's run over a trained
    // version finds what its test measured. And the read a program runs through, for a target whose version holds a
    // program: a search plan of the pack `recall`.
    d.grant_asked.powers = [
        verbs::ADVANCE,
        verbs::HEARD,
        verbs::EXPOSE,
        verbs::CONFIRM,
        verbs::TRADEOFF,
        verbs::OUTPUT_DIGEST,
        verbs::RUN_KEEP,
        powers::READ,
        crate::tasks_forms::ASK,
        crate::tasks_forms::GET,
        CODE_VIEW,
    ]
    .into_iter()
    .chain(crate::model::RUN_POWERS)
    .chain(crate::train::RUN_POWERS)
    .collect();
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    // What a caller WROTE goes to Memory: the names of a goal's axes are ONE record, written from the campaign's row.
    // Every other kind is a plain table of the pack's own: ids, hashes, counts, states and moments. A campaign names
    // the goal and the thing as its sources, a cohort and a family name the thing, a case names its source row: each
    // is shown only to a reader of those rows and goes with their erase. What is keyed under a campaign (its
    // candidates and verdicts) and under a cohort (its cases and exposures) goes with it. A pick names the goal as
    // its source: it is the goal's preference. A kept run is keyed under its campaign and names its case's source.
    let table = |kind: Name| KindDecl::new(kind.clone(), kind, Shape::Table);
    let mut campaign = table(kinds::CAMPAIGN).read_by(ReaderRule::ReadersOfSources);
    campaign.erased_with = vec![
        kinds::BUDGET,
        kinds::ARCHIVE_SPEC,
        kinds::ARCHIVE_ENTRY,
        kinds::VISUAL_PREVIEW,
        kinds::CANDIDATE,
        kinds::VERDICT,
        kinds::WAITING,
        kinds::GOAL_AXES_AT,
        kinds::RUN,
        kinds::EXPOSURE,
    ];
    let mut cohort = table(kinds::CASES).read_by(ReaderRule::ReadersOfSources);
    cohort.erased_with = vec![kinds::CASE, kinds::EXPOSURE, kinds::FLAG, kinds::WAITING];
    let goal_axes = KindDecl::new(
        kinds::GOAL_AXES,
        core_pack_api::rows::memory::TABLE_RECORD,
        Shape::Record,
    );
    // A candidate and a verdict are told to a pack that hears them: read by anyone in the campaign's place.
    let heard = |kind: Name| table(kind).read_by(ReaderRule::AnyoneInThePlace);
    // A family's purpose is kept on purpose after its cases went: it holds ids and a purpose, and a family whose
    // held-out cases were erased must not come back as development cases. It goes with the thing it is a family for.
    let from_sources = |kind: Name| table(kind).read_by(ReaderRule::ReadersOfSources);
    vec![
        campaign.both_stand(),
        from_sources(kinds::BUDGET),
        from_sources(kinds::ARCHIVE_SPEC),
        from_sources(kinds::ARCHIVE_ENTRY),
        // Preview metadata is private to the pack. Only its read may show it, after both lookups.
        table(kinds::VISUAL_PREVIEW),
        table(kinds::MERGE_PROPOSAL).read_by(ReaderRule::AnyoneInThePlace),
        goal_axes,
        table(kinds::GOAL_AXES_AT),
        heard(kinds::CANDIDATE),
        cohort.both_stand(),
        from_sources(kinds::CASE).both_stand(),
        from_sources(kinds::FLAG),
        from_sources(kinds::FAMILY),
        from_sources(kinds::SOURCE),
        table(kinds::EXPOSURE),
        heard(kinds::VERDICT).both_stand(),
        from_sources(kinds::PICK),
        table(kinds::WAITING),
        from_sources(kinds::RUN),
    ]
}

fn declared_verbs() -> Vec<VerbDecl> {
    let campaign_rows = [effects::CAMPAIGN_ROWS];
    let case_rows = [effects::CASE_ROWS];
    let verdict_rows = [effects::VERDICT_ROWS];
    let pass_rows = [
        effects::CASE_ROWS,
        effects::VERDICT_ROWS,
        effects::CAMPAIGN_ROWS,
    ];
    let by = |verb: Name| Undo::ByVerb { verb };
    let makes = |verb: VerbDecl| {
        verb.calling(target::PORT, target::MAKE)
            .calling(target::PORT, target::COMPARE)
    };
    let scores = |verb: VerbDecl| {
        verb.calling(target::PORT, target::RUN)
            .calling(axis::PORT, axis::VALUE)
    };
    vec![
        // A close ends a campaign; an open that names the closed one in `replaces` takes it up again.
        VerbDecl::write(
            verbs::OPEN,
            form::OPEN_ARGS,
            form::CAMPAIGN_STATE,
            REVERSIBLE_WORK,
            by(verbs::CLOSE),
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::CLOSE,
            form::CAMPAIGN_REF,
            form::CAMPAIGN_STATE,
            REVERSIBLE_WORK,
            by(verbs::OPEN),
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::BUDGET_SET,
            form::BUDGET_SET_ARGS,
            form::BUDGET_STATE,
            REVERSIBLE_WORK,
            by(verbs::BUDGET_SET),
            &campaign_rows,
        ),
        VerbDecl::read(verbs::BUDGET_GET, form::CAMPAIGN_REF, form::BUDGET_SHOWN),
        VerbDecl::write(
            verbs::ARCHIVE_CONFIGURE,
            form::ARCHIVE_CONFIGURE_ARGS,
            form::ARCHIVE_CONFIGURE_DONE,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::ARCHIVE_RECORD,
            form::ARCHIVE_RECORD_ARGS,
            form::ARCHIVE_RECORDED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &campaign_rows,
        ),
        VerbDecl::read(verbs::ARCHIVE_READ, form::CAMPAIGN_REF, form::ARCHIVE_VIEW),
        VerbDecl::write(
            verbs::PREVIEW_PUT,
            form::PREVIEW_PUT_ARGS,
            form::CANDIDATE_REF,
            REVERSIBLE_WORK,
            by(verbs::PREVIEW_PUT),
            &campaign_rows,
        ),
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::read(verbs::PREVIEW_READ, form::CANDIDATE_REF, form::PREVIEW_READ)
        },
        VerbDecl::write(
            verbs::MERGE_PROPOSE,
            form::MERGE_PROPOSE_ARGS,
            form::MERGE_PROPOSAL_SEEN,
            REVERSIBLE_WORK,
            by(verbs::MERGE_DECIDE),
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::MERGE_DECIDE,
            form::MERGE_DECIDE_ARGS,
            form::MERGE_PROPOSAL_SEEN,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &campaign_rows,
        ),
        VerbDecl {
            answer_not_kept: true,
            ..VerbDecl::read(
                verbs::MERGE_READ,
                form::MERGE_PROPOSAL_REF,
                form::MERGE_READ,
            )
        },
        makes(VerbDecl::write(
            verbs::FORK,
            form::FORK_ARGS,
            form::CANDIDATE_STATE,
            REVERSIBLE_WORK,
            by(verbs::PRUNE),
            &campaign_rows,
        )),
        makes(VerbDecl::write(
            verbs::WEAVE,
            form::WEAVE_ARGS,
            form::CANDIDATE_STATE,
            REVERSIBLE_WORK,
            by(verbs::PRUNE),
            &campaign_rows,
        )),
        // A later measure stands in place of this one.
        scores(VerbDecl::write(
            verbs::MEASURE,
            form::SCORE_ARGS,
            form::MEASURED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &campaign_rows,
        )),
        VerbDecl::write(
            verbs::READY,
            form::CANDIDATE_REF,
            form::CANDIDATE_STATE,
            REVERSIBLE_WORK,
            by(verbs::PRUNE),
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::PRUNE,
            form::CANDIDATE_MARK,
            form::CANDIDATE_STATE,
            REVERSIBLE_WORK,
            by(verbs::READY),
            &campaign_rows,
        ),
        VerbDecl::write(
            verbs::MARK_INVALID,
            form::CANDIDATE_MARK,
            form::CANDIDATE_STATE,
            REVERSIBLE_WORK,
            by(verbs::READY),
            &campaign_rows,
        ),
        // Cases that were shown stay shown.
        VerbDecl::write(
            verbs::EXPOSE,
            form::SCORE_ARGS,
            form::EXPOSED,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &case_rows,
        ),
        scores(VerbDecl::write(
            verbs::CONFIRM,
            form::SCORE_ARGS,
            form::CONFIRMED,
            REVERSIBLE_WORK,
            by(verbs::VERDICT_VOID),
            &[effects::VERDICT_ROWS, effects::CAMPAIGN_ROWS],
        )),
        // A later row voids one verdict and the first stays. Nothing takes a void back: a confirm said again
        // answers the void verdict, and one on a fresh cohort writes another verdict beside it.
        VerbDecl::write(
            verbs::VERDICT_VOID,
            form::VERDICT_REF,
            form::CONFIRMED,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &verdict_rows,
        ),
        VerbDecl::read(verbs::VERDICT_GET, form::VERDICT_ASK, form::VERDICTS),
        // The scoring's own read of an output's row; the body answers no caller but the pack's own body.
        VerbDecl::read(verbs::OUTPUT_DIGEST, form::OUTPUT_REF, form::OUTPUT_DIGEST),
        // One run of the filler, kept by a commit of its own: a measure or a confirm that is cut keeps the runs
        // it made. The body answers no caller but the pack's own body. A later run of the case stands beside it.
        VerbDecl::write(
            verbs::RUN_KEEP,
            form::RUN_KEEP_ARGS,
            form::RUN_KEPT,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &case_rows,
        )
        .calling(target::PORT, target::RUN),
        // A later cohort replaces one; a seal and a retirement are not taken back.
        VerbDecl::write(
            verbs::CASES_AUTHOR,
            form::AUTHOR_ARGS,
            form::COHORT_STATE,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &case_rows,
        ),
        VerbDecl::write(
            verbs::CASES_SEAL,
            form::COHORT_REF,
            form::COHORT_STATE,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &case_rows,
        ),
        VerbDecl::write(
            verbs::CASES_RETIRE,
            form::COHORT_REF,
            form::COHORT_STATE,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &case_rows,
        ),
        VerbDecl::read(verbs::CASES_GET, form::COHORT_REF, form::COHORT_SHOWN),
        VerbDecl::read(verbs::CASES_AUDIT, form::COHORT_REF, form::CUT_AUDIT_SHOWN),
        VerbDecl::read(verbs::SELECT, form::CAMPAIGN_REF, form::SELECTION),
        // A later pick stands beside this one.
        VerbDecl::write(
            verbs::PICK_RECORD,
            form::PICK_ARGS,
            form::PICKED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &verdict_rows,
        ),
        // A pick is kept.
        VerbDecl::write(
            verbs::TRADEOFF,
            form::VERDICT_REF,
            form::TRADEOFF_SETTLED,
            REVERSIBLE_WORK,
            Undo::OneWay,
            &verdict_rows,
        ),
        // The job's act: it exposes, confirms and starts a trade-off by nested calls of the verbs above.
        VerbDecl::write(
            verbs::ADVANCE,
            form::ADVANCE_ARGS,
            form::ADVANCED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &pass_rows,
        ),
        // The entry that hears: only the core calls it, under the pack's own Grant.
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                verbs::HEARD,
                form::HEARD,
                form::ADVANCED,
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &pass_rows,
            )
        },
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    // Every key is read by the job or by a verb the job calls, which run at the vault: each sits at the vault alone.
    // Every key is NORMAL (the brief's ruling (a)): money is guarded by the line's hold and the route by the model
    // verb, both of the core.
    let vault = [PlaceKind::Vault];
    let int = |name: Name, n: i64, rule: CompareRule| {
        KeyDecl::new(name, Value::Int(n), Value::Int(n), rule).at(&vault)
    };
    // A cap nobody set is no cap: one pass takes every step it finds, one call every case it is handed. The least is
    // one: a pass of no step and a call of no case do nothing.
    let cap = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(1),
            CompareRule::SmallerIsStricter,
        )
        .at(&vault)
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let hourly = Trigger::Every {
        period_ms: ADVANCE_EVERY_MS,
        first: None,
    }
    .to_value();
    vec![
        KeyDecl::new(
            keys::ADVANCE_EVERY,
            hourly.clone(),
            hourly,
            CompareRule::NotComparable,
        )
        .at(&vault)
        .on_change(ChangeHook {
            jobs_armed_again: vec![verbs::ADVANCE],
            waits_cleared: Vec::new(),
        }),
        int(
            keys::COHORT_RETIRE_AFTER,
            COHORT_RETIRE_AFTER,
            CompareRule::SmallerIsStricter,
        ),
        int(
            keys::CONFIRM_MIN_FAMILIES,
            CONFIRM_MIN_FAMILIES,
            CompareRule::NotComparable,
        ),
        cap(keys::PASS_MAX_STEPS),
        cap(keys::PASS_MAX_ROOTS),
        cap(keys::CASES_AUTHORING_MAX_CANDIDATES),
        // The near-copy audit of a cut: today's threshold and shingle size (old `eval_set/cut_audit.rs`).
        int(
            keys::CASES_NEAR_COPY_THRESHOLD,
            i64::from(crate::case_cut_audit::THRESHOLD_PER_MILLE),
            CompareRule::NotComparable,
        ),
        int(
            keys::CASES_SHINGLE_SIZE,
            crate::case_cut_audit::SHINGLE_SIZE as i64,
            CompareRule::NotComparable,
        ),
    ]
}

/// A steward holds the campaign's work and the cases; an admin also exposes, confirms and voids, and reads what a
/// cut's audit computed across the seal. Every holder reads.
fn role_presets() -> Vec<RolePreset> {
    let reads = [
        verbs::VERDICT_GET,
        verbs::CASES_GET,
        verbs::SELECT,
        verbs::BUDGET_GET,
        verbs::ARCHIVE_READ,
        verbs::PREVIEW_READ,
        verbs::MERGE_READ,
    ];
    let steward: Vec<Name> = reads
        .iter()
        .cloned()
        .chain([
            verbs::OPEN,
            verbs::CLOSE,
            verbs::BUDGET_SET,
            verbs::ARCHIVE_CONFIGURE,
            verbs::ARCHIVE_RECORD,
            verbs::PREVIEW_PUT,
            verbs::MERGE_PROPOSE,
            verbs::FORK,
            verbs::WEAVE,
            verbs::MEASURE,
            verbs::OUTPUT_DIGEST,
            verbs::RUN_KEEP,
            verbs::READY,
            verbs::PRUNE,
            verbs::MARK_INVALID,
        ])
        .chain([
            verbs::CASES_AUTHOR,
            verbs::CASES_SEAL,
            verbs::CASES_RETIRE,
            verbs::PICK_RECORD,
        ])
        .collect();
    let admin: Vec<Name> = steward
        .iter()
        .cloned()
        .chain([
            verbs::EXPOSE,
            verbs::CONFIRM,
            verbs::VERDICT_VOID,
            verbs::TRADEOFF,
            verbs::MERGE_DECIDE,
            verbs::ADVANCE,
            verbs::CASES_AUDIT,
            act_power_name(verbs::CASES_AUDIT.as_str()).expect("experiment.power.cases.audit"),
        ])
        .collect();
    vec![
        RolePreset {
            role: roles::MEMBER,
            powers: reads.to_vec(),
        },
        RolePreset {
            role: roles::DELEGATE,
            powers: reads.to_vec(),
        },
        RolePreset {
            role: roles::STEWARD,
            powers: steward,
        },
        RolePreset {
            role: roles::ADMIN,
            powers: admin,
        },
    ]
}
