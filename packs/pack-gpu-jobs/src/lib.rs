//! The **GPU jobs** pack: which machine runs a work order, and when.
//!
//! The one decision it hides: the typed request of an order, whether an order fits a machine and every reason why
//! it does not, who starts first and where, and what follows an attempt's end. How one platform fences a workload
//! is the port [`ports::SCOPE`] (the base host of that platform fills it); renting a box at one provider is a
//! provider pack behind [`ports::RENT`]; a model that may choose among the lawful options of a slot is behind
//! [`ports::DECIDE`]. How a lane's seconds are divided is another pack's; its port says what part of its
//! allowance a lane has used ([`ports::LANE_SHARE_USED`]).
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. Every name the pack declares is a constant
//! of this file.
//!
//! Modules: [`forms`] (rows, inputs, outputs and the ports' forms); the pure rules, values in and values out:
//! [`fit`] with [`device`] and [`scope_bounds`] (whether an order fits a machine), [`blocker`] (the one list of
//! reasons), [`rank`] and [`place`] (who starts first, and where), [`after`] (what follows an
//! attempt's end), [`decider`] (a slot and its lawful options), [`pin`] (the pinned workload and its shape),
//! [`quote`], [`step`] and [`write_off`] (the quote, the end and the write-off of a rented attempt), [`stop`] (what a
//! graceful and a force stop ask of a running job next);
//! `body` (the verbs and the two loops).

pub mod after;
pub mod blocker;
mod body;
pub mod decider;
pub mod declaration;
pub mod device;
pub mod fit;
pub mod fleet;
pub mod forms;
pub mod pin;
pub mod place;
pub mod quote;
pub mod rank;
pub mod scope_bounds;
pub mod step;
pub mod stop;
pub mod write_off;

#[cfg(test)]
mod tests;

pub use body::GpuBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name.
// CHOICE[GQ-5]: the name stays `gpu`; every name below is spelled under it, so `compute` is one edit of this file
// before the first row is stored.
pub const PACK: Name = Name::new("gpu");

/// Its kinds of row. Every kind sits in a plain table of its own name.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A pinned workload, keyed by its digest. Written once.
    pub const WORKLOAD: Name = Name::new("gpu.workload");
    /// An order, keyed by the order's id (made from the placing act's id). Written once.
    pub const ORDER: Name = Name::new("gpu.order");
    /// Ticket at one place -> order key reserved by the lead.
    pub const TICKET: Name = Name::new("gpu.ticket");
    /// The frozen authority and whether it has been exercised, beside the order.
    pub const BINDING: Name = Name::new("gpu.binding");
    /// That an order is open, keyed by the order's id.
    pub const OPEN: Name = Name::new("gpu.open");
    /// Why an order was cancelled, keyed by the order's id.
    pub const CANCEL: Name = Name::new("gpu.cancel");
    /// An order's state, keyed by the order's id; written by the placing side.
    pub const ORDER_STATE: Name = Name::new("gpu.order_state");
    /// The first terminal state of an order, written once for packs that hear its end.
    pub const ORDER_TERMINAL: Name = Name::new("gpu.order_terminal");
    /// The caller's disposition of a waiting order, beside the order, never part of its pin.
    pub const STEER: Name = Name::new("gpu.order_steer");
    /// Where a waiting order stands in the line (`forms::OrderStands`), keyed by the order's id; written by the placing
    /// side, and there only while the order waits for a card or behind another order.
    pub const STANDS: Name = Name::new("gpu.order_stands");
    /// A placement, keyed by the order's id, `/`, then the attempt's number; written once by the placing side.
    pub const PLACEMENT: Name = Name::new("gpu.placement");
    /// An attempt, keyed as its placement; written by the serving side, and by the placing side once, only while
    /// no row stands, for a placement no machine took in its start window.
    pub const ATTEMPT: Name = Name::new("gpu.attempt");
    /// What an attempt ran on (`forms::RanOn`), keyed as the attempt: written once, by the serving side, as the scope
    /// that started it tells it.
    pub const RAN_ON: Name = Name::new("gpu.attempt_ran_on");
    /// What the host of an attempt said when it failed to make or start the attempt's unit, which never ran (text:
    /// the command it ran, how it ended, what it wrote), keyed as the attempt: written once, by the serving side, as
    /// the scope tells it.
    pub const SAID: Name = Name::new("gpu.attempt_said");
    /// An output that came home, keyed by the order's id, `/`, the attempt's number, `/`, the output's name.
    pub const OUTPUT: Name = Name::new("gpu.output");
    /// What a machine can run and what runs there, keyed by the machine's id; made again, never restored.
    pub const OFFER: Name = Name::new("gpu.offer");
    /// A rented box, keyed by the box's id (made from the rent act's id).
    pub const BOX: Name = Name::new("gpu.box");
    /// The moment the Owner last cleared a machine's drain, keyed by the machine's id; written by the clear alone.
    pub const DRAIN_CLEAR: Name = Name::new("gpu.drain_clear");
    /// A box a provider's sweep showed under the vault's label that no `gpu.box` row knows, keyed by an id made of
    /// its provider, its account and the provider's name of it. Ids, that name and a status: no content.
    pub const UNKNOWN_BOX: Name = Name::new("gpu.unknown_box");
    /// Beside a box (`<box id>/`): a request to take the box down is held for an ask. It goes with the box's erase.
    pub const BOX_DOWN: Name = Name::new("gpu.box_down");
    /// The scope behind this offer and the signed execution revision its last pass ran under.
    pub const DRAIN_ACK: Name = Name::new("gpu.drain_ack");
    /// Last confirmed provider term, beside the box it describes.
    pub const LANE_TERM: Name = Name::new("gpu.lane_term");
    /// One observed attempt cost on the home issuer, keyed by order and attempt number.
    pub const COST: Name = Name::new("gpu.cost");
    /// One immutable terminal result published for a bound order.
    pub const RESULT: Name = Name::new("gpu.result");
    /// One owed delivery report bound to the terminal result.
    pub const REPORT: Name = Name::new("gpu.report");
    /// Whether the published result is unread by its lead.
    pub const RESULT_UNREAD: Name = Name::new("gpu.result_unread");
    /// Per-report intake, acknowledgement and explicit successor state beside the order.
    pub const REPORT_PROGRESS: Name = Name::new("gpu.report_progress");
    /// Who has one attempt of an order that may rent, or since when it only waits for a busy home; keyed as its
    /// placement. The placing side and the rent write it, each as it read it. A claim nobody has leaves its last
    /// round there when it goes.
    pub const CLAIM: Name = Name::new("gpu.claim");
    pub const ALL: &[Name] = &[
        WORKLOAD,
        ORDER,
        OPEN,
        CANCEL,
        ORDER_STATE,
        ORDER_TERMINAL,
        STEER,
        STANDS,
        PLACEMENT,
        ATTEMPT,
        OUTPUT,
        OFFER,
        BOX,
        DRAIN_CLEAR,
        UNKNOWN_BOX,
        BOX_DOWN,
        TICKET,
        BINDING,
        DRAIN_ACK,
        LANE_TERM,
        COST,
        RESULT,
        REPORT,
        RESULT_UNREAD,
        REPORT_PROGRESS,
        CLAIM,
        RAN_ON,
        SAID,
    ];
    /// The rows that go with a box's erase.
    pub const OF_A_BOX: &[Name] = &[BOX_DOWN, LANE_TERM];
    /// The rows that go with an order's erase.
    pub const OF_AN_ORDER: &[Name] = &[
        OPEN,
        CANCEL,
        ORDER_STATE,
        ORDER_TERMINAL,
        STEER,
        STANDS,
        PLACEMENT,
        ATTEMPT,
        OUTPUT,
        BINDING,
        COST,
        RESULT,
        REPORT,
        RESULT_UNREAD,
        REPORT_PROGRESS,
        CLAIM,
        RAN_ON,
        SAID,
    ];
}

/// Its verbs. Each is also the power a caller's Grant must name, but for the two that say another's.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const WORKLOAD_READ: Name = Name::new("gpu.workload.read");
    pub const ORDER_READ: Name = Name::new("gpu.order.read");
    pub const ORDER_LIST: Name = Name::new("gpu.order.list");
    /// The order that stands under a caller's key, or nothing: it places nothing.
    pub const ORDER_BY_KEY: Name = Name::new("gpu.order.by_key");
    pub const MACHINE_ADMISSION: Name = Name::new("gpu.machine.admission");
    pub const MACHINE_LIST: Name = Name::new("gpu.machine.list");
    pub const OUTPUT_READ: Name = Name::new("gpu.output.read");
    pub const WORKLOAD_PIN: Name = Name::new("gpu.workload.pin");
    pub const WORKLOAD_WITHDRAW: Name = Name::new("gpu.workload.withdraw");
    pub const ORDER_PLACE: Name = Name::new("gpu.order.place");
    pub const ORDER_AUTHORIZE: Name = Name::new("gpu.order.authorize");
    pub const ORDER_PLACE_BOUND: Name = Name::new("gpu.order.place_bound");
    pub const ORDER_BOUND: Name = Name::new("gpu.order.bound");
    pub const ORDER_FOR_TICKET: Name = Name::new("gpu.order.for_ticket");
    /// An order that the operator approved for the lead who calls, by its name: what stands of it, or that it can be
    /// submitted. Under the power of `ORDER_FOR_TICKET`.
    pub const ORDER_APPROVED: Name = Name::new("gpu.order.approved");
    /// Submits that order in the words it was approved in, under the power of `ORDER_AUTHORIZE`. A program may call it:
    /// it brings a name and never an order.
    pub const ORDER_SUBMIT: Name = Name::new("gpu.order.submit");
    /// The same body as `place`, for a workload that opens a network: a send, which asks.
    pub const ORDER_PLACE_OPEN: Name = Name::new("gpu.order.place_open");
    pub const ORDER_CANCEL: Name = Name::new("gpu.order.cancel");
    pub const ORDER_STEER: Name = Name::new("gpu.order.steer");
    /// The Owner closes an attempt whose end cannot be confirmed; its order then starts nothing more.
    pub const ATTEMPT_WRITE_OFF: Name = Name::new("gpu.attempt.write_off");
    /// The provider's quote of a box for an order's next attempt: the amount the frame of a rent carries.
    pub const BOX_QUOTE: Name = Name::new("gpu.box.quote");
    pub const BOX_RENT: Name = Name::new("gpu.box.rent");
    pub const BOX_LET_GO: Name = Name::new("gpu.box.let_go");
    /// The Owner ends a box whose create's word never came, after the wait of `gpu.write_off.wait_ms`.
    pub const BOX_WRITE_OFF: Name = Name::new("gpu.box.write_off");
    /// The entry that fills `gpu.rent.up_told`: only the core calls it, for a provider's own act.
    pub const BOX_UP_TOLD: Name = Name::new("gpu.box.up_told");
    /// The entry that fills `gpu.rent.report`: what a provider's sweep shows is recorded, and nothing is sent.
    pub const BOX_REPORT: Name = Name::new("gpu.box.report");
    /// The boxes a sweep showed that no row knows. The Owner's.
    pub const UNKNOWN_BOX_LIST: Name = Name::new("gpu.unknown_box.list");
    /// The Owner lets an unknown box go: one request to its provider. Final.
    pub const UNKNOWN_BOX_LET_GO: Name = Name::new("gpu.unknown_box.let_go");
    pub const MACHINE_CLEAR_DRAIN: Name = Name::new("gpu.machine.clear_drain");
    pub const RESULT_OBSERVE: Name = Name::new("gpu.result.observe");
    pub const RESULT_FINISH: Name = Name::new("gpu.result.finish");
    pub const RESULT_READ: Name = Name::new("gpu.result.read");
    pub const RESULT_DELIVERY: Name = Name::new("gpu.result.delivery");
    pub const RESULT_RECONCILE: Name = Name::new("gpu.result.reconcile");
    pub const ORDER_STATUS: Name = Name::new("gpu.order.status");
    pub const REPORT_PAGE: Name = Name::new("gpu.report.page");
    pub const REPORT_INTAKE: Name = Name::new("gpu.report.intake");
    pub const REPORT_ACK: Name = Name::new("gpu.report.ack");
    pub const REPORT_HANDOVER: Name = Name::new("gpu.report.handover");
}

/// Its two jobs, each also a verb of the same name: the placing loop (the home machine) and the serving loop.
pub mod jobs {
    use core_pack_api::base::register::Name;
    pub const LOOP_PLACE: Name = Name::new("gpu.loop.place");
    pub const LOOP_SERVE: Name = Name::new("gpu.loop.serve");
}

/// The effects its verbs reach. None is guarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const ROWS: Name = Name::new("gpu.rows");
    pub const LAUNCH: Name = Name::new("gpu.launch");
    pub const STOP: Name = Name::new("gpu.stop");
    pub const RENT: Name = Name::new("gpu.rent");
    pub const ALL: &[Name] = &[ROWS, LAUNCH, STOP, RENT];
}

/// Its Setting keys. The risky keys are listed in `RISKY`.
pub mod keys {
    use crate::fleet::{card, pool};
    use core_pack_api::base::register::Name;
    /// RISKY. `on` (default), `off`, `paused`, `draining`: a paired machine runs work until the Owner says otherwise.
    pub const MACHINE_EXECUTION: Name = Name::new("gpu.machine.execution");
    /// RISKY. The network modes a workload may open on the machine; default none.
    pub const MACHINE_NETWORK: Name = Name::new("gpu.machine.network");
    /// RISKY. A provider account to the lines that may pay under it; default empty: no account is used.
    pub const RENT_ACCOUNTS: Name = Name::new("gpu.rent.accounts");
    /// RISKY. How long an attempt's end must stay unconfirmed before the Owner may write it off, and before a box a claim
    /// paid for, whose machine is not heard of, is taken down.
    pub const WRITE_OFF_WAIT_MS: Name = Name::new("gpu.write_off.wait_ms");
    /// RISKY. How long a stopped box keeps its disk, inside the quote, and how long a box a claim paid for stands with its
    /// card unused.
    pub const RENT_KEEP_OUTPUT_MS: Name = Name::new("gpu.rent.keep_output_ms");
    /// RISKY. Workload digests allowed for one machine and work role. Not set by default: every one is.
    pub const LANE_ENTRIES: Name = Name::new("gpu.machine.lane_entries");
    /// RISKY. Measured host pressure above this permille closes admission (smaller is stricter). Not set by default:
    /// pressure closes nothing.
    pub const MACHINE_PRESSURE_HIGH_PERMILLE: Name =
        Name::new("gpu.machine.pressure_high_permille");
    /// RISKY. Measured available RAM below this permille of total closes admission (larger is stricter). Not set by
    /// default: there is no floor.
    pub const MACHINE_FREE_FLOOR_PERMILLE: Name = Name::new("gpu.machine.free_floor_permille");
    /// RISKY. Company worlds (hex ids) sharing home machines by duration. Empty by default.
    pub const STEER_WORLDS: Name = Name::new("gpu.order.steer.worlds");
    pub const RISKY: &[Name] = &[
        MACHINE_EXECUTION,
        MACHINE_NETWORK,
        RENT_ACCOUNTS,
        LANE_ENTRIES,
        WRITE_OFF_WAIT_MS,
        RENT_KEEP_OUTPUT_MS,
        OFFER_STALE_AFTER_MS,
        SCOPE_FILLED_BY,
        MODELS_FILLED_BY,
        ROOM_FILLED_BY,
        STEER_WORLDS,
        MACHINE_PRESSURE_HIGH_PERMILLE,
        MACHINE_FREE_FLOOR_PERMILLE,
        crate::fleet::retire::COLD_AFTER_MS,
        crate::fleet::retire::MAY,
        pool::ACCOUNTS,
        pool::CARRIER,
        pool::RATES,
        pool::QUANTUM_MS,
        pool::ASK_GAP_MS,
        pool::EARLY_GAP_MS,
        pool::REFUSED_ROUNDS,
        pool::FULL_MS,
        pool::READING_STALE_MS,
        card::DATA,
    ];

    pub const MACHINE_KEEP_FREE: Name = Name::new("gpu.machine.keep_free");
    /// The work roles a machine takes. Not set by default: every role.
    pub const MACHINE_WORK_ROLES: Name = Name::new("gpu.machine.work_roles");
    pub const MACHINE_ACCEPTS: Name = Name::new("gpu.machine.accepts");
    pub const LOOP_PLACE_EVERY: Name = Name::new("gpu.loop.place_every");
    pub const LOOP_SERVE_EVERY: Name = Name::new("gpu.loop.serve_every");
    pub const RETRY: Name = Name::new("gpu.retry");
    pub const CAPS: Name = Name::new("gpu.caps");
    pub const DECIDE_DEADLINE_MS: Name = Name::new("gpu.decide.deadline_ms");
    pub const DECIDE_PLACE_WAIT_REASK_MS: Name = Name::new("gpu.decide.place_wait_reask_ms");
    /// The rule that says which waiting order is served next: `by_share` (default) or `first_come` (`crate::rank`).
    pub const RANK_RULE: Name = Name::new("gpu.rank.rule");
    // Each of these six is not set by default: no cap.
    pub const RANK_OPTIONS_MAX: Name = Name::new("gpu.rank.options_max");
    pub const PLACE_OPTIONS_MAX: Name = Name::new("gpu.place.options_max");
    pub const WORKLOAD_ARGS_MAX: Name = Name::new("gpu.workload.args_max");
    pub const WORKLOAD_ARG_BYTES_MAX: Name = Name::new("gpu.workload.arg_bytes_max");
    pub const WORKLOAD_OUTPUTS_MAX: Name = Name::new("gpu.workload.outputs_max");
    pub const REQUEST_DEVICE_CLAIMS_MAX: Name = Name::new("gpu.request.device_claims_max");
    pub const QUOTE_VALID_MS: Name = Name::new("gpu.quote.valid_ms");
    /// How long after a request to take a box down the placing loop asks again, when the provider still shows the box.
    pub const RENT_DOWN_AGAIN_AFTER_MS: Name = Name::new("gpu.rent.down_again_after_ms");
    /// How many seconds every home that could run an order must have been busy, without a break, before a box is
    /// proposed for it.
    pub const RENT_OVERFLOW_AFTER_SECS: Name = Name::new("gpu.rent.overflow_after_secs");
    /// RISKY. An offer older than this is the offer of a machine that went away: it is not ready, nothing is placed
    /// on it, and its open attempts are written unconfirmed. A placement no machine took for this long is written
    /// unconfirmed, and its machine starts it no more. A value under two cadences of the serving loop is read as two
    /// cadences (the old key, `jobs.status.stale_after_steps`, counted steps and meant two); no other floor.
    pub const OFFER_STALE_AFTER_MS: Name = Name::new("gpu.offer.stale_after_ms");
    /// The pack that fills `gpu.scope` on a machine; empty (default): the machine launches nothing.
    pub const SCOPE_FILLED_BY: Name = Name::new("gpu.scope.filled_by");
    /// RISKY. The pack that fills `model.catalogue` for detached job tickets; default `model`.
    pub const MODELS_FILLED_BY: Name = Name::new("gpu.models.filled_by");
    /// RISKY. The pack that fills `talk.room` for room membership and carry standing; default `talk`.
    pub const ROOM_FILLED_BY: Name = Name::new("gpu.room.filled_by");
    /// The pack that fills `gpu.decide`; empty (default): the default rule decides every slot.
    pub const DECIDE_FILLED_BY: Name = Name::new("gpu.decide.filled_by");
}

/// The ports it offers, each with its operations. Every operation answers inside the vault's machines: ONE pack
/// fills it for one call, and this pack names that pack from a Setting of its own.
pub mod ports {
    use core_pack_api::base::register::Name;
    /// How one platform fences a workload. Filled by the pack `gpu.scope.filled_by` names on the machine.
    pub const SCOPE: Name = Name::new("gpu.scope");
    /// What the machine is and what runs there: request nothing, answer `forms::ScopeFacts`. A read.
    pub const SCOPE_DESCRIBE: Name = Name::new("gpu.scope.describe");
    /// Start one workload under a key: request `forms::ScopeLaunch`, answer `forms::ScopeState`. A write.
    pub const SCOPE_LAUNCH: Name = Name::new("gpu.scope.launch");
    /// Stop the workload of a key: request `forms::ScopeStop`, answer `forms::ScopeState`. A write; safe to repeat.
    /// Graceful, or no kind: the whole unit is told to end, and is killed once the job's own grace has passed. Force:
    /// the whole unit is killed at once, also while a graceful stop is under way.
    pub const SCOPE_STOP: Name = Name::new("gpu.scope.stop");
    /// What became of a key: request `forms::ScopeKey`, answer `forms::ScopeLookedUp` (a `forms::ScopeState`, and after
    /// it the stop the scope put to the key and its workload's latest complete checkpoint, then what the unit runs on,
    /// then what a unit on a rented box has written so far, then what its host said when it failed to make or start the
    /// unit, when it can tell). A read.
    pub const SCOPE_LOOK_UP: Name = Name::new("gpu.scope.look_up");
    /// A stretch of one output's bytes: request `forms::ScopeOutputAsk`, answer the bytes. A read.
    pub const SCOPE_OUTPUT: Name = Name::new("gpu.scope.output");
    /// A signal for the workload of a key (a checkpoint, the warning before its maximum): request
    /// `forms::ScopeSignal`, answer `forms::ScopeState`. A write; safe to repeat.
    pub const SCOPE_SIGNAL: Name = Name::new("gpu.scope.signal");
    /// The scope may clean the payload of an ended key, no output of which is owed any more: request
    /// `forms::ScopeKey`, answer `forms::ScopeState`. A write.
    pub const SCOPE_FORGET: Name = Name::new("gpu.scope.forget");

    /// How a box is rented at one provider. Filled by the provider pack an entry of `gpu.rent.accounts` names.
    pub const RENT: Name = Name::new("gpu.rent");
    /// What a box of a class costs: request `forms::RentQuoteAsk`, answer `forms::RentTerms`. A read.
    pub const RENT_QUOTE: Name = Name::new("gpu.rent.quote");
    /// Bring a box up under a key: request `forms::RentUp`, answer `forms::RentState`. A write.
    pub const RENT_UP: Name = Name::new("gpu.rent.up");
    /// Take a box down: request `forms::RentDown`, answer `forms::RentState`. A write.
    pub const RENT_DOWN: Name = Name::new("gpu.rent.down");
    /// Read a key at the provider: request `forms::RentLookUp`, answer `forms::RentState`.
    /// An Up answer may append (confirmed, revision, expires_at) for that key.
    pub const RENT_LOOK_UP: Name = Name::new("gpu.rent.look_up");
    /// The core's word on a create, handed on by the provider's pack from its outcome entry: request
    /// `forms::UpTold`, no answer bytes. THIS pack fills it (entry `gpu.box.up_told`); a provider calls it.
    pub const RENT_UP_TOLD: Name = Name::new("gpu.rent.up_told");
    /// What a provider's sweep shows under the vault's label at one account: request `forms::RentReport`, no answer
    /// bytes. THIS pack fills it (entry `gpu.box.report`); a provider calls it.
    pub const RENT_REPORT: Name = Name::new("gpu.rent.report");

    /// A model that may choose among the lawful options of a slot. Filled by the pack `gpu.decide.filled_by` names.
    pub const DECIDE: Name = Name::new("gpu.decide");
    /// One slot: request `forms::SlotAsk`, answer `forms::SlotAnswer`. A read.
    pub const DECIDE_CHOOSE: Name = Name::new("gpu.decide.choose");
    /// The orders that the operator approved for a lead. The host fills it: no pack can say that one is approved.
    pub const APPROVED: Name = Name::new("gpu.approved");
    /// One by its name: request `forms::ApprovedAsk`, answer `forms::ApprovedOrder` or nothing. A read.
    pub const APPROVED_ORDER: Name = Name::new("gpu.approved.order");
    /// The model pack's catalogue port and operation called by `gpu.order.authorize` and `gpu.order.place_bound`.
    pub const MODEL_CATALOGUE: Name = Name::new("model.catalogue");
    pub const MODEL_CATALOGUE_FOR_LEAD: Name = Name::new("model.catalogue.for_lead");
    /// The talk pack's room port and operation called for room membership and `talk.carry` standing.
    pub const TALK_ROOM: Name = Name::new("talk.room");
    pub const TALK_ROOM_STANDING: Name = Name::new("talk.room.standing");
    /// The lane economy's port and, under the same name, its one operation, called by the placing loop: what part of its
    /// allowance the lane of a project has used in its running period. That pack fills it itself.
    pub const LANE_SHARE_USED: Name = Name::new("lane.share_used");
}

/// The purposes of its ids.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A pending wake at one exact place and predecessor generation.
    pub const WAKE_ORDER: Purpose = Purpose::new("gpu.wake_order");
    /// An order's id, from the id of the placing act.
    pub const ORDER: Purpose = Purpose::new("gpu.order");
    /// A workload's digest, from the bytes of its pin.
    pub const WORKLOAD: Purpose = Purpose::new("gpu.workload");
    /// A box's id, from the id of the rent act.
    pub const BOX: Purpose = Purpose::new("gpu.box");
    /// The key one attempt is known by at a scope and at a provider: from the order's id and the attempt's number.
    pub const ATTEMPT_KEY: Purpose = Purpose::new("gpu.attempt_key");
    /// An order's id when its caller gave a key: from the place of the call, the one the act is for, and the key.
    pub const ORDER_BY_KEY: Purpose = Purpose::new("gpu.order_by_key");
    /// An unknown box's id: from its provider, its account and the provider's name of it.
    pub const UNKNOWN_BOX: Purpose = Purpose::new("gpu.unknown_box");
    /// A published terminal result handle, from vault and order.
    pub const RESULT: Purpose = Purpose::new("gpu.result");
    /// A published delivery report id, from vault and order.
    pub const REPORT: Purpose = Purpose::new("gpu.report");
    /// A request to retire a lane, from the act that made it.
    pub const RETIRE: Purpose = Purpose::new("gpu.retire");
    /// One exact step of a box towards it: what it may copy, or what it may remove.
    pub const RETIRE_STEP: Purpose = Purpose::new("gpu.retire_step");
    /// A set of files, from every name, length and content in it.
    pub const RETIRE_FILES: Purpose = Purpose::new("gpu.retire_files");
    /// The want a direct booking asks the pool with: from its order and the number of the ask.
    pub const CARD_WANT: Purpose = Purpose::new("gpu.card_want");
    pub const ALL: &[Purpose] = &[
        ORDER,
        ORDER_BY_KEY,
        WORKLOAD,
        BOX,
        ATTEMPT_KEY,
        UNKNOWN_BOX,
        RESULT,
        REPORT,
        WAKE_ORDER,
        RETIRE,
        RETIRE_STEP,
        RETIRE_FILES,
        CARD_WANT,
    ];
}

/// The ONE list of words: what a refusal ends in, why an order waits (a blocker's word) and how an attempt ended
/// (an end's cause). The placing side, the serving side and the reads all use these.
pub mod words {
    use core_pack_api::base::register::Name;
    // A call that cannot be read or names nothing.
    pub const INPUT_UNREADABLE: Name = Name::new("gpu.input_unreadable");
    pub const NO_SUCH_ENTRY: Name = Name::new("gpu.no_such_entry");
    pub const NO_SUCH_WORKLOAD: Name = Name::new("gpu.no_such_workload");
    pub const NO_SUCH_ORDER: Name = Name::new("gpu.no_such_order");
    pub const NO_SUCH_ATTEMPT: Name = Name::new("gpu.no_such_attempt");
    pub const NO_SUCH_BOX: Name = Name::new("gpu.no_such_box");
    pub const NOT_ISSUER: Name = Name::new("gpu.not_issuer");
    pub const LANE_CLOSED: Name = Name::new("gpu.lane_closed");
    pub const NO_SUCH_MACHINE: Name = Name::new("gpu.no_such_machine");
    // A pin or an order that is refused as it stands.
    pub const WORKLOAD_SHAPE: Name = Name::new("gpu.workload_shape");
    pub const WORKLOAD_WITHDRAWN: Name = Name::new("gpu.workload_withdrawn");
    pub const ORDER_CLOSED: Name = Name::new("gpu.order_closed");
    pub const ORDER_HELD: Name = Name::new("gpu.order_held");
    pub const ORDER_NOT_HELD: Name = Name::new("gpu.order_not_held");
    pub const ORDER_CLAIMED: Name = Name::new("gpu.order_claimed");
    pub const ORDER_NOT_LOCAL: Name = Name::new("gpu.order_not_local");
    pub const ORDER_STEER_CRITICAL: Name = Name::new("gpu.order_steer_critical");
    pub const ORDER_STEER_HIGH: Name = Name::new("gpu.order_steer_high");
    pub const ORDER_STEER_MIDDLE: Name = Name::new("gpu.order_steer_middle");
    pub const ORDER_STEER_LOW: Name = Name::new("gpu.order_steer_low");
    /// The workload opens a network: place it with `gpu.order.place_open`.
    pub const NEEDS_PLACE_OPEN: Name = Name::new("gpu.needs_place_open");
    pub const REQUEST_ABOVE_WORKLOAD: Name = Name::new("gpu.request_above_workload");
    pub const REQUEST_SHAPE: Name = Name::new("gpu.request_shape");
    pub const CUTOFF_NEEDED: Name = Name::new("gpu.cutoff_needed");
    // Why an order cannot run on a machine now (a blocker), and why a launch is refused there.
    pub const NO_MACHINE: Name = Name::new("gpu.no_machine");
    pub const NOT_THIS_MACHINE: Name = Name::new("gpu.not_this_machine");
    pub const MACHINE_NOT_READY: Name = Name::new("gpu.machine_not_ready");
    pub const MACHINE_DRAINING: Name = Name::new("gpu.machine_draining");
    /// `gpu.machine.execution` is not `on` there.
    pub const EXECUTION_OFF: Name = Name::new("gpu.execution_off");
    /// `gpu.machine.network` does not allow the workload's network there.
    pub const NETWORK_CLOSED: Name = Name::new("gpu.network_closed");
    pub const NO_SCOPE: Name = Name::new("gpu.no_scope");
    pub const BOUND_MISSING: Name = Name::new("gpu.bound_missing");
    pub const NO_TOOL: Name = Name::new("gpu.no_tool");
    pub const NO_DEVICE: Name = Name::new("gpu.no_device");
    pub const ABOVE_CEILING: Name = Name::new("gpu.above_ceiling");
    pub const DEVICE_BUSY: Name = Name::new("gpu.device_busy");
    pub const MEMORY_BUSY: Name = Name::new("gpu.memory_busy");
    pub const THREADS_BUSY: Name = Name::new("gpu.threads_busy");
    pub const DISK_SHORT: Name = Name::new("gpu.disk_short");
    /// Nobody can vouch for a disk the workload names: it has no fresh measure, or it is not the leased volume.
    pub const DISK_UNKNOWN: Name = Name::new("gpu.disk_unknown");
    pub const KEEP_FREE: Name = Name::new("gpu.keep_free");
    pub const PRESSURE_HIGH: Name = Name::new("gpu.pressure_high");
    pub const FREE_MEMORY_LOW: Name = Name::new("gpu.free_memory_low");
    pub const PRESSURE_UNKNOWN: Name = Name::new("gpu.pressure_unknown");
    pub const FREE_MEMORY_UNKNOWN: Name = Name::new("gpu.free_memory_unknown");
    pub const RESUMABLE_ONLY: Name = Name::new("gpu.resumable_only");
    pub const WARM_INPUT_ABSENT: Name = Name::new("gpu.warm_input_absent");
    pub const AFTER_ORDER: Name = Name::new("gpu.after_order");
    pub const CAP_FULL: Name = Name::new("gpu.cap_full");
    pub const RETRY_NOT_BEFORE: Name = Name::new("gpu.retry_not_before");
    pub const ATTEMPT_OPEN: Name = Name::new("gpu.attempt_open");
    /// An attempt whose end is not known: it is not launched again.
    pub const ATTEMPT_UNCONFIRMED: Name = Name::new("gpu.attempt_unconfirmed");
    pub const WAIT_OVER: Name = Name::new("gpu.wait_over");
    /// The job waits for the daily hours of its kind (`gpu.window.hours`).
    pub const WINDOW_CLOSED: Name = Name::new("gpu.window_closed");
    /// The end its lead bound to the job came: nothing of it starts any more.
    pub const END_PASSED: Name = Name::new("gpu.end_passed");
    /// The machine's snapshot does not show the storage the job's lead named.
    pub const STORAGE_ABSENT: Name = Name::new("gpu.storage_absent");
    // A rented box.
    /// `gpu.rent.accounts` names no account for the order's line.
    pub const NO_ACCOUNT: Name = Name::new("gpu.no_account");
    pub const BOX_HAS_NO_END: Name = Name::new("gpu.box_has_no_end");
    /// The line in the frame of a rent is not the line the order named in `rent_from`.
    pub const NOT_THE_ORDERS_LINE: Name = Name::new("gpu.not_the_orders_line");
    /// A box already stands for this attempt of the order: one attempt, one box.
    pub const BOX_STANDS: Name = Name::new("gpu.box_stands");
    pub const QUOTE_SHORT: Name = Name::new("gpu.quote_short");
    /// The frame of a rent carries more than the provider's quote: the amount of a rent is the quote, never a ceiling.
    pub const AMOUNT_NOT_THE_QUOTE: Name = Name::new("gpu.amount_not_the_quote");
    pub const QUOTE_STALE: Name = Name::new("gpu.quote_stale");
    /// The reservation for a box did not fit a limit of its account: the order is held, and no other account is tried.
    pub const RENTED_CAP_REACHED: Name = Name::new("gpu.rented_cap_reached");
    /// A caller's key of `gpu.order.place` names an order that stands with another workload, request or limits.
    pub const KEY_OF_ANOTHER_ORDER: Name = Name::new("gpu.key_of_another_order");
    pub const INVALID_BINDING: Name = Name::new("gpu.invalid_binding");
    /// No order of this name is approved for the lead who calls.
    pub const ORDER_NOT_APPROVED: Name = Name::new("gpu.order_not_approved");
    /// A cancel by a caller's key found no order standing under it: nothing was cancelled and nothing was placed.
    pub const NO_ORDER_UNDER_KEY: Name = Name::new("gpu.no_order_under_key");
    /// The port's word for a filler of `gpu.rent`: it no longer gives the terms a rent was handed (its price list
    /// changed since the quote). Nothing was rented; the quote is read again.
    pub const RENT_TERMS_CHANGED: Name = Name::new("gpu.rent_terms_changed");
    /// A word of the port `gpu.rent`: a report holds a label that has not the form of a key's label. Nothing of
    /// such a report is recorded.
    pub const RENT_LABEL_MALFORMED: Name = Name::new("gpu.rent_label_malformed");
    /// The port's word in a look-up's `Refused`: the provider's last delete of the box failed. It is asked again at once.
    pub const RENT_DELETE_FAILED: Name = Name::new("gpu.rent_delete_failed");
    /// A box is not let go before its outputs are held elsewhere or `gpu.rent.keep_output_ms` has passed.
    pub const OUTPUTS_NOT_HELD: Name = Name::new("gpu.outputs_not_held");
    pub const WRITE_OFF_TOO_EARLY: Name = Name::new("gpu.write_off_too_early");
    // How an attempt ended (an end's cause).
    pub const NEVER_STARTED: Name = Name::new("gpu.never_started");
    pub const START_WINDOW_PASSED: Name = Name::new("gpu.start_window_passed");
    pub const LOST: Name = Name::new("gpu.lost");
    pub const EXITED: Name = Name::new("gpu.exited");
    pub const MEMORY_LIMIT: Name = Name::new("gpu.memory_limit");
    pub const DISK_LIMIT: Name = Name::new("gpu.disk_limit");
    pub const TIME_LIMIT: Name = Name::new("gpu.time_limit");
    pub const STOPPED: Name = Name::new("gpu.stopped");
    pub const REVOKED: Name = Name::new("gpu.revoked");
    pub const OUTPUT_MISMATCH: Name = Name::new("gpu.output_mismatch");
    /// The word a scope refuses an output's fetch with when its payload is gone for good; the word of that output's
    /// row. Any other refusal of a fetch proves nothing, and the output stays owed.
    pub const OUTPUT_GONE: Name = Name::new("gpu.output_gone");
    /// The Owner wrote the attempt off: its end was never confirmed.
    pub const WRITTEN_OFF: Name = Name::new("gpu.written_off");
    // A drain.
    pub const DRAIN_NOT_CLEARABLE: Name = Name::new("gpu.drain_not_clearable");
    /// The answer of a port's filler does not read as the port's form.
    pub const PORT_ANSWER_UNREADABLE: Name = Name::new("gpu.port_answer_unreadable");
    /// A call of a port names the row its request was made from, and this act is not shown that row: nothing is sent.
    pub const PORT_ROW_NOT_SHOWN: Name = Name::new("gpu.port_row_not_shown");
    pub const RESULT_CONFLICT: Name = Name::new("gpu.result_conflict");
    pub const RESULT_PENDING: Name = Name::new("gpu.result_pending");
    pub const RESULT_INVALID: Name = Name::new("gpu.result_invalid");
    pub const RESULT_DENIED: Name = Name::new("gpu.result_denied");
    pub const CANCELLED: Name = Name::new("gpu.cancelled");
    pub const REPORT_DENIED: Name = Name::new("gpu.report_denied");
    pub const REPORT_NOT_READY: Name = Name::new("gpu.report_not_ready");
    pub const REPORT_CONFLICT: Name = Name::new("gpu.report_conflict");

    pub const ALL: &[Name] = &[
        NOT_ISSUER,
        LANE_CLOSED,
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_WORKLOAD,
        NO_SUCH_ORDER,
        NO_SUCH_ATTEMPT,
        NO_SUCH_BOX,
        NO_SUCH_MACHINE,
        WORKLOAD_SHAPE,
        WORKLOAD_WITHDRAWN,
        ORDER_CLOSED,
        NEEDS_PLACE_OPEN,
        REQUEST_ABOVE_WORKLOAD,
        REQUEST_SHAPE,
        CUTOFF_NEEDED,
        ORDER_HELD,
        ORDER_NOT_HELD,
        ORDER_CLAIMED,
        ORDER_NOT_LOCAL,
        ORDER_STEER_CRITICAL,
        ORDER_STEER_HIGH,
        ORDER_STEER_MIDDLE,
        ORDER_STEER_LOW,
        NO_MACHINE,
        NOT_THIS_MACHINE,
        MACHINE_NOT_READY,
        MACHINE_DRAINING,
        EXECUTION_OFF,
        NETWORK_CLOSED,
        NO_SCOPE,
        BOUND_MISSING,
        NO_TOOL,
        NO_DEVICE,
        ABOVE_CEILING,
        DEVICE_BUSY,
        MEMORY_BUSY,
        THREADS_BUSY,
        DISK_SHORT,
        DISK_UNKNOWN,
        KEEP_FREE,
        PRESSURE_HIGH,
        FREE_MEMORY_LOW,
        PRESSURE_UNKNOWN,
        FREE_MEMORY_UNKNOWN,
        RESUMABLE_ONLY,
        WARM_INPUT_ABSENT,
        AFTER_ORDER,
        CAP_FULL,
        RETRY_NOT_BEFORE,
        ATTEMPT_OPEN,
        ATTEMPT_UNCONFIRMED,
        WAIT_OVER,
        WINDOW_CLOSED,
        END_PASSED,
        STORAGE_ABSENT,
        NO_ACCOUNT,
        BOX_HAS_NO_END,
        NOT_THE_ORDERS_LINE,
        BOX_STANDS,
        QUOTE_SHORT,
        AMOUNT_NOT_THE_QUOTE,
        QUOTE_STALE,
        RENTED_CAP_REACHED,
        RENT_TERMS_CHANGED,
        RENT_LABEL_MALFORMED,
        RENT_DELETE_FAILED,
        KEY_OF_ANOTHER_ORDER,
        NO_ORDER_UNDER_KEY,
        OUTPUTS_NOT_HELD,
        WRITE_OFF_TOO_EARLY,
        NEVER_STARTED,
        START_WINDOW_PASSED,
        LOST,
        EXITED,
        MEMORY_LIMIT,
        DISK_LIMIT,
        TIME_LIMIT,
        STOPPED,
        REVOKED,
        OUTPUT_MISMATCH,
        OUTPUT_GONE,
        WRITTEN_OFF,
        INVALID_BINDING,
        ORDER_NOT_APPROVED,
        DRAIN_NOT_CLEARABLE,
        PORT_ANSWER_UNREADABLE,
        PORT_ROW_NOT_SHOWN,
        RESULT_CONFLICT,
        RESULT_PENDING,
        RESULT_INVALID,
        RESULT_DENIED,
        CANCELLED,
        REPORT_DENIED,
        REPORT_NOT_READY,
        REPORT_CONFLICT,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> GpuBody {
    GpuBody::new()
}

/// Walk the forms of the GPU verbs and ports for the host's door.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    fleet::walk(w);
}
