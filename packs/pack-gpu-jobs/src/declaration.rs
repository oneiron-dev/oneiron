//! The declaration of the GPU jobs pack: everything the core carries it by. Data only.

use crate::after::{RetryPolicy, RetryRule};
use crate::forms::names as form;
use crate::forms::waits;
use crate::{PACK, effects, jobs, keys, kinds, ports, purposes, rank, verbs, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::{DELETE_ITEMS, OUTBOUND_SEND, REVERSIBLE_WORK};
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, Loss, PlaceKind, Value, ValueType,
};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{BodyForm, Declaration, EffectDecl, FileDecl, GrantAsked, MoneyOut, PayerLine, PortDecl, PortOperation, Quote, Reach, RolePreset, Undo, VerbDecl, Version, Words};
use std::collections::BTreeMap;

pub const VERSION: Version = Version::new(0, 33, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The unit of a quote whose payer line the input names: the amount is in that line's own unit (the core's own
/// paid verb says it the same way).
pub const UNIT_OF_PAYER: Name = Name::new("line.unit_of_payer");

/// Today's values of the numbers the old code held as constants (old `crates/oneiron/src/work_order/setting_keys.rs`,
/// `work_order/decider/setting_keys.rs`, `job_workload/pin_shape.rs`, `gpu_job/offer.rs`, `gpu_job/write_off.rs`).
pub mod defaults {
    pub const LOOP_EVERY_MS: u64 = 30_000;
    pub const WRITE_OFF_WAIT_MS: i64 = 3_600_000;
    /// Two cadences of the loops: the old `jobs.status.stale_after_steps` was two job steps.
    pub const OFFER_STALE_AFTER_MS: i64 = 2 * LOOP_EVERY_MS as i64;
    pub const RENT_KEEP_OUTPUT_MS: i64 = 43_200_000;
    pub const DECIDE_DEADLINE_MS: i64 = 5_000;
    pub const DECIDE_PLACE_WAIT_REASK_MS: i64 = 60_000;
    pub const QUOTE_VALID_MS: i64 = 600_000;
    /// Four cadences of the loops. A provider's delete is an operation that runs for tens of seconds: the pass after
    /// a request still finds the box up while that delete runs, and a second request then would be a second delete
    /// of one box. Four cadences let one delete end before the next is asked, and a delete that did not take costs
    /// two minutes of the box's rate for each try.
    pub const RENT_DOWN_AGAIN_AFTER_MS: i64 = 4 * LOOP_EVERY_MS as i64;
    /// Ten minutes: the age of an order says nothing, only how long its homes were busy.
    pub const RENT_OVERFLOW_AFTER_SECS: i64 = 600;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = declared_kinds();
    d.effects = effects::ALL.iter().cloned().map(|name| EffectDecl { name, guarded: false }).collect();
    d.verbs = declared_verbs();
    d.direct_only = vec![verbs::ORDER_AUTHORIZE, verbs::MACHINE_ADMISSION, verbs::RESULT_OBSERVE, verbs::RESULT_FINISH];
    // These shared tables let the outer act expect the versions returned by tasks.get.
    // The owner grants the pack tasks.get, tasks.brief and memory.read at the intake
    // place. A standalone installation needs no Tasks pack or extra powers.
    d.hears = ["tasks.fact", "tasks.report", "tasks.result"]
        .map(Name::new)
        .to_vec();
    d.keys = declared_keys();
    d.jobs = vec![
        JobDecl::new(jobs::LOOP_PLACE, When::Setting(keys::LOOP_PLACE_EVERY)).on_the_home_machine().may_be_taken_again().under_power(jobs::LOOP_PLACE),
        JobDecl::new(jobs::LOOP_SERVE, When::Setting(keys::LOOP_SERVE_EVERY)).may_be_taken_again().under_power(jobs::LOOP_SERVE),
    ];
    d.ports_offered = vec![scope_port(), rent_port(), decide_port(), approved_port()];
    // One operation of its own port `gpu.rent` is filled here: `gpu.rent.up_told`.
    d.ports_filled = vec![ports::RENT];
    d.words = Words {
        purposes: purposes::ALL
            .iter()
            .chain(waits::PURPOSES)
            .map(|p| Name::parse(p.as_str()).expect("a purpose of the pack is a name"))
            .collect(),
        // A body cannot end a receipt in a word of its own: none is declared.
        receipt_words: Vec::new(),
        error_words: words::ALL.to_vec(),
        role_presets: role_presets(),
    };
    // The work no person starts: the two loops.
    d.grant_asked = GrantAsked { powers: [jobs::LOOP_PLACE, jobs::LOOP_SERVE, verbs::BOX_UP_TOLD, verbs::BOX_REPORT].into_iter().collect() };
    crate::fleet::declare(&mut d);
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT)];
    d
}

/// Each kind has its own unindexed table. Erasing an order erases its related rows;
/// erasing a box erases its held request to take it down and its confirmed term.
fn declared_kinds() -> Vec<KindDecl> {
    kinds::ALL
        .iter()
        .chain(waits::ALL)
        .cloned()
        .map(|name| {
            let erased_with = if name == kinds::ORDER {
                [kinds::OF_AN_ORDER, waits::ALL].concat()
            } else if name == kinds::BOX {
                kinds::OF_A_BOX.to_vec()
            } else {
                Vec::new()
            };
            let kind = KindDecl { erased_with, ..KindDecl::new(name.clone(), name, Shape::Table) };
            // A steer is what a person or an agent told a running order; every other row is upkeep.
            if kind.name == kinds::STEER {
                kind.both_stand()
            } else if kind.name == kinds::ORDER_TERMINAL {
                kind.read_by(ReaderRule::AnyoneInThePlace)
            } else {
                kind
            }
        })
        .collect()
}

/// How one platform fences a workload. A pack fills it; every operation answers while the caller's body runs.
fn scope_port() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(ports::SCOPE, form::SCOPE_LAUNCH, form::SCOPE_STATE)
        .with(op(ports::SCOPE_DESCRIBE, form::NOTHING, form::SCOPE_FACTS))
        .with(op(ports::SCOPE_LAUNCH, form::SCOPE_LAUNCH, form::SCOPE_STATE))
        .with(op(ports::SCOPE_STOP, form::SCOPE_KEY, form::SCOPE_STATE))
        .with(op(ports::SCOPE_LOOK_UP, form::SCOPE_KEY, form::SCOPE_STATE))
        .with(op(ports::SCOPE_OUTPUT, form::SCOPE_OUTPUT_ASK, form::SCOPE_OUTPUT_BYTES))
        .with(op(ports::SCOPE_SIGNAL, form::SCOPE_SIGNAL, form::SCOPE_STATE))
        .with(op(ports::SCOPE_FORGET, form::SCOPE_KEY, form::SCOPE_STATE))
}

/// How a box is rented at one provider. A provider pack fills it; its own requests to the provider are its own.
fn rent_port() -> PortDecl {
    let op = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    PortDecl::new(ports::RENT, form::RENT_UP, form::RENT_STATE)
        .with(op(ports::RENT_QUOTE, form::RENT_QUOTE_ASK, form::RENT_TERMS))
        .with(op(ports::RENT_UP, form::RENT_UP, form::RENT_STATE))
        .with(op(ports::RENT_DOWN, form::RENT_DOWN, form::RENT_STATE))
        .with(op(ports::RENT_LOOK_UP, form::RENT_LOOK_UP, form::RENT_STATE))
        // Filled by this pack itself: a provider hands on the core's word on its create.
        .with(op(ports::RENT_UP_TOLD, form::UP_TOLD, form::NOTHING))
        // Filled by this pack itself: a provider hands on what its sweep shows.
        .with(op(ports::RENT_REPORT, form::RENT_REPORT, form::NOTHING))
}

/// A model that may choose among the lawful options of a slot.
fn decide_port() -> PortDecl {
    PortDecl::new(ports::DECIDE, form::SLOT_ASK, form::SLOT_ANSWER).with(PortOperation::new(ports::DECIDE_CHOOSE, Reach::Inside, form::SLOT_ASK, form::SLOT_ANSWER))
}

/// What the operator approved for a lead. The host that keeps the approvals fills it, and no pack does.
fn approved_port() -> PortDecl {
    let (ask, order) = (form::APPROVED_ASK, form::APPROVED_ORDER);
    let one = PortOperation::new(ports::APPROVED_ORDER, Reach::Inside, ask.clone(), order.clone());
    PortDecl::new(ports::APPROVED, ask, order).with(one.host_filled())
}

/// The verbs. Every one acts at the call's place.
fn declared_verbs() -> Vec<VerbDecl> {
    let rows = [effects::ROWS];
    let write = |name: Name, input: Name, output: Name, undo: Undo, fx: &[Name]| VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, fx);
    let by = |verb: Name| Undo::ByVerb { verb };
    let scope = |verb: VerbDecl, operations: &[Name]| operations.iter().cloned().fold(verb, |verb, operation| verb.calling(ports::SCOPE, operation));
    let rent_port = |verb: VerbDecl, operations: &[Name]| operations.iter().cloned().fold(verb, |verb, operation| verb.calling(ports::RENT, operation));
    let facts = |verb: VerbDecl, operations: &[Name]| {
        operations.iter().cloned().fold(verb, |verb, operation| {
            verb.calling(core_pack_api::gate_facts::PORT, operation)
        })
    };
    let room = |verb: VerbDecl| verb.calling(ports::TALK_ROOM, ports::TALK_ROOM_STANDING);
    // Whoever may do the one with an order of its own may do the other with one that the operator approved.
    let approved = |verb: VerbDecl, power: Name| {
        let verb = room(verb)
            .calling(ports::MODEL_CATALOGUE, ports::MODEL_CATALOGUE_FOR_LEAD)
            .calling(ports::APPROVED, ports::APPROVED_ORDER);
        VerbDecl { power, ..verb }
    };
    // Money can leave through a rent: the amount and the payer's line are in the frame, and the hold stands before
    // the body runs.
    let mut rent = facts(
        rent_port(write(verbs::BOX_RENT, form::RENT_ARGS, form::BOX_OUTCOME, by(verbs::BOX_LET_GO), &[effects::ROWS, effects::RENT]), &[ports::RENT_QUOTE, ports::RENT_UP]),
        &[core_pack_api::gate_facts::EFFECT_MONEY],
    );
    rent.losses = vec![Loss::MoneyLeaving];
    rent.money = Some(MoneyOut { quote: Quote::Input { unit: UNIT_OF_PAYER }, payer: PayerLine::Input });
    // An output held only on the box goes with it. Both let-gos send the delete of a rented machine and its disk:
    // they are of the class of deleting items, as a provider's own entry that takes a box down is, so the Owner's
    // one yes to a let-go covers the request it sends.
    let deletes = |name: Name, output: Name| VerbDecl::write(name, form::BOX_REF, output, DELETE_ITEMS, Undo::OneWay, &[effects::ROWS, effects::RENT]);
    let mut let_go = rent_port(deletes(verbs::BOX_LET_GO, form::BOX_OUTCOME), &[ports::RENT_DOWN]);
    let_go.losses = vec![Loss::DataWithNoCopy];
    // A box no row knows may hold the only copy of what ran on it: the same loss, asked the same way. In no preset.
    let mut let_go_unknown = rent_port(deletes(verbs::UNKNOWN_BOX_LET_GO, form::UNKNOWN_BOX), &[ports::RENT_DOWN]);
    let_go_unknown.losses = vec![Loss::DataWithNoCopy];
    // A pass leaves states and placements that the next pass reads: no verb takes a pass back.
    // It lets a box go when the rule of `gpu.box.let_go` allows it: a box nobody lets go costs until someone looks.
    // It asks what part of its allowance each lane has used, which says whose order is served next (`gpu.rank.rule`).
    let mut place_loop = facts(
        rent_port(write(jobs::LOOP_PLACE, form::NOTHING, form::PASS_REPORT, Undo::Unstated, &[effects::ROWS, effects::RENT]).calling(ports::DECIDE, ports::DECIDE_CHOOSE).calling(ports::LANE_SHARE_USED, ports::LANE_SHARE_USED), &[ports::RENT_LOOK_UP, ports::RENT_DOWN]),
        &[core_pack_api::gate_facts::EFFECT_MONEY],
    );
    // The same request as `gpu.box.let_go` under the same rule, so the same loss: an output held only on the box.
    place_loop.losses = vec![Loss::DataWithNoCopy];
    // The serving loop launches, watches, stops and collects in its own act: it is judged for the whole vault, so it
    // writes each attempt's row where its order lies.
    let serve_loop = scope(write(jobs::LOOP_SERVE, form::NOTHING, form::PASS_REPORT, Undo::Unstated, &[effects::ROWS, effects::LAUNCH, effects::STOP]), &[ports::SCOPE_DESCRIBE, ports::SCOPE_LAUNCH, ports::SCOPE_LOOK_UP, ports::SCOPE_OUTPUT, ports::SCOPE_STOP, ports::SCOPE_SIGNAL, ports::SCOPE_FORGET]);
    vec![
        VerbDecl::read(verbs::WORKLOAD_READ, form::WORKLOAD_REF, form::WORKLOAD_SEEN),
        room(VerbDecl::read(verbs::ORDER_READ, form::ORDER_QUERY, form::ORDER_SEEN)),
        room(VerbDecl::read(verbs::ORDER_LIST, form::NOTHING, form::ORDERS_SEEN)),
        // A caller learns whether its order stands without placing one.
        room(VerbDecl::read(verbs::ORDER_BY_KEY, form::CALLER_KEY, form::ORDER_FOUND)),
        VerbDecl::read(
            verbs::MACHINE_ADMISSION,
            form::ADMISSION_ARGS,
            form::LANE_ADMISSION,
        ),
        facts(
            VerbDecl::read(verbs::MACHINE_LIST, form::NOTHING, form::MACHINES_SEEN),
            &[core_pack_api::gate_facts::HOLDS_POWER],
        ),
        // An output's bytes are answered by a read: no answer of it is kept.
        room(VerbDecl::read(verbs::OUTPUT_READ, form::OUTPUT_ASK, form::OUTPUTS_SEEN)),
        write(verbs::WORKLOAD_PIN, form::WORKLOAD_PIN, form::WORKLOAD_REF, by(verbs::WORKLOAD_WITHDRAW), &rows),
        write(verbs::WORKLOAD_WITHDRAW, form::WORKLOAD_REF, form::WORKLOAD_REF, by(verbs::WORKLOAD_PIN), &rows),
        write(verbs::ORDER_PLACE, form::PLACE_ARGS, form::ORDER_OUTCOME, by(verbs::ORDER_CANCEL), &rows),
        room(write(
            verbs::ORDER_AUTHORIZE,
            form::JOB_TICKET,
            form::TICKET_ID,
            Undo::Unstated,
            &rows,
        ))
        .calling(ports::MODEL_CATALOGUE, ports::MODEL_CATALOGUE_FOR_LEAD),
        room(write(
            verbs::ORDER_PLACE_BOUND,
            form::REDEMPTION,
            form::ORDER_OUTCOME,
            by(verbs::ORDER_CANCEL),
            &rows,
        ))
        .calling(ports::MODEL_CATALOGUE, ports::MODEL_CATALOGUE_FOR_LEAD),
        room(VerbDecl::read(verbs::ORDER_BOUND, form::ORDER_REF, form::BOUND_ORDER)),
        VerbDecl::read(
            verbs::ORDER_FOR_TICKET,
            form::TICKET_ID,
            form::TICKET_SEEN,
        ),
        approved(
            VerbDecl::read(verbs::ORDER_APPROVED, form::ORDER_NAMED, form::LEAD_ORDER),
            verbs::ORDER_FOR_TICKET,
        ),
        approved(
            write(
                verbs::ORDER_SUBMIT,
                form::SUBMIT_ARGS,
                form::LEAD_ORDER,
                Undo::Unstated,
                &rows,
            ),
            verbs::ORDER_AUTHORIZE,
        ),
        // The same body for a workload that opens a network: a send, which asks.
        VerbDecl::write(verbs::ORDER_PLACE_OPEN, form::PLACE_ARGS, form::ORDER_OUTCOME, OUTBOUND_SEND, by(verbs::ORDER_CANCEL), &rows),
        // A cancelled order is not opened again: a new order is placed.
        // The machine that serves a running attempt stops it at its next pass, when it reads the cancel row.
        room(write(verbs::ORDER_CANCEL, form::CANCEL_ARGS, form::ORDER_OUTCOME, Undo::OneWay, &[effects::ROWS, effects::STOP])),
        // Separately granted. Release and priority are the undo, never another placement.
        write(
            verbs::ORDER_STEER,
            form::STEER_ARGS,
            form::STEER_OUTCOME,
            by(verbs::ORDER_STEER),
            &rows,
        ),
        // A launch and a stop are no verbs of their own yet: the serving loop makes them inside its own act, and the
        // filler's entry of `gpu.scope` is the inner act the Gate judges, with its own class.
        // Final: a written-off attempt is never confirmed again, and its key never starts again. In no preset:
        // the Owner's, or a Grant of his that names it.
        scope(write(verbs::ATTEMPT_WRITE_OFF, form::ATTEMPT_REF, form::ORDER_OUTCOME, Undo::OneWay, &rows), &[ports::SCOPE_LOOK_UP]),
        // The quote a rent's frame carries is read first: money leaves by the rent alone. In no preset.
        rent_port(VerbDecl::read(verbs::BOX_QUOTE, form::RENT_ARGS, form::BOX_QUOTE), &[ports::RENT_QUOTE]),
        rent,
        let_go,
        // Final, as the write-off of an attempt: a box whose create's word never came is ended by the Owner's word.
        // In no preset: the Owner's, or a Grant of his that names it.
        write(verbs::BOX_WRITE_OFF, form::BOX_REF, form::BOX_OUTCOME, Undo::OneWay, &rows),
        // The word on a create settles nothing at a provider and writes the box's row alone: it asks nobody.
        write(verbs::BOX_UP_TOLD, form::UP_TOLD, form::NOTHING, Undo::Unstated, &rows).filling(ports::RENT, ports::RENT_UP_TOLD),
        // A sweep's report writes the rows of the boxes no row knows, and sends nothing.
        write(verbs::BOX_REPORT, form::RENT_REPORT, form::NOTHING, Undo::Unstated, &rows).filling(ports::RENT, ports::RENT_REPORT),
        // In no preset: the Owner's, or a Grant of his that names it.
        VerbDecl::read(verbs::UNKNOWN_BOX_LIST, form::NOTHING, form::UNKNOWN_BOXES),
        let_go_unknown,
        // One write clears a machine's drain and records the moment: a refused call clears neither half.
        write(verbs::MACHINE_CLEAR_DRAIN, form::MACHINE_REF, form::MACHINE_REF, Undo::OneWay, &rows),
        facts(
            write(verbs::RESULT_OBSERVE, form::END_EVIDENCE, form::COST, Undo::Unstated, &rows),
            &[
                core_pack_api::gate_facts::HOME_IDENTITY,
                core_pack_api::gate_facts::METER_SETTLEMENT,
            ],
        ),
        facts(
            write(verbs::RESULT_FINISH, form::FINISH, form::RESULT_RECORD, Undo::Unstated, &rows),
            &[core_pack_api::gate_facts::HOME_IDENTITY],
        ),
        room(VerbDecl::read(verbs::RESULT_READ, form::ORDER_REF, form::RESULT_SEEN)),
        VerbDecl::read(verbs::RESULT_DELIVERY, form::ORDER_REF, form::REPORT_FOUND),
        facts(
            write(verbs::RESULT_RECONCILE, form::ORDER_REF, form::DELIVERY, Undo::Unstated, &rows),
            &[core_pack_api::gate_facts::CALL_OUTCOME],
        ),
        facts(
            room(VerbDecl::read(verbs::ORDER_STATUS, form::ORDER_REF, form::ORDER_STATUS_SEEN)),
            &[
                core_pack_api::gate_facts::METER_BOOKING,
                core_pack_api::gate_facts::METER_SHORTAGE,
            ],
        ),
        room(VerbDecl::read(verbs::REPORT_PAGE, form::REPORT_PAGE_ASK, form::REPORT_PAGE_SEEN)),
        facts(
            room(write(verbs::REPORT_INTAKE, form::REPORT_INTAKE, form::REPORT_ID, Undo::Unstated, &rows)),
            &[
                core_pack_api::gate_facts::HOME_IDENTITY,
                core_pack_api::gate_facts::OPENING_INTAKE,
            ],
        ),
        room(write(verbs::REPORT_ACK, form::REPORT_ACK, form::REPORT_ID, Undo::Unstated, &rows)),
        room(write(verbs::REPORT_HANDOVER, form::REPORT_HANDOVER, form::REPORT_ID, Undo::Unstated, &rows)),
        place_loop,
        serve_loop,
    ]
}

/// One entry of `gpu.retry`: how many tries a cause gets by itself, and the first wait.
pub fn retry_entry(count: i64, first_ms: i64) -> Value {
    map(&[("count", Value::Int(count)), ("first_ms", Value::Int(first_ms))])
}

/// The key under which `gpu.retry` holds the entry for an end cause the order lists in `retry_on`.
pub const RETRY_ON_ENTRY: &str = "retry_on";

fn map(entries: &[(&str, Value)]) -> Value {
    Value::Map(entries.iter().map(|(k, v)| (k.to_string(), v.clone())).collect::<BTreeMap<_, _>>())
}

/// The Setting keys, each with its default and its mark: RISKY or NORMAL.
fn declared_keys() -> Vec<KeyDecl> {
    use defaults::*;
    let machine = [PlaceKind::Vault, PlaceKind::Machine];
    let project = [PlaceKind::Vault, PlaceKind::Project];
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    // No cap until one is set; the smaller cap is the stricter, and `least` the strictest.
    let no_cap = |name: Name, least: i64| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(least),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let name_of = |text: &'static str| Value::Name(Name::new(text));
    let cadence = Trigger::Every { period_ms: LOOP_EVERY_MS, first: None }.to_value();
    let empty_list = || Value::List(Vec::new());
    let empty_map = || Value::Map(BTreeMap::new());
    let keep_free = map(&[("memory_mib", Value::Int(0)), ("threads", Value::Int(0))]);
    let policy = RetryPolicy::default();
    let entry = |rule: RetryRule| {
        let ms = i64::try_from(rule.first_ms).expect("the default retry delay fits a setting");
        retry_entry(i64::from(rule.count), ms)
    };
    let retry = map(&[
        (words::NEVER_STARTED.as_str(), entry(policy.never_started)),
        (
            words::START_WINDOW_PASSED.as_str(),
            entry(policy.start_window_passed),
        ),
        (words::LOST.as_str(), entry(policy.lost)),
        (RETRY_ON_ENTRY, entry(policy.on_request)),
    ]);
    vec![
        // RISKY: a paired machine runs work until its value says otherwise. The value in force on a machine decides
        // there.
        KeyDecl::new(
            keys::MACHINE_EXECUTION,
            name_of("on"),
            name_of("off"),
            CompareRule::NotComparable,
        )
        .at(&machine)
        .risky(),
        // RISKY: a workload opens the machine's network only when its pin and this list both allow the mode.
        KeyDecl::new(keys::MACHINE_NETWORK, empty_list(), empty_list(), CompareRule::SubsetIsStricter).at(&machine).risky(),
        // RISKY: `<provider pack>/<account id in hex>` to the lines (ids in hex) that may pay under it.
        KeyDecl::new(keys::RENT_ACCOUNTS, empty_map(), empty_map(), CompareRule::SubsetPerEntryIsStricter).risky(),
        // Not set: every workload is admitted. Once set, a lane it does not name admits none.
        KeyDecl::new(
            keys::LANE_ENTRIES,
            Value::Absent,
            empty_map(),
            CompareRule::SubsetPerEntryIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Map)
        .risky(),
        // RISKY: an Owner's write-off of an unconfirmed try is refused before this long.
        KeyDecl::new(keys::WRITE_OFF_WAIT_MS, Value::Int(WRITE_OFF_WAIT_MS), Value::Int(WRITE_OFF_WAIT_MS), CompareRule::LargerIsStricter).risky(),
        // RISKY: how long a stopped box keeps its disk, inside the quote.
        // CHOICE[GQ-4]: the disk is kept inside the quote; no second hold is taken for it.
        KeyDecl::new(keys::RENT_KEEP_OUTPUT_MS, Value::Int(RENT_KEEP_OUTPUT_MS), Value::Int(RENT_KEEP_OUTPUT_MS), CompareRule::NotComparable).risky(),
        KeyDecl::new(keys::MACHINE_KEEP_FREE, keep_free.clone(), keep_free, CompareRule::NotComparable).at(&machine),
        // Not set: every role is admitted.
        KeyDecl::new(
            keys::MACHINE_WORK_ROLES,
            Value::Absent,
            empty_list(),
            CompareRule::SubsetIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::List)
        .at(&machine),
        KeyDecl::new(keys::MACHINE_ACCEPTS, name_of("any"), name_of("any"), CompareRule::NotComparable).at(&machine),
        KeyDecl::new(keys::LOOP_PLACE_EVERY, cadence.clone(), cadence.clone(), CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![jobs::LOOP_PLACE], waits_cleared: Vec::new() }),
        KeyDecl::new(keys::LOOP_SERVE_EVERY, cadence.clone(), cadence, CompareRule::NotComparable).on_change(ChangeHook { jobs_armed_again: vec![jobs::LOOP_SERVE], waits_cleared: Vec::new() }),
        // What the pack tries again by itself; a person may always ask again.
        KeyDecl::new(keys::RETRY, retry.clone(), retry, CompareRule::NotComparable).at(&project),
        // No cap by default.
        KeyDecl::new(keys::CAPS, empty_map(), empty_map(), CompareRule::NotComparable).at(&project),
        int(keys::DECIDE_DEADLINE_MS, DECIDE_DEADLINE_MS).at(&project),
        int(keys::DECIDE_PLACE_WAIT_REASK_MS, DECIDE_PLACE_WAIT_REASK_MS).at(&project),
        // Which waiting order is served next. `by_share` is what an unreadable value reads as, too.
        KeyDecl::new(keys::RANK_RULE, Value::Name(rank::BY_SHARE), Value::Name(rank::BY_SHARE), CompareRule::NotComparable),
        // A slot that lists no option decides nothing: the least is one.
        no_cap(keys::RANK_OPTIONS_MAX, 1),
        no_cap(keys::PLACE_OPTIONS_MAX, 1),
        no_cap(keys::WORKLOAD_ARGS_MAX, 0),
        no_cap(keys::WORKLOAD_ARG_BYTES_MAX, 0),
        no_cap(keys::WORKLOAD_OUTPUTS_MAX, 0),
        no_cap(keys::REQUEST_DEVICE_CLAIMS_MAX, 0),
        int(keys::QUOTE_VALID_MS, QUOTE_VALID_MS),
        // A box that is letting go and that its provider still shows is asked to go again after this long.
        int(keys::RENT_DOWN_AGAIN_AFTER_MS, RENT_DOWN_AGAIN_AFTER_MS),
        // A box is proposed only once every home that could run the order was busy for this long without a break.
        int(keys::RENT_OVERFLOW_AFTER_SECS, RENT_OVERFLOW_AFTER_SECS),
        // How long an order waits for its first start, and the issuer queue holds a backlog with no start, before
        // each crosses once into the wait history. Zero: at the first observation that may cross.
        int(waits::AFTER_MS, waits::AFTER_MS_DEFAULT),
        // RISKY: it decides what is placed, what is written unconfirmed and what a machine still starts. The old
        // key it stands for counted steps and meant two; a value under two cadences of the serving loop is read
        // as two cadences, and there is no other floor.
        int(keys::OFFER_STALE_AFTER_MS, OFFER_STALE_AFTER_MS).risky(),
        // Which pack fills a port for this pack's calls: empty, no pack.
        // RISKY: the pack named here receives every workload's text, and its word ends an attempt and states the
        // hashes of its outputs.
        KeyDecl::new(keys::SCOPE_FILLED_BY, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable).at(&machine).risky(),
        // RISKY: which pack fills `model.catalogue` for detached job tickets; default `model`.
        KeyDecl::new(keys::MODELS_FILLED_BY, Value::Text("model".into()), Value::Text(String::new()), CompareRule::NotComparable).risky(),
        // RISKY: which pack fills `talk.room` for room membership and carry standing; default `talk`.
        KeyDecl::new(keys::ROOM_FILLED_BY, Value::Text("talk".into()), Value::Text(String::new()), CompareRule::NotComparable).risky(),
        KeyDecl::new(
            keys::STEER_WORLDS,
            empty_list(),
            empty_list(),
            CompareRule::SubsetIsStricter,
        )
        .risky(),
        KeyDecl::new(keys::DECIDE_FILLED_BY, Value::Text(String::new()), Value::Text(String::new()), CompareRule::NotComparable),
    ]
}

/// Who may do what by default: a member reads, pins, withdraws, places and cancels, and pages the reports it leads (a
/// caller who leads nothing reads an empty page: `oneiron hook start` asks for it every turn); a guest reads an order.
/// `gpu.order.place_open` is in no preset.
fn role_presets() -> Vec<RolePreset> {
    use core_pack_api::decls::grant::roles::{GUEST, MEMBER};
    use verbs::*;
    vec![
        RolePreset { role: MEMBER, powers: vec![WORKLOAD_READ, ORDER_READ, ORDER_LIST, ORDER_BY_KEY, MACHINE_LIST, OUTPUT_READ, REPORT_PAGE, WORKLOAD_PIN, WORKLOAD_WITHDRAW, ORDER_PLACE, ORDER_CANCEL] },
        RolePreset { role: GUEST, powers: vec![ORDER_READ] },
    ]
}
