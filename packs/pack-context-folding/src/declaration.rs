//! The declaration of context folding: everything the core carries it by. Data only.

use crate::forms::names as form;
use crate::{PACK, board, effects, hub, keys, kinds, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{powers, roles};
use core_pack_api::decls::schedule::{JobDecl, LapseAfter, Trigger, When};
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, PlaceKind, Value, ValueType};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, ReaderRule, Shape};
use core_pack_api::{
    ActPowerDecl, BodyForm, Callers, Declaration, EffectDecl, FileDecl, RolePreset, Undo, VerbDecl,
    Version, WorkDecl, act_power_name, shipped_texts,
};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 8, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");
/// The writer's instructions as the pack ships them. The JSON request includes the span's turns,
/// the pins and the summary budget, but not the agent's note. It uses the instructions in force
/// (`CoreCalls::text_in_force`). The reply is one JSON object with exactly `from`, `through`
/// and `summary`.
pub const WRITER_TEXT: &str = include_str!("../WRITER.md");
/// The path they are declared under.
pub const WRITER_FILE: &str = "WRITER.md";

/// Today's tries of one pass (old `compaction/gate.rs`, `CheckPolicy::default`).
pub const TRIES: i64 = 3;
/// Today's newest steps that stay raw.
pub const HOT_STEPS: i64 = 2;
/// Today's hard pressure: the window full, in percent of the model's window (old `compaction/driver/mod.rs`).
pub const PRESSURE_HARD_PERCENT: i64 = 100;
/// The old margin law's floor: no log folds below half its window (old `COMPACT_AT_FLOOR_FRACTION`).
pub const PRESSURE_SOFT_FLOOR_PERCENT: i64 = 50;
/// The soft fold's threshold as the pack ships it (`fold.pressure.soft`, good defaults B13): 75 percent of the window.
pub const PRESSURE_SOFT_DEFAULT_PERCENT: i64 = 75;
/// Today's share of the window a summary may take, in percent (old `DEFAULT_SUMMARY_BUDGET_FRACTION` 0.25).
pub const SUMMARY_SHARE_PERCENT: i64 = 25;
/// Today's lead of the idle check before the provider's expiry (old `idle_fold/horizon.rs`).
pub const IDLE_LEAD_MS: i64 = crate::idle_rule::CALL_BEFORE_EXPIRY_MS as i64;
/// Today's cold Keep: none (the old code at the ported commit has no Keep with too little data; #9013 sets it).
pub const IDLE_COLD_KEEP_MS: i64 = 0;
/// Today's cadence of the return estimates: weekly (old `idle_fold/returns.rs`).
pub const IDLE_REBUILD_EVERY_MS: u64 = crate::idle_rule::REBUILD_EVERY_SECS * 1000;
/// Today's carried references of one summary (old `compaction/carry.rs`).
pub const CARRY_REFS: i64 = crate::request_seal::MAX_CARRIED_REFS as i64;

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // The one text a request carries, which a vault may fork (`documents.edit` by pack and path).
    let (text, preset) = shipped_texts(kinds::TEXT, &[WRITER_FILE]);
    d.kinds = declared_kinds();
    d.kinds.push(text);
    d.definitions = vec![preset];
    d.effects = [effects::RUN_ROWS, effects::EPOCH_ROWS]
        .into_iter()
        .map(|name| EffectDecl {
            name,
            guarded: false,
        })
        .collect();
    d.verbs = declared_verbs();
    d.keys = declared_keys();
    d.jobs = vec![
        // One deadline for each parked run, `fold.idle.lead_ms` before its provider cache ends; late, it lapses after
        // the lead. NEED[ARM-LAPSE-KEY]: a body's arming hands Schedule no value in force (`arm_about`), so a lapse by
        // the key is refused `schedule.no_value_in_force`: it lapses after today's lead until the core hands it.
        JobDecl::new(verbs::IDLE_CHECK, When::PerArming)
            .at_its_subject()
            .under_power(verbs::IDLE_CHECK)
            .lapse_after(LapseAfter::Fixed {
                ms: IDLE_LEAD_MS as u64,
            }),
        // The return estimates, made again from the waits of this machine.
        JobDecl::new(verbs::IDLE_REBUILD, When::Setting(keys::IDLE_REBUILD_EVERY))
            .may_be_taken_again(),
    ];
    // CHOICE[FOLD-1]: a summary is owed work; below the hard threshold the turn goes on.
    // A try whose writer's call is held ends `gate.work_entry_guarded`; the next try finds the same held act.
    d.work = vec![
        WorkDecl::new(verbs::WRITE).may_be_taken_again(&[Name::new("gate.work_entry_guarded")]),
    ];
    d.hears = vec![crate::loop_step::STEP];
    d.ports_filled = vec![board::SECTION];
    d.words.receipt_words = words::RECEIPTS.to_vec();
    d.words.error_words = words::ERRORS.to_vec();
    // An agent (a member's role) holds every verb a person may call, for its own runs.
    let own = [
        verbs::WINDOW,
        verbs::MARK,
        verbs::UNMARK,
        verbs::PACKET_PUT,
        verbs::COMPACT,
        verbs::STUB_PUT,
        verbs::UNFOLD,
        verbs::IDLE_NOTE,
        verbs::LIST,
        verbs::DESCRIBE,
        verbs::OUTPUT_READ,
        verbs::SURF,
    ];
    let run_writes = [
        verbs::MARK,
        verbs::UNMARK,
        verbs::STUB_PUT,
        verbs::UNFOLD,
        verbs::COMPACT,
        verbs::IDLE_NOTE,
        verbs::PACKET_PUT,
    ];
    // A fence is proved with a read under the caller's own Grant.
    d.runs_caller_program = run_writes.iter().cloned().chain([verbs::OUTPUT_READ]).collect();
    d.act_powers = run_writes.iter().cloned().map(ActPowerDecl::open).collect();
    // A member and a delegate (the resident agent's role) hold the same fold verbs for their own runs.
    let fold_powers: Vec<Name> = own
        .into_iter()
        .chain(
            run_writes
                .iter()
                .map(|v| act_power_name(v.as_str()).expect("fold act power")),
        )
        .collect();
    d.words.role_presets = [roles::MEMBER, roles::DELEGATE]
        .map(|role| RolePreset {
            role,
            powers: fold_powers.clone(),
        })
        .to_vec();
    // The Grant it asks for itself: its work, its jobs, its filler's entry, the board's fold, and the core's read
    // (a filler's entry and a job are shown no row of Memory's without it).
    // The writer's call is the hub's: the call and the inner verbs its walk calls inside this pack's act.
    d.grant_asked.powers = [
        verbs::WRITE,
        verbs::LAND,
        verbs::IDLE_CHECK,
        verbs::IDLE_REBUILD,
        verbs::SECTION_FILL,
        board::FRAME_FOLD,
        powers::READ,
        hub::GENERATE_UNKEPT,
        hub::BIND,
        hub::OFFERS,
        hub::ATTEMPT_FREE_UNKEPT,
    ]
    .into_iter()
    .collect();
    d.files = vec![
        FileDecl::of("PACK.md", PACK_TEXT),
        FileDecl::of(WRITER_FILE, WRITER_TEXT.as_bytes()),
    ];
    d
}

fn declared_kinds() -> Vec<KindDecl> {
    let entity = |name: Name| {
        let mut kind = KindDecl::new(
            name,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        kind.indexed.words = true;
        kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
        kind
    };
    vec![
        // An epoch and a packet name every row they were written from: an erase of one takes their words.
        entity(kinds::EPOCH),
        entity(kinds::PACKET),
        // A run's ledger: spans, kinds and the agent's notes; given only to a reader of every turn it names. The
        // brief's section 3: the run's ledger, its stubs and its waits stay on the machine of the run.
        KindDecl::new(kinds::PENDING, kinds::PENDING, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources)
            .stays_on_one_machine(ON_THE_RUNS_MACHINE),
        // One fold's stub, derived from the folded turns: given only to a reader of all of them; an erase of one takes it.
        KindDecl::new(kinds::STUB, kinds::STUB, Shape::Table)
            .read_by(ReaderRule::ReadersOfSources)
            .stays_on_one_machine(ON_THE_RUNS_MACHINE),
        // A parked run's wait: ids, classes and times; no word of content.
        KindDecl::new(kinds::WAIT, kinds::WAIT, Shape::Table)
            .stays_on_one_machine(ON_THE_RUNS_MACHINE),
        // A run's fold state: ids, keys, numbers and a flag; no word of content, so no redaction seals it.
        KindDecl::new(kinds::RUN_STATE, kinds::RUN_STATE, Shape::Table)
            .stays_on_one_machine(ON_THE_RUNS_MACHINE),
    ]
}

/// Why the run's own rows stay on one machine (the brief's section 3: the run's ledger is the run's machine's).
const ON_THE_RUNS_MACHINE: &str = "a run's fold ledger is kept on the machine the run runs on";

fn declared_verbs() -> Vec<VerbDecl> {
    let run_rows = [effects::RUN_ROWS];
    let mut window = VerbDecl::read(verbs::WINDOW, form::WINDOW_ARGS, form::WINDOW);
    window.answer_not_kept = true;
    let mut read = VerbDecl::read(
        verbs::OUTPUT_READ,
        form::OUTPUT_READ_ARGS,
        form::OUTPUT_BYTES,
    );
    read.answer_not_kept = true;
    let mut surf = VerbDecl::read(verbs::SURF, form::SURF_ARGS, form::SURF_PAGE);
    surf.answer_not_kept = true;
    let mut write = VerbDecl::write(
        verbs::WRITE,
        form::WRITE_ORDER,
        form::WRITTEN,
        classes::STANDING_GRANT_WORK,
        Undo::Unstated,
        &[effects::EPOCH_ROWS, effects::RUN_ROWS],
    );
    write.callers = Callers::CoreOnly;
    vec![
        window,
        VerbDecl::write(
            verbs::MARK,
            form::MARK_ARGS,
            form::MARKED,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::UNMARK,
            },
            &run_rows,
        ),
        // An unmark deletes the mark's row: a new `fold.mark` makes a NEW fold, with a new number and handle, and its
        // note is given again by the caller. No verb puts the taken-back mark again: no undo can be named.
        VerbDecl::write(
            verbs::UNMARK,
            form::FOLD_REF,
            form::UNMARKED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        // The core's archive is no declared verb: no undo can be named.
        VerbDecl::write(
            verbs::PACKET_PUT,
            form::PACKET_ARGS,
            form::PACKET_PUT,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::EPOCH_ROWS, effects::RUN_ROWS],
        ),
        // An ask to fold: no verb takes the ask itself back (`fold.unmark` takes back a mark, not the ask).
        VerbDecl::write(
            verbs::COMPACT,
            form::COMPACT_ARGS,
            form::COMPACT_ASKED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        write,
        VerbDecl::write(
            verbs::STUB_PUT,
            form::STUB_ARGS,
            form::STUB_PUT,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: verbs::UNFOLD,
            },
            &run_rows,
        ),
        // An unfold appends the original; the stub stays where the model saw it: no verb takes the append back.
        VerbDecl::write(
            verbs::UNFOLD,
            form::UNFOLD_ARGS,
            form::UNFOLDED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        VerbDecl::write(
            verbs::IDLE_NOTE,
            form::IDLE_NOTE_ARGS,
            form::IDLE_NOTED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        VerbDecl::write(
            verbs::IDLE_CHECK,
            form::ARMED_ROW,
            form::IDLE_CHECKED,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        VerbDecl::write(
            verbs::IDLE_REBUILD,
            form::LIST_ARGS,
            form::IDLE_REBUILT,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &run_rows,
        ),
        VerbDecl::read(verbs::LIST, form::LIST_ARGS, form::FOLD_LIST),
        VerbDecl::read(verbs::DESCRIBE, form::FOLD_REF, form::FOLD_DESCRIPTION),
        read,
        surf,
        VerbDecl::read(
            verbs::SECTION_FILL,
            form::SECTION_REQUEST,
            form::SECTION_ANSWER,
        )
        .filling(board::SECTION, board::FILL),
        // The work's act that makes the writer's paid call: an act may wait on a held call, a try may not.
        VerbDecl::write(
            verbs::LAND,
            form::LAND_ORDER,
            form::LANDING,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[effects::EPOCH_ROWS, effects::RUN_ROWS],
        ),
    ]
}

fn declared_keys() -> Vec<KeyDecl> {
    let people_places = [PlaceKind::Vault, PlaceKind::Project, PlaceKind::Person];
    let int = |name: Name, value: i64, rule: CompareRule| {
        KeyDecl::new(name, Value::Int(value), Value::Int(value), rule).at(&people_places)
    };
    let text = |name: Name, value: &str| {
        KeyDecl::new(
            name,
            Value::Text(value.into()),
            Value::Text(value.into()),
            CompareRule::NotComparable,
        )
        .at(&people_places)
    };
    let map = |pairs: &[(&str, i64)]| {
        Value::Map(
            pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), Value::Int(*value)))
                .collect::<BTreeMap<_, _>>(),
        )
    };
    let check = map(&[
        ("min_tokens", 16),
        ("max_repeated_line_percent", 50),
        ("max_consecutive_repeats", 4),
        ("min_distinct_word_percent", 20),
        ("distinct_min_words", 40),
    ]);
    let after = map(&[("overview", 2), ("stub", 5)]);
    let weekly = Trigger::Every {
        period_ms: IDLE_REBUILD_EVERY_MS,
        first: None,
    }
    .to_value();
    vec![
        text(keys::MODE, "self"),
        text(keys::WRITER, "auto"),
        // Good defaults B13 (28 Dec 2026): 75 percent of the window. Absent (still settable): the margin law of the
        // measured latency and velocity, at least half the window (old `fold_at`); with unmeasured seeds it fired the
        // soft fold 1,500 tokens before the window was full.
        KeyDecl::new(
            keys::PRESSURE_SOFT,
            Value::Int(PRESSURE_SOFT_DEFAULT_PERCENT),
            Value::Int(PRESSURE_SOFT_FLOOR_PERCENT),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
        .at(&people_places),
        int(
            keys::PRESSURE_HARD,
            PRESSURE_HARD_PERCENT,
            CompareRule::NotComparable,
        ),
        int(keys::HOT_STEPS, HOT_STEPS, CompareRule::NotComparable),
        int(
            keys::SUMMARY_SHARE,
            SUMMARY_SHARE_PERCENT,
            CompareRule::NotComparable,
        ),
        int(keys::TRIES, TRIES, CompareRule::SmallerIsStricter),
        KeyDecl::new(
            keys::CHECK,
            check.clone(),
            check,
            CompareRule::NotComparable,
        )
        .at(&people_places),
        KeyDecl::new(
            keys::OUTPUT_AFTER_TURNS,
            after.clone(),
            after,
            CompareRule::NotComparable,
        )
        .at(&people_places),
        // The rule and the cold Keep are read by the idle job at the vault; the lead is read where a run parks (the
        // note's act arms the check with it and the scheduler lapses the check by it), so it is offered there too.
        KeyDecl::new(
            keys::IDLE_RULE,
            Value::Text("estimate".into()),
            Value::Text("estimate".into()),
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::IDLE_LEAD_MS,
            Value::Int(IDLE_LEAD_MS),
            Value::Int(IDLE_LEAD_MS),
            CompareRule::NotComparable,
        )
        .at(&people_places),
        KeyDecl::new(
            keys::IDLE_COLD_KEEP_MS,
            Value::Int(IDLE_COLD_KEEP_MS),
            Value::Int(IDLE_COLD_KEEP_MS),
            CompareRule::NotComparable,
        ),
        KeyDecl::new(
            keys::IDLE_REBUILD_EVERY,
            weekly.clone(),
            weekly,
            CompareRule::NotComparable,
        ),
        // CHOICE[FOLD-4]: a longer list is refused by no one: the first are taken, the rest is behind a cursor.
        int(keys::CARRY_REFS, CARRY_REFS, CompareRule::NotComparable),
    ]
}
