//! Context folding: what of an agent's own log is in the model's window and what stands in for the rest. It changes
//! no row of the log. A host adds the pack with [`declaration`] and [`body`]; every name it declares is a constant of
//! this file, and the forms of its verbs are in [`forms`]. The pure rules ported from the old compaction code are the
//! other modules (`PORTED.md`).

mod body;
mod declaration;
pub mod forms;

pub mod flight_window;
pub mod fold_ledger;
pub mod idle_rule;
pub mod log_coverage;
pub mod model_forms;
pub mod output_decay;
pub mod pressure;
pub mod rebase_manifest;
pub mod request_seal;
pub mod summary_checks;
pub mod turn_pieces;
pub mod writer_home;

#[cfg(test)]
mod tests;

pub use body::FoldBody;
pub use declaration::{VERSION, declaration};
pub use rebase_manifest::{
    BaseRecord, LiveCheck, OverlayChange, RebaseManifest, RebaseOptions, SupersededRef,
    build_rebase_manifest, render_rebase_manifest,
};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("fold");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// An epoch: the summary of a span of one log, an entity with a text document, derived from the turns it folds.
    pub const EPOCH: Name = Name::new("fold.epoch");
    /// What a fork wrote down to be kept in the next fold of one log, derived from the rows it read.
    pub const PACKET: Name = Name::new("fold.packet");
    /// One run's ledger of pending marks and the ask to fold now; a table of its own.
    pub const PENDING: Name = Name::new("fold.pending");
    /// One fold of one run: its span, kind, handles and ids, and its short text; derived from the folded turns.
    pub const STUB: Name = Name::new("fold.stub");
    /// A parked run's wait: its class and times, no text; a table of its own.
    pub const WAIT: Name = Name::new("fold.wait");
    /// A run's fold state, no word of content: each ask to fold (keys, ids, the flag "in flight") and the run's count
    /// of epochs (the last number and the watermark); a table of its own, written from no row.
    pub const RUN_STATE: Name = Name::new("fold.run_state");
    /// The forks a vault keeps of the writer's instruction (`WRITER.md`): a text document with a tree beside it, written
    /// by the pack `documents`.
    pub const TEXT: Name = Name::new("fold.text");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const WINDOW: Name = Name::new("fold.window");
    pub const MARK: Name = Name::new("fold.mark");
    pub const UNMARK: Name = Name::new("fold.unmark");
    pub const PACKET_PUT: Name = Name::new("fold.packet.put");
    pub const COMPACT: Name = Name::new("fold.compact");
    pub const WRITE: Name = Name::new("fold.write");
    pub const STUB_PUT: Name = Name::new("fold.stub.put");
    pub const UNFOLD: Name = Name::new("fold.unfold");
    pub const IDLE_NOTE: Name = Name::new("fold.idle.note");
    pub const IDLE_CHECK: Name = Name::new("fold.idle.check");
    pub const IDLE_REBUILD: Name = Name::new("fold.idle.rebuild");
    pub const LIST: Name = Name::new("fold.list");
    pub const DESCRIBE: Name = Name::new("fold.describe");
    pub const OUTPUT_READ: Name = Name::new("fold.output.read");
    /// A run's steps and folds page by page, backward or forward, past every fold.
    pub const SURF: Name = Name::new("fold.surf");
    /// The entry that fills the board's section FOLDS (port `board.section`, operation `board.section.fill`).
    pub const SECTION_FILL: Name = Name::new("fold.section.fill");
    /// The act of the work `fold.write` that makes the writer's call, waits on it and lands the epoch.
    pub const LAND: Name = Name::new("fold.land");
}

/// The step row kind of `pack-agent-loop` this pack hears (`Declaration::hears`) so `fold.window`
/// and the fold ledger can verify closed seat-step evidence through the caller's narrowed view
/// (under `loop.step`'s existing `ReaderRule::ReadersOfSources`).
pub mod loop_step {
    pub use forms_agent_loop::kinds::STEP;
}

/// The read that says who drives a lane, as `agent-dispatch` publishes it.
pub mod dispatch {
    use core_pack_api::base::register::Name;
    pub const FORKS_LIST: Name = Name::new("dispatch.forks.list");
}

/// The port it fills and the verb it calls, as the board publishes them.
pub mod board {
    use core_pack_api::base::register::Name;
    pub const PACK: Name = Name::new("board");
    pub const SECTION: Name = Name::new("board.section");
    pub const FILL: Name = Name::new("board.section.fill");
    pub const FRAME_FOLD: Name = Name::new("board.frame.fold");
}

/// The verbs of the hub `model` (pack `model-routing`) the writer's call reaches: the call, and the hub's inner verbs
/// a walk calls inside the caller's act (each holder on the way must hold them).
pub mod hub {
    use core_pack_api::base::register::Name;
    pub const GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    pub const BIND: Name = Name::new("model.bind");
    /// The hub's read of the offers a bind can be served by: asked before a private or unstamped span is handed to the
    /// writer, which happens only when every such offer runs on this machine (G109, good defaults B11).
    pub const OFFERS: Name = Name::new("model.offers");
    pub const ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// NAMES[model-routing]: the kind of the place's fill turn, the row every attempt under a walk binds its fill to
    /// (the hub's lead, 3 Dec 04:43; pack-tagging names the same row), keyed by the postcard bytes of the place.
    pub const FILL_TURN: Name = Name::new("model.fill");

    /// The key of the fill turn at `place`, which a caller of the hub's walk names in `ActInput::binds`.
    pub fn fill_turn(
        place: &core_pack_api::rows::scope::Place,
    ) -> core_pack_api::rows::store::RowKey {
        core_pack_api::rows::store::RowKey::new(
            FILL_TURN,
            postcard::to_allocvec(place).unwrap_or_default(),
        )
    }
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Who folds an agent's window: `self` (this pack), `harness` (the harness's own), `off` (the raw window).
    pub const MODE: Name = Name::new("fold.mode");
    /// The writer of a summary: `auto`, or the name of a model role.
    pub const WRITER: Name = Name::new("fold.writer");
    /// Percent of the model's window at which a fold is owed; absent: the margin law (measured latency times velocity).
    pub const PRESSURE_SOFT: Name = Name::new("fold.pressure.soft");
    /// Percent of the model's window at which the run waits for the fold.
    pub const PRESSURE_HARD: Name = Name::new("fold.pressure.hard");
    /// The newest steps that stay raw.
    pub const HOT_STEPS: Name = Name::new("fold.hot_steps");
    /// Percent of the model's window a summary may take.
    pub const SUMMARY_SHARE: Name = Name::new("fold.summary_share");
    /// Tries of a summary before the raw window stays.
    pub const TRIES: Name = Name::new("fold.tries");
    /// The checks of a summary: `min_tokens`, and the repeat screens.
    pub const CHECK: Name = Name::new("fold.check");
    /// Turns after which an output becomes an overview (`overview`) and a stub (`stub`).
    pub const OUTPUT_AFTER_TURNS: Name = Name::new("fold.output.after_turns");
    /// The idle rule: `estimate` (keep warm, fold or expire by the expected cost).
    pub const IDLE_RULE: Name = Name::new("fold.idle.rule");
    /// How long before the provider's own expiry the idle check runs, in milliseconds.
    pub const IDLE_LEAD_MS: Name = Name::new("fold.idle.lead_ms");
    /// With too little return data, keep warm this long; 0 is no Keep.
    pub const IDLE_COLD_KEEP_MS: Name = Name::new("fold.idle.cold_keep_ms");
    /// The cadence of the return estimates.
    pub const IDLE_REBUILD_EVERY: Name = Name::new("fold.idle.rebuild_every");
    /// The carried references one summary takes; the rest is behind a cursor.
    pub const CARRY_REFS: Name = Name::new("fold.carry_refs");
}

/// The effects its writes reach: rows of its own. Unguarded.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const RUN_ROWS: Name = Name::new("fold.run_rows");
    pub const EPOCH_ROWS: Name = Name::new("fold.epoch_rows");
}

/// The words of its answers and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A receipt word: an epoch and its stubs landed.
    pub const LANDED: Name = Name::new("fold.landed");
    /// A receipt word: no summary passed its checks; the raw window stays.
    pub const KEPT_RAW: Name = Name::new("fold.kept_raw");
    /// The window is full after every fold that can land; the run parks on one ask.
    pub const WINDOW_FULL: Name = Name::new("fold.window_full");
    /// A source changed between the read and the landing: nothing lands.
    pub const STALE_REQUEST: Name = Name::new("fold.stale_request");
    /// A span overlaps a fold or a mark, or is empty, or has not run, or is compacted already.
    pub const OVERLAP: Name = Name::new("fold.overlap");
    /// A source of the fold is gone or not shown to the caller.
    pub const SOURCE_GONE: Name = Name::new("fold.source_gone");
    /// A write names a run its caller is not proved to hold: inside a run only that run's own rows are written; outside
    /// a run, the pack's own act or a caller the Gate judged under the verb's act power (every Owner, or anyone an Owner
    /// gave `fold.power.<verb>` to) writes a run's fold rows (G82).
    pub const NOT_YOUR_RUN: Name = Name::new("fold.not_your_run");
    /// The fold of that mark has started: it cannot be taken back.
    pub const ALREADY_STARTED: Name = Name::new("fold.already_started");
    /// Two epochs stand for one place.
    pub const EPOCH_CONFLICT: Name = Name::new("fold.epoch_conflict");
    /// The writer's nested model call cannot be made from a try of the work (NOTES.md): the raw window stays.
    pub const WRITER_UNREACHABLE: Name = Name::new("fold.writer_unreachable");
    /// A fold's words would come from a SEALED row: a sealed row is sealed from everyone else, so no packet or
    /// summary is written from it (never a summary stamped SEALED-derived).
    pub const SPAN_SEALED: Name = Name::new("fold.span_sealed");
    /// The span's highest band is above PUBLIC and no route is PROVED allowed for a row's words yet (need G109; an
    /// offer's locality is the catalogue's word): the span is not handed to the writer and stays raw.
    pub const ROUTE_NOT_PROVED: Name = Name::new("fold.route_not_proved");
    /// The board refused the owed fold of the folded turns' frames: the epoch stands, the frames are not folded.
    pub const BOARD_NOT_FOLDED: Name = Name::new("fold.board_not_folded");
    /// No fold or mark of that handle in the caller's run.
    pub const NO_SUCH_FOLD: Name = Name::new("fold.no_such_fold");
    /// The input's arguments do not decode as the verb's input form, or break one of its bounds.
    pub const INPUT_UNREADABLE: Name = Name::new("fold.input_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("fold.no_such_entry");

    pub const RECEIPTS: &[Name] = &[LANDED, KEPT_RAW];
    pub const ERRORS: &[Name] = &[
        WINDOW_FULL,
        STALE_REQUEST,
        OVERLAP,
        SOURCE_GONE,
        ALREADY_STARTED,
        EPOCH_CONFLICT,
        WRITER_UNREACHABLE,
        SPAN_SEALED,
        ROUTE_NOT_PROVED,
        BOARD_NOT_FOLDED,
        NO_SUCH_FOLD,
        NOT_YOUR_RUN,
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> FoldBody {
    FoldBody::new()
}

/// Walks every form the declaration names, once each, with its Rust type.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w);
}
