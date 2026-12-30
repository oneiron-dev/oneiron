//! The Gate's own rows (step 2, 4.3: "the tables in force, receipts, held acts, keys of calls
//! already made"), their tables and the markers of work the Gate owes itself.

use core_base::register::Name;
use core_rows::store::{KindDecl, OverLive, RowIndex, Shape};

/// Receipts. They travel: proof is the vault's, not one machine's.
pub const TABLE_RECEIPT: Name = Name::new("gate.receipt");
/// The Owner's time-ordered list, in memory only. The head itself stays keyed by id.
pub const RECEIPT_BY_TIME: RowIndex = RowIndex {
    name: crate::core_body::part_b::vault::RECEIPT_BY_TIME,
    table: TABLE_RECEIPT,
    keys: crate::Gate::receipt_time_keys,
};
/// The heads by their actor (job oneiron-engine-perf-build-opus-20261229), in memory only as the time index is.
pub const RECEIPT_BY_ACTOR: RowIndex = RowIndex {
    name: crate::core_body::part_b::vault::RECEIPT_BY_ACTOR,
    table: TABLE_RECEIPT,
    keys: crate::Gate::receipt_actor_keys,
};
pub const KIND_RECEIPT: Name = Name::new("gate.receipt");
/// The receipt of an arrival (card T21): what a `receive` leaves in its own commit, the same form as a receipt.
/// It never travels: sent, it would be taken in with a receipt of its own, for ever. Replica's compare of two
/// copies leaves out this kind alone of the receipts, by this declaration.
pub const TABLE_RECEIPT_OF_ARRIVAL: Name = Name::new("gate.receipt_of_arrival");
pub const KIND_RECEIPT_OF_ARRIVAL: Name = Name::new("gate.receipt_of_arrival");
/// The lines of a receipt (card T21, "a head and lines"): one row for each row the act's commit put or deleted,
/// at that row's own place, so a reader and a machine are given the lines of the rows they may hold and no
/// other. A line travels with a row that travels. No line names a row of the Gate's own receipts
/// ([`is_receipt_kind`]).
pub const TABLE_RECEIPT_LINE: Name = Name::new("gate.receipt_line");
pub const KIND_RECEIPT_LINE: Name = Name::new("gate.receipt_line");
/// The lines that stay on this machine: every line of a receipt of an arrival, and the line of a row whose
/// kind stays on one machine.
pub const TABLE_RECEIPT_LINE_HERE: Name = Name::new("gate.receipt_line_here");
pub const KIND_RECEIPT_LINE_HERE: Name = Name::new("gate.receipt_line_here");
/// True for a row of the Gate's own receipts, whichever commit wrote it: a head (of an act, or of an arrival), a
/// line (that travels, or that stays here), a signature, a place's opening. The tick's readers of the feed move no
/// cursor by a commit of its own over a page of these alone: that commit writes a receipt that travels, the other
/// machine takes it in with a receipt of arrival, its reader moves past that arrival by a commit whose receipt
/// travels back, and a joined pair with no writer commits for ever (q20: 7 commits a second on each machine).
pub fn is_receipt_kind(kind: &Name) -> bool {
    [
        KIND_RECEIPT,
        KIND_RECEIPT_OF_ARRIVAL,
        KIND_RECEIPT_LINE,
        KIND_RECEIPT_LINE_HERE,
        crate::commit::KIND_RECEIPT_SIGNATURE,
        crate::commit::KIND_RECEIPT_PLACE_OPENING,
    ]
    .contains(kind)
}
/// Held acts: the frozen input, what it will reach, its preview; keyed by `HeldId`.
pub const TABLE_HELD: Name = Name::new("gate.held");
pub const KIND_HELD: Name = Name::new("gate.held");
/// Outer acts whose body waits on a held inner act; keyed by the inner act's `HeldId`.
pub const TABLE_WAITING: Name = Name::new("gate.waiting");
pub const KIND_WAITING: Name = Name::new("gate.waiting");
/// What was observed of an act and is no part of what replays (card T13): its hooks' notes; keyed by the call.
/// The told marks of the packs that hear (need G2): one row per pack and row told, naming the act that wrote the
/// version told. They travel with the vault's rows, so that every machine knows what a pack was told.
pub const TABLE_HEARD: Name = Name::new("gate.heard");
pub const KIND_HEARD: Name = Name::new("gate.heard");
pub const TABLE_MEASUREMENT: Name = Name::new("gate.measurement");
pub const KIND_MEASUREMENT: Name = Name::new("gate.measurement");
/// Receipt-keyed typed call/try/producer/settlement measurement (row gate-bind-call-measures-to-tries).
/// Stays on the machine that committed the receipt; never imaged, never replicated, never a receipt line.
pub const TABLE_RUN_MEASURE: Name = Name::new("gate.run_measure");
pub const KIND_RUN_MEASURE: Name = Name::new("gate.run_measure");
/// Gate-local point/prefix indexes backing keyed joins and erase/redaction sweeps for `gate.run_measure`.
/// Stays on one machine; never imaged, never replicated, never a receipt line.
pub const TABLE_RUN_MEASURE_INDEX: Name = Name::new("gate.run_measure_index");
pub const KIND_RUN_MEASURE_INDEX: Name = Name::new("gate.run_measure_index");

/// True for the Gate-local run measurement kinds (kept off receipt lines and feed wakeups).
pub fn is_run_measure_kind(kind: &Name) -> bool {
    [KIND_RUN_MEASURE, KIND_RUN_MEASURE_INDEX].contains(kind)
}
/// The image a hand-over of the home sealed for the next home (card T26), keyed by the call that made it, written in
/// the hand-over's own commit: a repeat of that call hands it again when the answer was lost or the offer's own
/// commit failed. Sealed to the next home's key; this machine cannot open it.
pub const TABLE_SEALED_IMAGE: Name = Name::new("gate.sealed_image");
pub const KIND_SEALED_IMAGE: Name = Name::new("gate.sealed_image");
/// Vault-wide identity of a relay delivery, across both inward verbs.
pub const RELAY_SOURCE: Name = Name::new("gate.relay.source");
/// Keys of calls already made: call id -> the digest of the request and the kept answer (GA-3).
pub const TABLE_CALL: Name = Name::new("gate.call");
pub const KIND_CALL: Name = Name::new("gate.call");
/// Intents of effects that leave the Store: bound, journalled, then their outcome (GA-5, GA-9).
pub const TABLE_INTENT: Name = Name::new("gate.intent");
pub const KIND_INTENT: Name = Name::new("gate.intent");
pub const OBLIGATION: Name = Name::new("gate.obligation");
pub const MANIFEST: Name = Name::new("gate.manifest");
pub const ACCOUNT_SENDER: Name = Name::new("gate.account_sender");
pub const PROPOSAL: Name = Name::new("gate.proposal");
/// That a read outside left, by the act's id and the read's number (card T12): no content, never an order to send.
pub const TABLE_READ_LEFT: Name = Name::new("gate.read_left");
pub const KIND_READ_LEFT: Name = Name::new("gate.read_left");
/// The one paid read an act made (need WEB-N2), keyed by the act alone: written before the read leaves, then holding
/// its first answer until the act lands, so that the act run again is handed that answer and pays nothing twice.
pub const TABLE_PAID_READ: Name = Name::new("gate.paid_read");
pub const KIND_PAID_READ: Name = Name::new("gate.paid_read");
/// The seed of an act's random bytes, kept when the act ended refused after its body drew them (needs HEALTH-RANDOM
/// and ESIGN-LINK): a call again under the same id draws the same bytes; keyed by the call.
pub const TABLE_ACT_SEED: Name = Name::new("gate.act_seed");
pub const KIND_ACT_SEED: Name = Name::new("gate.act_seed");
/// The storage id of this copy and what else is true of this one machine's store.
pub const TABLE_LOCAL: Name = Name::new("gate.local");
pub const KIND_LOCAL: Name = Name::new("gate.local");
/// Immutable Gate-only records binding narrowed agent runs to their work, opening act, cut, and
/// frozen launch-time ceiling. Travels with the work's row.
pub const TABLE_RUN_CUT: Name = Name::new("gate.run_cut");
pub const KIND_RUN_CUT: Name = Name::new("gate.run_cut");
/// Gate-only pending launch cut carried atomically with a held launch call until resume or drop.
pub const TABLE_RUN_CUT_PENDING: Name = Name::new("gate.run_cut_pending");
pub const KIND_RUN_CUT_PENDING: Name = Name::new("gate.run_cut_pending");
/// The layout of the context board a dispatch child starts with (`call::run_cut::layout`): written once, in the
/// commit that opens the child, and keyed by the child run. It travels with the child's run cut, and goes with the
/// erase of the child's agent or of anyone whose layout it was made from.
pub const TABLE_RUN_LAYOUT: Name = Name::new("gate.run_layout");
pub const KIND_RUN_LAYOUT: Name = Name::new("gate.run_layout");

/// The one change a fork was launched with (`call::run_cut::spawn::forks`): written once, in the commit that opens the
/// child, and keyed by the child run. The only stored copy of its text: the run cut and the pack's own row keep its
/// digest. No verb and no view gives the row. It goes with the erase of the prompt, a version, the caller or the agent.
pub const TABLE_RUN_FORK: Name = Name::new("gate.run_fork");
/// Sealed Secret custody records for matched spans in imported session streams. Stays on one machine.
pub const TABLE_SESSION_SPAN: Name = Name::new("gate.session_span");
pub const KIND_SESSION_SPAN: Name = Name::new("gate.session_span");
/// Opaque span-to-session/binding/message pointers for reply-boundary reconstruction. Stays on one machine.
pub const TABLE_SESSION_BINDING: Name = Name::new("gate.session_binding");
pub const KIND_SESSION_BINDING: Name = Name::new("gate.session_binding");
/// Sealed in-flight pieces of piecewise `import.session` uploads. Stays on one machine.
pub const TABLE_SESSION_UPLOAD: Name = Name::new("gate.session_upload");
pub const KIND_SESSION_UPLOAD: Name = Name::new("gate.session_upload");
/// Newest landed piecewise `import.session` version per `(place, ingester, harness, native)`.
/// Stays on one machine; keyed by this machine's keystore; never named on a receipt line.
pub const TABLE_SESSION_KEPT: Name = Name::new("gate.session_kept");
pub const KIND_SESSION_KEPT: Name = Name::new("gate.session_kept");

/// True for Gate-local session custody kinds kept off receipt lines and feed wakeups (L4).
pub fn is_session_private_kind(kind: &Name) -> bool {
    [KIND_SESSION_UPLOAD, KIND_SESSION_KEPT].contains(kind)
}

/// The marker a settlement leaves so that `tick` resumes or drops the held act is Check-in's
/// (`checkin.settled`). The Gate's own markers:
/// an intent whose outcome is not recorded yet.
pub const WORK_INTENT_OPEN: Name = Name::new("gate.intent_open");
/// The outcome of an effect outside is recorded and owed to the pack that sent it (card T12): the
/// marker's key is the intent's key; `tick` tells the pack once and clears it.
pub const WORK_OUTCOME_OWED: Name = Name::new("gate.outcome_owed");
/// A held inner act is decided (applied or dropped) and an outer act waits on it: the marker's key
/// is the inner act's held id; `tick` runs the outer act's body again and the act's commit clears it.
pub const WORK_INNER_DECIDED: Name = Name::new("gate.inner_decided");
/// A redaction landed on a row that a held or waiting act of this machine names (the fan-out's ruling
/// REDACTION-SWEEP): `tick` ends those acts, as the sweep of an erase does, and clears the marker. One marker
/// for each redacted row that a held, waiting or measured act names, keyed by the row: the sweep reads every held
/// and waiting act, and takes what the Gate kept of the acts that are done and had read that row.
pub const WORK_REDACTION_SWEEP: Name = Name::new("gate.redaction_sweep");
/// A stored row names something that has no short number yet, and the commit that put it could not give one (an
/// arrival, most of all): the marker's key is the row's (Memory's `encode_row_key`), one marker for a row however often
/// it is put. Owed only on the one machine that gives the numbers; `tick` gives them in its upkeep
/// (`tick/model_ids.rs`).
pub const WORK_MODEL_IDS: Name = Name::new("gate.model_ids");
/// Standing access records of the Owner's reads, or receipt lines that name one, left the store, and the log that
/// still carries them is not compacted yet (`tick::standing_access`): owed in the first commit that takes a page of
/// them out, cleared once the log was compacted behind the last.
pub const WORK_STANDING_ACCESS: Name = Name::new("gate.standing_access");
/// Lines that stayed on this machine and named a row of the Gate's own receipts left the store, and the log that
/// still carries them is not compacted yet (`tick::peer_receipt_lines`): owed in the first commit that takes a page
/// of them out, cleared once the log was compacted behind the last.
pub const WORK_PEER_RECEIPT_LINES: Name = Name::new("gate.peer_receipt_lines");

opened! {
    #[cfg_attr(
        not(feature = "opened_for_its_tests"),
        expect(dead_code, reason = "the opening batches are not yet wired into Gate calls")
    )]
    pub mod opening;
}

/// The short numbers a model writes in place of full ids (row vault-ids-bind-a-number-once).
pub mod model_numbers;

pub fn kinds() -> Vec<KindDecl> {
    vec![
        KindDecl::new(KIND_RECEIPT, TABLE_RECEIPT, Shape::Table),
        KindDecl::new(crate::commit::KIND_RECEIPT_SIGNATURE, crate::commit::TABLE_RECEIPT_SIGNATURE, Shape::Table),
        KindDecl::new(crate::commit::KIND_RECEIPT_PLACE_OPENING, crate::commit::TABLE_RECEIPT_PLACE_OPENING, Shape::Table),
        KindDecl::new(KIND_RECEIPT_OF_ARRIVAL, TABLE_RECEIPT_OF_ARRIVAL, Shape::Table)
            .stays_on_one_machine("a receive's own record of what it took in: sent on, each machine would receipt the other's for ever (card T21)"),
        KindDecl::new(KIND_RECEIPT_LINE, TABLE_RECEIPT_LINE, Shape::Table),
        KindDecl::new(KIND_RECEIPT_LINE_HERE, TABLE_RECEIPT_LINE_HERE, Shape::Table)
            .stays_on_one_machine("a line stays where the row it names stays, and with the receipt of an arrival (card T21)"),
        KindDecl::new(crate::budget::FACT, crate::budget::FACT, Shape::Table),
        KindDecl::new(crate::budget::LOCAL, crate::budget::LOCAL, Shape::Table)
            .stays_on_one_machine("issuer hook delivery and tell ordering"),
        KindDecl::new(crate::meter::TABLE, crate::meter::TABLE, Shape::Table)
            .stays_on_one_machine("only the issuer executes a metered call and links its receipts"),
        KindDecl::new(KIND_HELD, TABLE_HELD, Shape::Table)
            .stays_on_one_machine("a held act is resumed by the machine that keeps its ask (CK-11)"),
        opening::declaration(),
        crate::core_body::part_b::oauth::kind(),
        KindDecl::new(KIND_WAITING, TABLE_WAITING, Shape::Table)
            .stays_on_one_machine("an act that waits on a held inner act is run again by the machine that keeps both"),
        KindDecl::new(KIND_MEASUREMENT, TABLE_MEASUREMENT, Shape::Table)
            .stays_on_one_machine("a measurement stays on the machine that measured"),
        {
            let mut kind = KindDecl::new(KIND_RUN_MEASURE, TABLE_RUN_MEASURE, Shape::Table)
                .stays_on_one_machine("a run measurement stays local to the machine and try");
            kind.over_live = OverLive::NotImaged;
            kind
        },
        {
            let mut kind =
                KindDecl::new(KIND_RUN_MEASURE_INDEX, TABLE_RUN_MEASURE_INDEX, Shape::Table)
                .stays_on_one_machine("run measurement point indexes stay local to the machine");
            kind.over_live = OverLive::NotImaged;
            kind
        },
        KindDecl::new(RELAY_SOURCE, RELAY_SOURCE, Shape::Table),
        KindDecl::new(KIND_CALL, TABLE_CALL, Shape::Table)
            .stays_on_one_machine("the answer kept for a repeat is this machine's (GA-3)"),
        KindDecl::new(KIND_SEALED_IMAGE, TABLE_SEALED_IMAGE, Shape::Table)
            .stays_on_one_machine("the sealed image is handed to this machine's host alone, which takes it to the next home (card T26)"),
        KindDecl::new(KIND_INTENT, TABLE_INTENT, Shape::Table),
        KindDecl::new(OBLIGATION, OBLIGATION, Shape::Table),
        KindDecl::new(MANIFEST, MANIFEST, Shape::Table),
        KindDecl::new(ACCOUNT_SENDER, ACCOUNT_SENDER, Shape::Table),
        KindDecl::new(PROPOSAL, PROPOSAL, Shape::Table),
        KindDecl::new(KIND_HEARD, TABLE_HEARD, Shape::Table),
        KindDecl::new(KIND_READ_LEFT, TABLE_READ_LEFT, Shape::Table)
            .stays_on_one_machine("that a read left is a record of the machine it left from; nothing sends from it (card T12)"),
        KindDecl::new(KIND_PAID_READ, TABLE_PAID_READ, Shape::Table)
            .stays_on_one_machine("a call again under its id reaches the machine its paid read left from, which keeps the read's first answer"),
        KindDecl::new(KIND_ACT_SEED, TABLE_ACT_SEED, Shape::Table)
            .stays_on_one_machine("a call again under its id reaches the machine that keeps its answer (GA-3), and the seed with it"),
        KindDecl::new(KIND_LOCAL, TABLE_LOCAL, Shape::Table)
            .stays_on_one_machine("facts of this one copy: its storage id, whether it has joined"),
        // Need G34: one row per run of a bridge's work, written only by the Gate.
        KindDecl::new(core_gate_read::carry::KIND_CARRY_SESSION, core_gate_read::carry::TABLE_CARRY_SESSION, Shape::Table),
        KindDecl::new(KIND_RUN_CUT, TABLE_RUN_CUT, Shape::Table),
        KindDecl::new(KIND_RUN_CUT_PENDING, TABLE_RUN_CUT_PENDING, Shape::Table)
            .stays_on_one_machine("a pending launch cut stays on the machine that holds the launch ask"),
        KindDecl::new(KIND_RUN_LAYOUT, TABLE_RUN_LAYOUT, Shape::Table),
        KindDecl::new(TABLE_RUN_FORK, TABLE_RUN_FORK, Shape::Table),
        KindDecl::new(KIND_SESSION_SPAN, TABLE_SESSION_SPAN, Shape::Table)
            .stays_on_one_machine("sealed session spans are wrapped by this machine's keystore (SE-2)"),
        KindDecl::new(KIND_SESSION_BINDING, TABLE_SESSION_BINDING, Shape::Table)
            .stays_on_one_machine("session span bindings point to this machine's sealed session spans"),
        KindDecl::new(KIND_SESSION_UPLOAD, TABLE_SESSION_UPLOAD, Shape::Table)
            .stays_on_one_machine("in-flight piecewise session uploads are sealed to this machine's keystore"),
        KindDecl::new(KIND_SESSION_KEPT, TABLE_SESSION_KEPT, Shape::Table)
            .stays_on_one_machine("newest landed carried session version is keyed to this machine's keystore"),
        model_numbers::declaration(model_numbers::NUMBER),
        model_numbers::declaration(model_numbers::LONG),
        model_numbers::declaration(model_numbers::SHORT),
    ]
}
