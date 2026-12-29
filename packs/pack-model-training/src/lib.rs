//! The **train** pack (slug `model-training`): the vault makes and proves a model of its own.
//!
//! The data set is cut from the vault's rows through the caller's view; the run is a work order of
//! `gpu-jobs` on the owner's own machines (or, through the port `train.compute`, a service on the
//! owner's key); what comes back is checked file by file against its hash; the result is scored on a
//! held-out part the compute never saw; and a trained model serves only after an explicit `train.bind`
//! by one who holds that power where the run stands. A yes to train is not a yes to serve. `train.unbind`
//! gives the seat back what the bind replaced.
//!
//! Every name the pack declares is a constant here. The forms are in [`forms`], the declaration in
//! [`declaration()`], the body in [`body`].

pub mod assessment;
mod body;
pub mod calibration;
mod declaration;
pub mod drafter;
pub mod formats;
pub mod forms;
pub mod pure;
pub mod recipe_folder;
pub mod scoring;
mod set_layout;
pub mod timeline;
pub mod verdict;

#[cfg(test)]
mod tests;

pub use body::TrainBody;
pub use declaration::{DECISION_PROGRAM, DECISION_SKILL, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("train");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One run: its seat, base pin, recipe, where it runs, the parts' hashes, its state, its order. Ids and states only.
    pub const RUN: Name = Name::new("train.run");
    pub const TABLE_RUN: Name = Name::new("train.run");
    /// One part of a run's data set (training or held-out): a record of Memory's with large bytes.
    pub const SET: Name = Name::new("train.set");
    /// One file that came back, by its kind and pin, with its large bytes in parts ([`crate::formats::KeptFile`]).
    pub const RESULT: Name = Name::new("train.result");
    /// The held-out score of a result and of the model it would replace.
    pub const SCORE: Name = Name::new("train.score");
    /// One test of a result: what it pinned, and what it found.
    pub const TEST: Name = Name::new("train.test");
    /// What a bind changed and how the seat goes back: the last bind of a run ([`crate::forms::Binding`]).
    pub const BINDING: Name = Name::new("train.binding");
    /// What a run's start pinned on the machine's own disk beside its plan ([`crate::forms::OnDisk`]).
    pub const ON_DISK: Name = Name::new("train.on_disk");
    /// How a run is judged, as its start named it beside its plan: its seed, its records, its evaluation and the
    /// checkpoint it goes on from. A row beside the run's, pinned with it.
    pub const JUDGING: Name = Name::new("train.judging");
    /// The records of a run that ran here: what its program counted, and what the host measured of it itself.
    pub const RECORDS: Name = Name::new("train.records");
    /// The run's evaluation in a unit of its own: its pin, its order and the record it handed back.
    pub const EVALUATION: Name = Name::new("train.evaluation");
    /// The build steps a run's start pinned beside its plan, and what became of each that ran
    /// ([`crate::forms::BuildSeen`]).
    pub const BUILD: Name = Name::new("train.build");
    /// What a version answered on one held-out case, and what the evaluator said of a test: records of Memory's.
    pub const TEST_OUTPUT: Name = Name::new("train.test.output");
    /// A kept base's manifest, and each of its files with its large bytes, in a table of their own.
    pub const BASE: Name = Name::new("train.base");
    pub const BASE_FILE: Name = Name::new("train.base_file");
    pub const TABLE_BASE: Name = Name::new("train.base");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const READ: Name = Name::new("train.read");
    pub const LIST: Name = Name::new("train.list");
    /// What a run is trained from: the manifest it pinned, or a stretch of one input of it.
    pub const INPUTS: Name = Name::new("train.inputs");
    /// One stretch of one file a take kept as a run's result, with the pins the run holds of it.
    pub const RESULT_FILE: Name = Name::new("train.result.file");
    pub const PREPARE: Name = Name::new("train.prepare");
    pub const START: Name = Name::new("train.start");
    pub const START_OUTSIDE: Name = Name::new("train.start.outside");
    pub const TAKE: Name = Name::new("train.take");
    pub const TEST: Name = Name::new("train.test");
    /// Point the run's seat at its result, and give the seat back what it held.
    pub const BIND: Name = Name::new("train.bind");
    pub const UNBIND: Name = Name::new("train.unbind");
    pub const CANCEL: Name = Name::new("train.cancel");
    pub const DISCARD: Name = Name::new("train.discard");
    /// Reached from `train.start` and `train.start.outside` alone: commits a start's binding before its dispatch.
    pub const PIN_DISPATCH: Name = Name::new("train.pin_dispatch");
    /// Reached from `train.test` alone: commits what a test is made of before anything is scored.
    pub const PIN_TEST: Name = Name::new("train.pin_test");
    /// Reached from `train.bind` alone: commits what the seat held before the bind changes it, or that it is back.
    pub const PIN_SEAT: Name = Name::new("train.pin_seat");
    /// The entry that hears: the core alone calls it, with the scores that were written. It lists a scored result in
    /// the catalogue, where a bind points the seat.
    pub const HEARD: Name = Name::new("train.heard");
    /// Reached from `train.discard` alone: commits the state `Discarding` before the discard's first delete.
    pub const MARK_DISCARDING: Name = Name::new("train.mark_discarding");
    /// The Owner ends a run that is dispatching or sent outside and cannot be settled: one-way, the copy at the
    /// service (or an order that may stand at gpu-jobs) is its declared loss. The discard may follow.
    pub const GIVE_UP: Name = Name::new("train.give_up");
    /// Keeps ONE file of a starting checkpoint, checked by its length and hash before its bytes are kept.
    pub const BASE_KEEP_FILE: Name = Name::new("train.base.keep_file");
    /// Keeps a base's manifest once every file it names is kept: the base a start may name.
    pub const BASE_KEEP: Name = Name::new("train.base.keep");
    /// The run's evaluation: its recipe's own evaluation program in a unit of its own, shown the run's result and the
    /// held-out part alone.
    pub const EVALUATE: Name = Name::new("train.evaluate");
    /// What a run is judged by: how its start named it, its records and its evaluation.
    pub const RECORDS: Name = Name::new("train.records");
    /// The verdict over the runs of two versions, one run a seed, as a goal names it.
    pub const JUDGE: Name = Name::new("train.judge");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The margin inside which "not worse" holds: `noise` (the measure's own noise) or a whole number of thousandths.
    pub const NOT_WORSE_MARGIN: Name = Name::new("train.not_worse.margin");
    /// The largest logit difference at which the export still counts as the checkpoint: `recipe` or thousandths.
    pub const PROBE_TOLERANCE: Name = Name::new("train.probe.tolerance");
    /// `train.probe.tolerance` as the pack ships it (good defaults B22, 28 Dec 2026): 50 thousandths. The word
    /// `recipe` (a tolerance of 0) stays settable.
    pub const PROBE_TOLERANCE_DEFAULT: &str = "50";
    /// One read of a paired trial, in seconds; a later read counts as missing (old `READ_BUDGET`, 120). Not set: a
    /// read takes as long as it takes.
    pub const TRIAL_READ_BUDGET_SECS: Name = Name::new("train.trial.read_budget_secs");
    /// The most divergences the drafter's evaluation follows (old `MAX_FOLLOWED_DIVERGENCES`, 8). Not set: every one.
    pub const DRAFTER_FOLLOWED_DIVERGENCES_MAX: Name =
        Name::new("train.drafter.followed_divergences_max");
    /// The one wait for a drafter to be ready (one case, and the activation), in seconds (old: 30 minutes). Not set:
    /// no deadline.
    pub const DRAFTER_READY_DEADLINE_SECS: Name = Name::new("train.drafter.ready_deadline_secs");
    /// RISKY. The confirmation for training data sent to a cloud ("I own the data this vault sends for training,
    /// or hold the rights to it."). Nothing in this pack reads it: the cloud's own run admission does.
    pub const DATA_RIGHTS_CONFIRMED: Name = Name::new("train.data_rights_confirmed");
    /// The most names one record may hold. Not set: as many as a record can hold.
    pub const RECORD_NAMES_MAX: Name = Name::new("train.record.names_max");
}

/// The effects its writes reach.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// The training part leaves the owner's machines for a service on the owner's key.
    pub const SET_SENT: Name = Name::new("train.set_sent");
    /// A run's rows change (the run, its set, its result, its score). Unguarded: the core asks every write to
    /// name the effects it reaches.
    pub const RUN_ROWS: Name = Name::new("train.run_rows");
}

/// The ports it offers: an outside service trains for it (filled by a connector pack; none is designed), and the host's
/// own supervised evaluator reads the versions of a test.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const COMPUTE: Name = Name::new("train.compute");
    /// Start (or find again by its key) one training on the service: the training part, the base pin, the recipe in.
    pub const COMPUTE_TRAIN: Name = Name::new("train.compute.train");
    /// Ask by the key what became of it: running, or ended with its files and their hashes.
    pub const COMPUTE_POLL: Name = Name::new("train.compute.poll");
    /// Read one stretch of one returned file.
    pub const COMPUTE_FETCH: Name = Name::new("train.compute.fetch");
    /// Filled by the host (`hosts/home/src/training_serve.rs`): two versions by their bytes, one region for both.
    pub const EVALUATOR: Name = Name::new("train.evaluator");
    pub const EVALUATOR_RUN: Name = Name::new("train.evaluator.run");
    /// The machine's word on the cards a run's attempts were on: whether each attempt held its card alone. Filled by
    /// the host that runs the attempts (the local scope).
    pub const CARDS: Name = Name::new("train.cards");
    pub const CARDS_ALONE: Name = Name::new("train.cards.alone");
}

/// The names of `gpu-jobs` this pack calls, byte for byte from its published names (fourth issue).
pub mod gpu {
    use core_pack_api::base::register::Name;
    pub const PACK: Name = Name::new("gpu");
    pub const WORKLOAD_PIN: Name = Name::new("gpu.workload.pin");
    /// The workload is ordered no more, by a ticket neither.
    pub const WORKLOAD_WITHDRAW: Name = Name::new("gpu.workload.withdraw");
    pub const ORDER_PLACE: Name = Name::new("gpu.order.place");
    /// The place of an order whose workload opens a network: it asks the Owner first.
    pub const ORDER_PLACE_OPEN: Name = Name::new("gpu.order.place_open");
    /// A plain place refuses a workload that opens a network with this word.
    pub const NEEDS_PLACE_OPEN: Name = Name::new("gpu.needs_place_open");
    pub const ORDER_CANCEL: Name = Name::new("gpu.order.cancel");
    pub const ORDER_READ: Name = Name::new("gpu.order.read");
    pub const ORDER_LIST: Name = Name::new("gpu.order.list");
    pub const OUTPUT_READ: Name = Name::new("gpu.output.read");
    /// The order that stands under a caller's key, placing nothing (its names page, twelfth issue).
    pub const ORDER_BY_KEY: Name = Name::new("gpu.order.by_key");
    /// What became of a ticket, told to its lead alone: when it was authorised, and its order's id once one is placed.
    pub const ORDER_FOR_TICKET: Name = Name::new("gpu.order.for_ticket");
    /// A ticket's order, read by its lead.
    pub const ORDER_BOUND: Name = Name::new("gpu.order.bound");
    /// No ticket the caller leads stands under the id: also the word for one that is not authorised yet.
    pub const INVALID_BINDING: Name = Name::new("gpu.invalid_binding");
    /// A cancel by the caller's key under which no order stands: nothing was cancelled and nothing was placed.
    pub const NO_ORDER_UNDER_KEY: Name = Name::new("gpu.no_order_under_key");
    /// A read or a cancel of an order id under which no order stands.
    pub const NO_SUCH_ORDER: Name = Name::new("gpu.no_such_order");
    /// The kind of an order's state, heard to wake `train.take`.
    pub const ORDER_STATE: Name = Name::new("gpu.order_state");
    /// The end of an attempt whose program left by itself: with the exit 0 it succeeded.
    pub const EXITED: Name = Name::new("gpu.exited");
}

/// The names of the build cache (`buildcache`) a start with build steps calls, byte for byte from its published names.
pub mod buildcache {
    use core_pack_api::base::register::Name;
    /// The key of a step.
    pub const KEY: Name = Name::new("buildcache.key");
    /// The result a key holds for the caller: a hit, a miss, or results that differ.
    pub const LOOKUP: Name = Name::new("buildcache.lookup");
    /// Keeps what a step that succeeded made, under its key.
    pub const STORE: Name = Name::new("buildcache.store");
}

/// The name of `skills` this pack calls, byte for byte from its published names.
pub mod skills {
    use core_pack_api::base::register::Name;
    /// One version by its id, with its `SKILL.md` and the files beside it, which make the hash it is pinned by.
    pub const GET: Name = Name::new("skills.get");
}

/// Where a trained model takes its seat, byte for byte from `model-routing` and `typed-judgments`.
pub mod seat_keys {
    use core_pack_api::base::register::Name;
    /// For each role the offers that serve it, in order: what a bind of a role's seat changes.
    pub const MODEL_ROLES: Name = Name::new("model.roles");
    /// The role of the decision wire, the one seat a bind changes today.
    pub const DECISION_ROLE: &str = "judge.rung.decision_wire";
    /// The head of a question's seat. Nothing here binds one yet.
    pub const JUDGE_HEAD: Name = Name::new("judge.head");
}

/// The names of `model-routing` this pack calls, byte for byte from its published names.
pub mod models {
    use core_pack_api::base::register::Name;
    /// The offers that can serve a role for the caller, and for each that cannot, why.
    pub const OFFERS: Name = Name::new("model.offers");
    pub const MODEL_PUT: Name = Name::new("model.model.put");
    pub const OFFER_PUT: Name = Name::new("model.offer.put");
    /// The provider of the models that this machine serves itself.
    pub const THIS_MACHINE: &str = "this-machine";
}

/// The words a receipt or a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const RETURNED: Name = Name::new("train.returned");
    pub const CUSTODY_FAILED: Name = Name::new("train.custody_failed");
    pub const OVERLAP: Name = Name::new("train.overlap");
    pub const NOT_BETTER: Name = Name::new("train.not_better");
    pub const INPUT_UNREADABLE: Name = Name::new("train.input_unreadable");
    pub const NO_SUCH_RUN: Name = Name::new("train.no_such_run");
    pub const NO_SUCH_ENTRY: Name = Name::new("train.no_such_entry");
    pub const WRONG_STATE: Name = Name::new("train.wrong_state");
    pub const SET_EMPTY: Name = Name::new("train.set_empty");
    pub const NOT_FINITE: Name = Name::new("train.not_finite");
    pub const NOT_THIS_RESULT: Name = Name::new("train.not_this_result");
    pub const TOO_LARGE: Name = Name::new("train.too_large");
    pub const ORDER_REFUSED: Name = Name::new("train.order_refused");
    /// A part of the run's set was erased or discarded after the cut: a start needs a new prepare.
    pub const PART_GONE: Name = Name::new("train.part_gone");
    /// The port `train.compute` has no stop: a run sent out is stopped at the service, not by `train.cancel`.
    pub const OUTSIDE_NOT_STOPPABLE: Name = Name::new("train.outside_not_stoppable");
    /// A run still dispatching here has no order this act can find by the run's key: the run's starter settles it
    /// at the run's own place, or the Owner gives it up (`train.give_up` finds the order by gpu-jobs' list and read).
    pub const DISPATCH_NOT_SETTLED: Name = Name::new("train.dispatch_not_settled");
    /// The state's word of a run given up by `train.give_up`.
    pub const GIVEN_UP: Name = Name::new("train.given_up");
    /// The state's word of a run the Owner gave up while gpu-jobs could not answer: an order of the run may still
    /// stand there (the loss `train.give_up` declares).
    pub const GIVEN_UP_ORDER_MAY_STAND: Name = Name::new("train.given_up.order_may_stand");
    /// A base pin no kept manifest holds, file for file: nothing starts on it.
    pub const BASE_NOT_KEPT: Name = Name::new("train.base_not_kept");
    /// A version no start can use: it is not in use, its files hold none the command names, or they are not the
    /// files the run pinned.
    pub const SKILL_UNFIT: Name = Name::new("train.skill_unfit");
    /// The evaluator holds other pins than it was sent for a version of a test: nothing was scored.
    pub const PIN_MISMATCH: Name = Name::new("train.pin_mismatch");
    /// The evaluator has no room for a version of a test: nothing was scored.
    pub const INSUFFICIENT_MEMORY: Name = Name::new("train.insufficient_memory");
    /// The evaluator did not answer for both versions of a test, whole and as it was asked: nothing was scored.
    pub const NOT_EVALUATED: Name = Name::new("train.not_evaluated");
    /// The seat's role does not reach the result here, so a bind of it would leave the role without an answer, or with
    /// another model's: nothing stays bound.
    pub const NOT_SERVED: Name = Name::new("train.not_served");
    /// The run's seat is not one a bind can change, or its entry in `model.roles` is not a list of offers.
    pub const SEAT_UNFIT: Name = Name::new("train.seat_unfit");
    /// A file of the run's training part on the machine's disk has another length or hash than the plan pinned: the
    /// machine starts nothing, and says which file (`oneiron train-stage`, the scope's refusal).
    pub const DATA_CHANGED: Name = Name::new("train.data_changed");
    /// A start names a checkpoint to go on from that no run the caller sees kept: nothing is pinned and no card is
    /// taken.
    pub const CHECKPOINT_NOT_KEPT: Name = Name::new("train.checkpoint_not_kept");
    /// A record a program handed back is missing, too large, or not names, finite numbers and unit words.
    pub const RECORD_UNFIT: Name = Name::new("train.record_unfit");
    /// Why a run is given up whose build step ended with an exit other than 0: the unit ended there, before the
    /// program, and `train.read` names the step and the output its log is read from.
    pub const BUILD_FAILED: Name = Name::new("train.build_failed");
    /// The build cache did not answer for a step of a run's start, or no longer serves the result the start pinned
    /// for it: nothing of that result is handed out, and the run is started again.
    pub const BUILD_NOT_SERVED: Name = Name::new("train.build_not_served");

    pub const ERROR_WORDS: &[Name] = &[
        CUSTODY_FAILED,
        OVERLAP,
        NOT_BETTER,
        INPUT_UNREADABLE,
        NO_SUCH_RUN,
        NO_SUCH_ENTRY,
        WRONG_STATE,
        SET_EMPTY,
        NOT_FINITE,
        NOT_THIS_RESULT,
        TOO_LARGE,
        ORDER_REFUSED,
        PART_GONE,
        OUTSIDE_NOT_STOPPABLE,
        DISPATCH_NOT_SETTLED,
        BASE_NOT_KEPT,
        SKILL_UNFIT,
        PIN_MISMATCH,
        INSUFFICIENT_MEMORY,
        NOT_EVALUATED,
        NOT_SERVED,
        SEAT_UNFIT,
        CHECKPOINT_NOT_KEPT,
        RECORD_UNFIT,
        BUILD_NOT_SERVED,
    ];
    pub const RECEIPT_WORDS: &[Name] =
        &[RETURNED, GIVEN_UP, GIVEN_UP_ORDER_MAY_STAND, BUILD_FAILED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TrainBody {
    TrainBody::new()
}
