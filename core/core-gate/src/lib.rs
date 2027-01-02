//! Notion 19: **Gate** (DESIGN.md 3.10; step 2, 5.1 row 19, parts 4.4 and 4.5, seams 3, 4, 5;
//! step 3, 1.17).
//!
//! The one decision it hides: what ties an allowed effect to its proof in one commit. Nothing
//! takes effect without the proof of who acted and under which power, and that proof is written
//! with the effect or not at all.
//!
//! The Gate is the top. It holds the four entries (`open`, `call`, `tick`, `receive`), the fold
//! step over the authority log, the held act and the spending of a settled answer, the check of a
//! route before a call leaves, and the ONLY write handle of the Store. It fetches what a
//! judgement needs and hands it down as values; no notion below it reaches up.
//!
//! The Gate is three crates, built in this order: `core-gate-read` (one call judged and one act folded from one read state:
//! judge, view, fold, folded, the table of verbs, the types, the words), `core-gate-bodies` (the core's own verbs) and this
//! one: the four entries, the one writer (`commit`), the ports, the signing, `tick`'s work and the walk. Every `impl Gate` is
//! here. The two crates below are re-exported under the module paths they had when the Gate was one crate.
//!
//! The modules and who builds each are in `ARCHITECTURE-GATE.md` beside the workspace. The seams
//! between the modules are the items of [`types`] and the `pub(crate)` functions each module's
//! head lists. `types.rs`, `words.rs`, `kinds.rs`, `life.rs` and this file are the lead's.

/// Declares an item that core-gate-tests reaches: `pub` (hidden from the docs) when the feature
/// `opened_for_its_tests` is on, `pub(crate)` otherwise. Only core-gate-tests turns the feature on, in its
/// dev-dependency line, and tools/lint_boundaries.py (rule j) refuses it and these items' names anywhere else, so a host,
/// a proof or a pack (its tests too) never reaches the commit door, the core's own commit, a call with an origin of its
/// choosing or the judged state. The item compiles to the same code either way. One-line items and the fields of `Gate`
/// are written twice under the two exclusive `cfg`s instead.
macro_rules! opened {
    ($(#[$meta:meta])* pub $($item:tt)*) => {
        #[cfg(feature = "opened_for_its_tests")]
        $(#[$meta])*
        #[doc(hidden)]
        pub $($item)*

        #[cfg(not(feature = "opened_for_its_tests"))]
        $(#[$meta])*
        pub(crate) $($item)*
    };
}

mod budget;
pub mod host;
pub mod kinds;
pub mod life;
pub mod live;
pub mod meter; // the answer of a call, the ports of a host and its clock
pub mod switch;

pub mod tables; // G2: the core's own declaration; the tables of declarations

// The read side is the crate `core-gate-read` (judge, view, fold, folded, the table of verbs, the types, the words). Its modules
// keep the paths they had in this crate, so `crate::judge::...` here and `core_gate::judge::...` in a host read as before the cut.
// CHOICE[bgc-1]: paths kept by re-export, not rewritten in every file, so that the cut is the moved files and the lines it forced.
pub use core_gate_read::{fold, folded, judge, memory_door, model_routes, opening, view, words};

/// The types that cross the seams between the Gate's modules (`core_gate_read::types`), and what only a host and the entries
/// share ([`crate::host`]).
pub mod types {
    pub use crate::host::{
        AddressedWire, CallAnswer, Clock, LocalPort, LocalRunner, PeerFetchPort, PeerReadOutcome,
        PeerReadRequest, PeerReadResponse, Ports, PresentedWire, ServedWire, ShownWire, SourceWire,
        SourcesWire, SteadyClock,
    };
    pub use core_gate_read::types::*;
}

/// G2: the table of verbs for the bodies this machine has (`core_gate_read::verbs`).
pub mod verbs {
    pub use core_gate_read::verbs::*;

    #[cfg(test)]
    mod tests;
}

pub mod commit; // G5: the only use of the Store's write handle

/// The core's own verbs, declared like a pack's: the crate `core-gate-bodies`, under the paths it had in this crate. Replica's
/// steps that need the Gate itself are added here under their old path ([`core_body::part_b::replica`]).
pub mod core_body {
    pub use core_gate_bodies::core_body::{all, held_operands, part_a};

    pub mod part_b {
        pub use core_gate_bodies::core_body::part_b::*;

        pub mod replica;
    }
}

pub mod call; // G6
pub use call::read_view::GateReadView;
pub use call::{
    GateReadHandle, HostMomentOutcome, HostMomentReq, PinnedRead, PureReadOutcome,
    host_moment_verb,
};
pub mod open; // G6

pub mod company_frame;
pub mod effect; // G7
pub mod receive; // G7
mod sealed_row; // row policy-seal: a row sealed to a machine at the door, opened there
pub mod tick; // G7
pub mod tier_of; // objective 52: the core asks which copies a thing is kept as

use core_rows::scope::Moment;
pub use life::{ActMove, ActState, GATE_LIFE, INVARIANTS};
pub use receive::{
    ReconnectBlockReason, ReconnectExchange, ReconnectPhase, ReconnectState, ReplayStepReport,
};
pub use switch::{
    AuthorityInvalidation, AuthorityRecheck, AuthoritySnapshot, HomeLinkState,
    ManualTakeoverConfirmation, TakeoverMode, VaultAuthority, VaultFence,
};
pub use types::*;

use std::sync::Arc;

/// One open vault on one machine. Entries that can write serialize on `&mut Gate`.
/// Pure reads can run concurrently through [`Gate::read_handle`].
///
/// Build it with [`Gate::open`] (in tests of one module: [`Gate::from_parts`]); the fields
/// below the first block have defaults there.
pub struct Gate {
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub store: core_store::Store,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) store: core_store::Store,
    pub(crate) writer: commit::Writer,
    read_handle: std::sync::OnceLock<(GateReadHandle, Arc<core_store::Store>)>,
    publishing_deferred: std::cell::Cell<Option<bool>>,
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub keystore: core_secret::Keystore,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) keystore: core_secret::Keystore,
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub folded: Arc<folded::Folded>,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) folded: Arc<folded::Folded>,
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub tables: Arc<core_pack::Tables>,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) tables: Arc<core_pack::Tables>,
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub verbs: Arc<verbs::VerbTable>,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) verbs: Arc<verbs::VerbTable>,
    #[cfg(feature = "opened_for_its_tests")]
    /// The machine's id when it has a profile; before that the storage id of this copy.
    #[doc(hidden)]
    pub machine: core_base::fingerprint::Id,
    #[cfg(not(feature = "opened_for_its_tests"))]
    /// The machine's id when it has a profile; before that the storage id of this copy.
    pub(crate) machine: core_base::fingerprint::Id,
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub copy: core_rows::replica::CopyState,
    #[cfg(not(feature = "opened_for_its_tests"))]
    pub(crate) copy: core_rows::replica::CopyState,
    pub(crate) ports: Ports,
    /// The short-lived values the broker bought for logins that renew themselves: memory of this open Gate only.
    pub(crate) renewed: effect::renewal::ShortLived,
    /// One-shot preview destinations, only for waits opened on this Gate.
    live: live::Observers,
    /// The books of lines under a switch that were compared and opened since this open
    /// ([`switch`]). Memory of this open Gate only: a reopen and a restore begin with none.
    pub(crate) cleared: switch::Cleared,
    reconnect: receive::ReconnectBarrier,
    home_authority: switch::HomeAuthority,
    send_fence: effect::SendFence,
    /// "Sign this first": the bytes asked of a caller's own device and what it signed, for one call: memory of this
    /// open Gate only.
    pub(crate) own_key: call::sign::OwnKeyActs,
    /// The guests of the runner port and the act each is bound to (need G23): memory of this open Gate only, so a
    /// reopen ends every instance.
    pub(crate) runner: call::nested::runner::Bindings,
    /// Row gate-run-session-lanes: the session lanes the sends of live runs share, keyed by this
    /// boot: memory of this open Gate only, so a reopen holds no ticket or cursor of an earlier one.
    pub(crate) sessions: call::session::SessionBook,

    /// The compiled packs of this build: their declarations and their bodies (the bodies this
    /// machine has). Kept so that the tables and the table of verbs can be built again after an
    /// install (the marker `pack.rebuild_verb_table`).
    pub(crate) compiled: Vec<core_pack_api::Declaration>,
    pub(crate) bodies: Vec<Arc<dyn core_pack_api::CompiledBody + Send + Sync>>,
    /// The open's option [`crate::open::OpenExtra::line_raise_allowed`], put into every table this Gate builds.
    pub(crate) line_raise_allowed: bool,
    /// A number made at each `open`: Run's journal tells a try of this process from one of an
    /// earlier process by it (Run's notes, run-10).
    pub(crate) boot: core_base::fingerprint::Id,
    /// The places whose public rows anyone may be shown (no notion says which they are: scope-7).
    pub(crate) public_places: Vec<core_rows::scope::Place>,
    #[cfg(feature = "opened_for_its_tests")]
    /// The key this machine signs with: the owner's key in start A, our host's key in start B,
    /// the machine's own key once it has a profile. `None` in start C.
    #[doc(hidden)]
    pub signing_key: Option<core_secret::KeyHandle>,
    #[cfg(not(feature = "opened_for_its_tests"))]
    /// The key this machine signs with: the owner's key in start A, our host's key in start B,
    /// the machine's own key once it has a profile. `None` in start C.
    pub(crate) signing_key: Option<core_secret::KeyHandle>,
    #[cfg(feature = "opened_for_its_tests")]
    /// How many calls inside calls are running now (`call::run_nested`): a body's call of a verb or of a port's
    /// filler. Memory of this open Gate only.
    #[doc(hidden)]
    pub nested: u8,
    #[cfg(not(feature = "opened_for_its_tests"))]
    /// How many calls inside calls are running now (`call::run_nested`): a body's call of a verb or of a port's
    /// filler. Memory of this open Gate only.
    pub(crate) nested: u8,
    /// What the inner act that just ended read, on its way up to the body that called it (`call::run_nested`
    /// takes it at once). Memory of this open Gate only.
    pub(crate) read_inside: Option<call::InnerRead>,
    /// Objective 52: when each thing was last handed to an act, held until it is written in a batch ([`tier_of`]); the
    /// batches that filled, which wait for the end of the outermost act; and how many asks of the core's port run now
    /// (an act inside one is the walk's: no use). Memory of this open Gate only: what waits is written at the close.
    pub(crate) last_use: tier_of::LastUse,
    pub(crate) uses_due: Vec<(core_rows::store::RowKey, core_rows::scope::Moment)>,
    pub(crate) asking: u8,
    /// Shared read-dependency trace attached while evaluating a WebSocket subscription read.
    pub(crate) sub_trace: Option<Arc<std::sync::Mutex<core_store::ReadTrace>>>,
    /// True while evaluating a zero-write subscription read: nested calls also run read-only.
    pub(crate) read_only_eval: bool,
    /// The host's call now running whose challenge was handed out before its dispatch, and the moment that
    /// challenge was made for ([`Gate::call_asked_at`]). Only the proof reads it. Memory of this open Gate only.
    pub(crate) metered: Option<core_base::Id>,
    /// Active quote-bound call context (`Gate::call_quoted` or quote-hold resume).
    /// Memory of this call only.
    pub(crate) quoted_call: Option<meter::ActiveQuote>,
    pub(crate) asked_at: Option<(types::CallId, core_rows::scope::Moment)>,
    /// The acts whose body was told, in this run, that an inner act of theirs is held: when such an act ends without
    /// waiting, its held inner acts end with it (`call::end_inner_acts_of`).
    pub(crate) told_held: std::collections::BTreeSet<types::CallId>,
    /// True until the next tick has owed every act parked for the encryption policy its next run (`call::wake_parked`):
    /// set by an open (a new build may seal what the build before could not) and when this copy joins by receiving
    /// (a copy that has not joined is never sealed under). Those two change no Setting row, so the key's change hook
    /// does not see them. Memory of this open Gate only.
    pub(crate) parked_seals_owed: bool,
    /// How far the standing access records of the Owner's reads have left the store (`tick::standing_access`): looked
    /// for from the start after an open and after an archive was brought in. Memory of this open Gate only.
    pub(crate) standing_access: tick::standing_access::StandingAccess,
    /// How far the lines that name a row of the Gate's own receipts have left the store (`tick::peer_receipt_lines`):
    /// looked for from the start after an open and after an archive was brought in. Memory of this open Gate only.
    pub(crate) peer_receipt_lines: tick::peer_receipt_lines::PeerReceiptLines,
    /// Row m3-notes-reads-flat-in-old-vault: the newest commit whose feed entries the waits' reader of the tick
    /// (`tick::waits`) has looked through whole, while its cursor stays behind them (a page of the Gate's own receipts
    /// is not acknowledged): a later tick looks at the entries after it only, since an entry wakes only a wait
    /// whose own row was written before it, and such a wait was looked for then. Memory of this open Gate only.
    pub(crate) waits_looked_through: u64,
    /// The newest commit after which the step for the packs' texts (`tick::texts`) came to its end and owed nothing: it
    /// looks again only after a later one. Memory of this open Gate only, so a later build looks once.
    pub(crate) texts_looked_through: u64,
    /// Row m3-write-cost-flat-in-a-big-store: raised by the host's door while a line waits to be answered. A tick
    /// that is handed it stops its background work at the next piece (after the markers, which a read may depend on)
    /// and says `more`: the door answers first, and the work goes on in the next turn. Memory of this open Gate only.
    pub(crate) door_waiting: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// How long a tick may fire what is due while a hand-over waits for it (`Gate::slice_what_is_due`), and the due row
    /// the next tick begins at when one was cut short. Memory of this open Gate only.
    pub(crate) due_slice: Option<std::time::Duration>,
    pub(crate) due_goes_on: Option<core_schedule::DueKey>,
    /// When the step that arms what hears last ran (`tick::hear::arm_hearing`). Memory of this open Gate only.
    pub(crate) hearing_ran_at: Option<std::time::Instant>,
    /// Where the mover's walk over the things that have large files stands (`tick::tiers`, objective 52): the page
    /// it goes on with, and when its next round begins. Memory of this open Gate only.
    pub(crate) tier_walk: tick::tiers::Walk,
    /// The parts the open acts of this run staged into the Store (need G3), each under the first act that staged it,
    /// in the order they were staged: an act's end removes the ones it holds that no row uses (`call::go_on`).
    /// Memory of this open Gate only; a part a stop left is removed by the Store's next open.
    pub(crate) staged_parts: Vec<core_rows::store::BlobHash>,
    /// The uploads of large bytes open now (`CoreCalls::begin_blob_upload`), which go on from act to act: whose each
    /// is, and what its scan found so far. Memory of this open Gate only; the Store drops them when it closes.
    pub(crate) blob_uploads:
        std::collections::BTreeMap<core_base::fingerprint::Id, call::nested::ActiveBlobUpload>,
    /// The host's source of bytes no one can foresee, kept from `open`: an act's random bytes are drawn from it
    /// (`call::nested::GateCalls::act_random`; needs HEALTH-RANDOM, ESIGN-LINK).
    pub(crate) fresh: Arc<dyn open::FreshSource>,
    /// The Store's count of reads that could not be given, as of the Gate's last ask (`commit::nothing_unread`).
    pub(crate) unread_asked: u64,
    /// True while an erase or redaction sweep is dropping held/waiting acts bound to erased rows so
    /// those commits draw from the Store's reserve at a full place.
    pub(crate) in_erase_sweep: bool,
    /// For each peer the host hands only what changed: the commit that peer applied last and the moment the host
    /// said so ([`Gate::hold_feed_for`]). The tick's prune keeps the Store's feed after the lowest of them that moved
    /// within the feed's retention. Memory of this open Gate only: after an open each peer is passed over in full once.
    pub(crate) feed_held:
        std::collections::BTreeMap<core_machine::MachineId, (u64, core_rows::scope::Moment)>,
    /// The turn rows that came in from another machine ([`Gate::receive`]), each with the commit that took it in, in
    /// that order, at most [`CAME_IN_MOST`] (row m3-late-carried-answer-is-recalled: a turn carried in late, at a
    /// moment older than what a reader read last, is found by its arrival). Memory of this open Gate only.
    pub(crate) came_in: std::collections::VecDeque<(u64, core_rows::store::RowKey)>,
    /// The commit after which `came_in` holds every turn row that came in: the store's commit at this open, raised
    /// when the list lets its oldest go.
    pub(crate) came_in_from: u64,
    /// The plain reads this open Gate answered, which leave nothing in the store (row
    /// plain-reads-leave-no-signed-receipt): [`Gate::bind_key`] alone reads it. Memory of this open Gate only.
    pub(crate) reads_answered: call::connection::ReadsAnswered,
    /// The host's call now running and the step profile's handle the host armed for it ([`Gate::call`]; row
    /// step-profile-of-notes-find-and-create): only that call's own body and commit read it, never an inner act's.
    /// Memory of this open Gate only; `None` whenever the host hands no observer.
    pub(crate) steps_now: Option<(types::CallId, core_rows::time::StepHandle)>,
    /// Atomic launch-cut draft staged by `call::to_the_end` right before `held::hold_act` and
    /// consumed by `commit::land_with_outcomes` in the same held commit. Memory of this call only.
    pub(crate) pending_hold_cut: Option<(types::CallId, core_rows::store::Draft)>,
    /// Active span custody context for an in-flight `import.session` call, consumed by nested `talk.session.ingest`.
    pub(crate) pending_session_evidence: Option<call::session_evidence::PendingSessionSpans>,
    /// Wrapping keys to retire on commit or rollback for in-flight session evidence acts.
    pub(crate) session_commit_wraps:
        std::collections::BTreeMap<types::CallId, call::session_evidence::CommitWraps>,
    /// Bound home index embedder, `NoAnswer` deferral and pre-prune stale-witness state: memory of
    /// this open Gate only, dropped when the Gate drops.
    pub(crate) index_embedder: IndexEmbedderState,
    /// Last ML-DSA-87 provider startup/switch status applied from `machine.crypto.mldsa87_provider`.
    pub(crate) mldsa87_status: core_secret::signing::MlDsa87ProviderStatus,
    /// Notice deliveries already taken in this open Gate, keyed by `(ask, rung, held, target)`
    /// where `None` is the host notifier port and `Some((pack, entry))` is an active pack filler.
    /// Cleared per ask when its `checkin.notice` marker clears or needs no notice, so a filler or
    /// host notifier that already took a notice is never told twice while another waits.
    pub(crate) notice_told: std::collections::BTreeSet<(
        core_checkin::AskId,
        u32,
        bool,
        Option<(core_base::register::Name, core_base::register::Name)>,
    )>,
}

impl Gate {
    opened! {
    /// Exact-id lookup of the Gate-local typed measurement stamped with `receipt`.
    /// Returns `None` for unverified arrivals, old heads without a measure, or invalidated sources.
    #[allow(dead_code)]
    pub fn measure_for_receipt(
        &self,
        receipt: &types::ReceiptId,
    ) -> Option<commit::run_measure::RunMeasure> {
        commit::run_measure::measure_for_receipt(&self.store.snapshot(), receipt)
    }
    }
}

/// The most turn rows [`Gate::turns_came_in`] keeps in memory.
pub const CAME_IN_MOST: usize = 4096;

impl Gate {
    pub fn authority_snapshot(&self) -> Option<&switch::AuthoritySnapshot> {
        self.home_authority.snapshot.as_ref()
    }

    /// A host reports a new Linked generation only after authenticating the current
    /// Home. Reusing the same generation cannot refresh its age, or undo a wake.
    pub fn set_authority_snapshot(&mut self, snapshot: switch::AuthoritySnapshot) {
        let seen = &mut self.home_authority;
        if seen
            .generation
            .is_some_and(|g| snapshot.contact_generation < g)
            || seen
                .snapshot
                .is_some_and(|s| snapshot.home_term < s.home_term)
        {
            self.invalidate_authority_snapshot(AuthorityInvalidation::ConflictingProof);
            return;
        }
        if seen.generation == Some(snapshot.contact_generation) && seen.snapshot.is_none() {
            return;
        }
        if snapshot.state == HomeLinkState::Linked
            && seen.generation != Some(snapshot.contact_generation)
        {
            seen.contact_at = None;
        }
        if seen.snapshot != Some(snapshot) || seen.home != self.folded.machine.effective_home() {
            self.send_fence.revoke();
        }
        seen.generation = Some(snapshot.contact_generation);
        seen.home = self.folded.machine.effective_home();
        seen.snapshot = Some(snapshot);
        seen.invalidated = None;
    }

    /// The host reports a wake here before using the Gate again. Neither an open nor
    /// a wake can restore a snapshot from a row of a local copy.
    pub fn invalidate_authority_snapshot(&mut self, reason: switch::AuthorityInvalidation) {
        self.send_fence.revoke();
        self.home_authority.egress = None;
        self.home_authority.snapshot = None;
        self.home_authority.invalidated = Some(reason);
    }

    /// Observe current policy and stale proofs, without starting or renewing any work.
    pub fn recheck_authority(&mut self, at: Moment) -> switch::AuthorityRecheck {
        let mut status = switch::policy(self);
        let contact = *self.home_authority.contact_at.get_or_insert(at);
        if let Some(snapshot) = self.home_authority.snapshot {
            let elapsed = at.0.checked_sub(contact.0);
            let reason = if elapsed.is_none() {
                Some(AuthorityInvalidation::Wake)
            } else if snapshot.expires_at.is_some_and(|end| at >= end)
                || elapsed.is_some_and(|ms| ms >= status.away_gap_ms)
            {
                Some(AuthorityInvalidation::Gap)
            } else {
                self.home_change(snapshot)
            };
            if let Some(reason) = reason {
                self.invalidate_authority_snapshot(reason);
            }
        }
        self.send_fence.recheck(self, Some(at));
        status.snapshot = self.home_authority.snapshot;
        status.invalidated_reason = self.home_authority.invalidated;
        status
    }

    /// Puts a Gate together from parts already made, selecting the ML-DSA-87 provider purely
    /// per-instance without mutating process-global state or running `mldsa87_startup_status()`.
    /// For the tests of one module; `open.rs` calls [`Gate::from_parts_with_mldsa87`] after
    /// reading `machine.crypto.mldsa87_provider` from the store, and a host uses [`Gate::open`].
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub(crate) fn from_parts(
        store: core_store::Store,
        handle: core_store::WriteHandle,
        mut keystore: core_secret::Keystore,
        folded: folded::Folded,
        tables: Arc<core_pack::Tables>,
        verbs: Arc<verbs::VerbTable>,
        machine: core_base::fingerprint::Id,
        copy: core_rows::replica::CopyState,
        ports: Ports,
    ) -> Gate {
        let requested = keystore
            .mldsa87_provider()
            .unwrap_or(core_secret::signing::MlDsa87ProviderId::DEFAULT);
        let status = core_secret::signing::select_mldsa87_provider(requested);
        keystore.set_mldsa87_provider(status.serving);
        Self::from_parts_with_mldsa87(
            store, handle, keystore, folded, tables, verbs, machine, copy, ports, status,
        )
    }

    /// Puts a Gate together from parts already made with an already-selected per-Gate
    /// [`core_secret::signing::MlDsa87ProviderStatus`], never calling `mldsa87_startup_status()`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_parts_with_mldsa87(
        store: core_store::Store,
        mut handle: core_store::WriteHandle,
        mut keystore: core_secret::Keystore,
        folded: folded::Folded,
        tables: Arc<core_pack::Tables>,
        verbs: Arc<verbs::VerbTable>,
        machine: core_base::fingerprint::Id,
        copy: core_rows::replica::CopyState,
        ports: Ports,
        mldsa87_status: core_secret::signing::MlDsa87ProviderStatus,
    ) -> Gate {
        keystore.set_mldsa87_provider(mldsa87_status.serving);
        // Check-in's open asks are read by the people they reach (row m3-go-open-asks-read-by-person): from here the
        // store keeps that index in memory, made from the asks it holds now and kept by each commit after.
        handle.keep_index(core_checkin::ASKS_BY_PERSON);
        // A post's room is found by the act's place (row m3-go-post-finds-its-room-by-key): the rooms and the private
        // threads by place, kept the same way.
        handle.keep_index(core_gate_read::judge::ROOMS_BY_PLACE);
        handle.keep_index(core_gate_read::judge::THREADS_BY_PLACE);
        handle.keep_index(core_gate_read::judge::THREADS_BY_MEMBER);
        handle.keep_index(kinds::RECEIPT_BY_TIME);
        // A record of one actor reads that actor's receipts (job oneiron-engine-perf-build-opus-20261229).
        handle.keep_index(kinds::RECEIPT_BY_ACTOR);
        // A read of one kind reads the rows of that kind (job oneiron-engine-perf-build-opus-20261229): the entities
        // and the records by kind, kept the same way.
        handle.keep_index(core_memory::read::ENTITY_BY_KIND);
        handle.keep_index(core_memory::read::RECORD_BY_KIND);
        handle.keep_index(core_memory::lineage::LINEAGE_BY_SOURCE);
        handle.keep_index(core_memory::lineage::EDGE_BY_TO);
        handle.keep_index(core_memory::holders::HOLDERS_BY_PERSON);
        // A list of what is about one thing reads the entities that name it.
        handle.keep_index(core_rows::memory::ENTITY_BY_ABOUT);
        // Half a pair whose other row is gone is found by what it names (row vault-ids-bind-a-number-once).
        handle.keep_index(kinds::model_numbers::LONG_BY_NAMED);
        ports.attach_bodies(&verbs);
        let came_in_from = core_rows::store::View::seq(&store.snapshot());
        Gate {
            store,
            writer: commit::Writer::new(handle),
            read_handle: Default::default(),
            publishing_deferred: Default::default(),
            keystore,
            folded: Arc::new(folded),
            tables,
            verbs,
            machine,
            copy,
            ports,
            renewed: Default::default(),
            live: Default::default(),
            reconnect: receive::ReconnectBarrier::new(),
            home_authority: switch::HomeAuthority::open(),
            send_fence: effect::SendFence::default(),
            cleared: Default::default(),
            own_key: Default::default(),
            runner: Default::default(),
            sessions: Default::default(),
            compiled: Vec::new(),
            bodies: Vec::new(),
            line_raise_allowed: false,
            boot: core_base::fingerprint::Id::of(PURPOSE_BOOT, &[b"not set"]),
            public_places: Vec::new(),
            signing_key: None,
            nested: 0,
            read_inside: None,
            last_use: tier_of::LastUse::new(tier_of::BATCH),
            uses_due: Vec::new(),
            asking: 0,
            sub_trace: None,
            read_only_eval: false,
            metered: None,
            quoted_call: None,
            asked_at: None,
            staged_parts: Vec::new(),
            blob_uploads: Default::default(),
            told_held: Default::default(),
            parked_seals_owed: true,
            standing_access: Default::default(),
            peer_receipt_lines: Default::default(),
            waits_looked_through: 0,
            texts_looked_through: 0,
            fresh: Arc::new(open::SecretFresh),
            unread_asked: 0,
            in_erase_sweep: false,
            feed_held: Default::default(),
            door_waiting: None,
            due_slice: None,
            due_goes_on: None,
            hearing_ran_at: None,
            tier_walk: Default::default(),
            came_in: Default::default(),
            came_in_from,
            reads_answered: Default::default(),
            steps_now: None,
            pending_hold_cut: None,
            pending_session_evidence: None,
            session_commit_wraps: std::collections::BTreeMap::new(),
            index_embedder: IndexEmbedderState::default(),
            mldsa87_status,
            notice_told: std::collections::BTreeSet::new(),
        }
    }

    /// Startup / live status of the ML-DSA-87 provider serving on this machine (names the serving
    /// target and any KAT fallback failure).
    pub fn mldsa87_provider_status(&self) -> &core_secret::signing::MlDsa87ProviderStatus {
        &self.mldsa87_status
    }

    /// Runs `f` with this thread's active ML-DSA-87 provider scoped to this Gate's serving
    /// provider, without reading or mutating process-global provider state.
    pub(crate) fn with_mldsa87<R>(&self, f: impl FnOnce() -> R) -> R {
        core_secret::signing::with_mldsa87_provider(self.mldsa87_status.serving, f)
    }

    /// Judges a stored receipt's signature against this Gate's folded trusted pins, scoped to this
    /// Gate's serving ML-DSA-87 provider.
    pub fn receipt_verdict(&self, receipt: &types::Receipt) -> commit::ReceiptJudged {
        self.with_mldsa87(|| commit::receipt_verdict(&self.store.snapshot(), &self.folded, receipt))
    }

    /// The step profile's handle of the host's call `call`, while that call runs; `None` for any other act.
    pub(crate) fn steps_of(&self, call: &types::CallId) -> Option<core_rows::time::StepHandle> {
        self.steps_now
            .as_ref()
            .filter(|(now, _)| now == call)
            .map(|(_, steps)| steps.clone())
    }

    opened! {
    /// One read state at this moment: the newest snapshot with the folded state that belongs to
    /// it. Every judgement of one step reads this one value.
    pub fn read_state(&self, times: Times) -> ReadState {
        // A catalogue rebuild replaces the whole table, not the Gate's ports.
        self.ports.attach_bodies(&self.verbs);
        let mut snapshot = self.store.snapshot();
        if let Some(trace) = &self.sub_trace {
            snapshot.attach_trace(Arc::clone(trace));
        }
        ReadState {
            snapshot,
            folded: self.folded.clone(),
            tables: self.tables.clone(),
            verbs: self.verbs.clone(),
            copy: self.copy,
            machine: self.machine,
            times,
        }
    }
    }

    pub(crate) fn notify_observing_ports(&self, times: Times) {
        self.send_fence.recheck(self, Some(times.authority));
        if self.ports.outside.values().any(|p| p.observes_vault()) {
            let read = self.read_state(times);
            for port in self.ports.outside.values() {
                if port.observes_vault() {
                    port.observe_vault(&read);
                }
            }
        }
    }

    /// VA-4: whether this vault serves a request or ordinary background work, read from its end row as it stands.
    /// A deleted, gone or erased vault serves nothing; an end row that does not read fails closed. The one place
    /// the entries ask (`call`, `tick`, `receive`, the row capsule's seal and open).
    pub(crate) fn serves(&self) -> Result<(), core_base::register::Refusal> {
        core_vault::end::serves(core_vault::end::read_end(&self.store.snapshot())?.as_ref())
    }

    /// The compiled packs of this build whose declaration is not the one in force in this vault (row
    /// pack-accept-upgrade): each with the version in force, the version this build links, and what the linked
    /// declaration asks beyond the one in force. The Gate takes none of them by itself: a Grant is the Owner's act, and
    /// his `pack.accept_upgrade` of the linked declaration takes one.
    pub fn changed_packs(&self) -> Vec<ChangedPack> {
        self.pack_status(&[]).0
    }

    /// [`Gate::changed_packs`] together with the names in `stock` that are not currently active in
    /// the vault's catalogue, read from one snapshot and one catalogue scan.
    pub fn pack_status<'a>(&self, stock: &[&'a str]) -> (Vec<ChangedPack>, Vec<&'a str>) {
        let snap = self.store.snapshot();
        let (rows, _) = core_pack::read_catalogue(&snap);
        let missing = if stock.is_empty() {
            Vec::new()
        } else {
            stock
                .iter()
                .copied()
                .filter(|name| {
                    !rows.iter().any(|row| {
                        row.name().as_str() == *name
                            && row.state == core_pack::PackState::Active
                            && row.pin_in_force().is_some()
                    })
                })
                .collect()
        };
        let changed = rows
            .into_iter()
            .filter_map(|row| self.changed_pack_for(&snap, row))
            .collect();
        (changed, missing)
    }

    fn changed_pack_for(
        &self,
        snap: &core_store::Snapshot,
        row: core_pack::CatalogueRow,
    ) -> Option<ChangedPack> {
        let pin = row.pin_in_force().filter(|_| {
            matches!(
                row.state,
                core_pack::PackState::Active | core_pack::PackState::Off
            )
        })?;
        let linked = self
            .compiled
            .iter()
            .find(|d| &d.name == row.name())
            .filter(|d| d.pin() != pin)?;
        let old = row.declaration(&pin.hash).ok()?;
        let mut asks = core_pack::widening(&old, linked);
        let mut can_auto_land = row.state == core_pack::PackState::Active
            && row.apart.is_none()
            && !core_pack::is_reserved(row.name())
            && old.pin() == pin
            && (!linked.body.carries_code() || self.bodies.iter().any(|b| b.pin() == linked.pin()))
            && core_pack::can_auto_land(&old, linked);
        match crate::core_body::part_a::pack::resolve_proved_base(
            snap,
            &self.folded,
            row.name(),
            &|pack| crate::open::read_proved_catalogue_record(snap, pack),
        ) {
            crate::core_body::part_a::pack::ProvedBase::None => {}
            crate::core_body::part_a::pack::ProvedBase::Unreadable => {
                can_auto_land = false;
            }
            crate::core_body::part_a::pack::ProvedBase::Decl(base_decl) => {
                if !core_pack::can_auto_land(&base_decl, linked) {
                    can_auto_land = false;
                }
                asks = crate::core_body::part_a::pack::merge_widening(
                    asks,
                    core_pack::widening(&base_decl, linked),
                );
            }
        }
        Some(ChangedPack {
            pack: linked.name.clone(),
            in_force: pin.version,
            linked: linked.version,
            linked_pin: linked.pin(),
            can_auto_land,
            asks,
        })
    }

    /// The store's commit number now.
    pub fn seq(&self) -> u64 {
        use core_rows::store::View;
        self.store.snapshot().seq()
    }

    /// Waits for a background compaction running beside the writer to finish and publish its files.
    #[cfg(feature = "opened_for_its_tests")]
    #[doc(hidden)]
    pub fn finish_compaction(&mut self) -> Result<(), core_base::register::Refusal> {
        self.writer.handle.finish_compaction().map(|_| ())
    }

    /// What the store holds in memory now, by holder (row m3-an-act-is-small-in-memory): `(holder, entries, bytes,
    /// spare)` ([`core_store::Store::held_by_holder`]).
    pub fn held_by_holder(&self) -> Vec<(String, u64, u64, u64)> {
        self.store.held_by_holder()
    }

    /// This machine's id (the storage id of this copy while it has no profile).
    pub fn machine(&self) -> core_base::fingerprint::Id {
        self.machine
    }

    /// The vault's first person, as People's part stands: the person a host that roots the vault
    /// signs in for the account the vault was made for. A read of who it is, never a proof.
    pub fn first_person(&self) -> Option<core_people::PersonId> {
        self.folded.people.first_person()
    }

    /// Every key that speaks for a person now (bound to them, and they are in), with that person, as People's part
    /// stands: what the host's process port reads to carry a key folder into a seat's fenced run only for the person
    /// the key speaks for. A read of who holds which key, never a proof.
    pub fn speaking_keys(&self) -> Vec<(core_secret::PublicKey, core_people::PersonId)> {
        self.folded.people.speaking_keys().collect()
    }

    /// The authority key of the first person's recovery root, as People's part stands: the public key that names
    /// the kit which is their way back in. `None` while they have none.
    pub fn first_recovery_root(&self) -> Option<core_secret::PublicKey> {
        self.folded
            .people
            .recovery_root_of(&self.folded.people.first_person()?)
    }

    /// True when `person` currently holds Owner authority in this vault.
    pub fn is_owner_person(&self, person: core_base::fingerprint::Id) -> bool {
        self.folded.owners().iter().any(|o| o.0 == person)
    }

    /// Read-only store snapshot for host-side caller-proved queries.
    pub fn store_snapshot(&self) -> core_store::Snapshot {
        self.store.snapshot()
    }

    /// Current monotonically increasing publication epoch of the underlying store's snapshot.
    pub fn store_snapshot_epoch(&self) -> u64 {
        self.store.snapshot_epoch()
    }

    /// Masks any secret value known to this machine's keystore in `text`.
    pub fn mask_known_values(&self, text: &str) -> String {
        self.keystore.mask_known_values(text)
    }

    /// Feed items (each carrying key, kind, deleted flag, and place) committed strictly after
    /// `after` that the Store's feed still keeps, in commit order.
    pub fn feed_items_since(&self, after: u64) -> Vec<core_store::FeedItem> {
        self.store.feed_items_since(after)
    }

    /// Value in force of a machine-level Setting key on this Gate's machine (using Setting's own
    /// fail-closed strictest value on unreadable or conflicted rows); `None` when the key is not
    /// declared in this build's tables.
    pub fn machine_setting_in_force(
        &self,
        key: &core_base::register::Name,
    ) -> Option<core_decls::setting::Value> {
        if self.tables.keys.get(key).is_none() {
            return None;
        }
        let at = core_setting::ReadAt {
            machine: Some(self.machine),
            ..core_setting::ReadAt::vault()
        };
        core_setting::value_in_force(&self.store.snapshot(), &self.tables.keys, key, &at)
            .ok()
            .map(|in_force| in_force.value)
    }

    /// Deciding revision of one Setting slot on this Gate.
    pub fn setting_slot_revision(
        &self,
        key: &core_base::register::Name,
        place: core_decls::setting::SettingPlace,
    ) -> Option<core_base::fingerprint::Id> {
        use core_rows::store::View;
        if self.folded.rooted {
            let heads = self.folded.setting.heads(&core_setting::SlotId {
                key: key.clone(),
                place,
            });
            (heads.len() == 1).then(|| heads[0])
        } else {
            self.store
                .snapshot()
                .get(&core_setting::value_row_key(key, &place))
                .map(|r| r.version())
        }
    }

    /// The mark in force for Setting `key` in this Gate's fold, if moved from default.
    pub fn setting_mark(
        &self,
        key: &core_base::register::Name,
    ) -> Option<core_decls::setting::SetBy> {
        self.folded.setting.mark(key)
    }

    /// True when `person` holds Owner authority or a standing vault-level Owner Grant naming
    /// risky Setting `key` at `(place, at)`.
    pub fn person_may_change_risky_setting(
        &self,
        person: core_base::fingerprint::Id,
        key: &core_base::register::Name,
        place: core_rows::scope::Place,
        at: core_rows::scope::Moment,
    ) -> bool {
        let pid = core_people::PersonId(person);
        if self.folded.owners().contains(&pid) {
            return true;
        }
        if !self.folded.people.is_in(&pid) {
            return false;
        }
        let snapshot = self.store.snapshot();
        let chain = match place.project {
            core_rows::scope::Axis::One(project) => {
                core_project::parent_chain(&snapshot, core_project::ProjectId(project))
                    .unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(place),
        };
        !core_grant::judge::owner_grants_naming(
            &core_decls::grant::Holder::person(pid),
            key,
            &core_grant::Reach::Vault,
            &self.folded.grant,
            &self.folded.people,
            &chain,
            at,
        )
        .is_empty()
    }

    /// The settled signed act id and verified signer (`Holder`) of one Setting slot on this Gate.
    pub fn setting_slot_signed_act(
        &self,
        key: &core_base::register::Name,
        place: core_decls::setting::SettingPlace,
    ) -> Option<(core_base::fingerprint::Id, core_decls::grant::Holder)> {
        if !self.folded.rooted {
            return None;
        }
        let heads = self.folded.setting.heads(&core_setting::SlotId {
            key: key.clone(),
            place,
        });
        let [head] = heads.as_slice() else {
            return None;
        };
        let snapshot = self.store.snapshot();
        let signed = core_vault::log::act(&snapshot, &core_vault::ActId(*head))?;
        let who = signed
            .body
            .actor
            .or_else(|| {
                self.folded
                    .people
                    .person_of_key(&signed.body.signer)
                    .map(Into::into)
            })
            .map(core_decls::grant::Holder::person)
            .or_else(|| {
                let m = self.folded.machine.machine_of_key(&signed.body.signer)?;
                self.folded
                    .machine
                    .stood_for(
                        &m,
                        &signed.id(),
                        &signed.body.parents,
                        self.folded.ancestry(),
                    )
                    .then_some(core_decls::grant::Holder::machine(m.0))
            })?;
        Some((*head, who))
    }

    /// True when the named call is currently held for `(place, actor)`.
    pub fn call_is_held_for(
        &self,
        call_name: &str,
        place: core_rows::scope::Place,
        actor: core_decls::grant::Holder,
    ) -> bool {
        let snapshot = self.store.snapshot();
        let call_id = types::CallId::of(&[call_name.as_bytes()]);
        commit::find_call(&snapshot, &call_id).is_some_and(|kept| {
            kept.end == types::ReceiptEnd::Held
                && commit::read_receipt(&snapshot, &kept.receipt)
                    .is_some_and(|r| r.place == place && r.actor == actor)
        })
    }
}

impl Gate {
    /// Objective 52: asks the core's port `store.tier_of` of the page `asked`, as the one pack in force that fills it,
    /// and tells `mover` the pairs it was told for each thing of the page ([`tier_of`]). How many things the mover was
    /// told of; `Ok(0)` when nobody fills the port. A refusal moves nothing.
    pub fn ask_tier_of(
        &mut self,
        asked: &core_pack_api::tier_of::Asked,
        mover: &mut dyn tier_of::Mover,
        times: Times,
    ) -> Result<usize, core_base::register::Refusal> {
        tier_of::ask(self, asked, mover, times)
    }

    /// Objective 52: when `thing` was last used by an act that was handed it or wrote it, as the core keeps it (also
    /// read back after a close and an open); `None` for a thing the Store does not keep.
    pub fn last_use_of(
        &self,
        thing: &core_rows::store::RowKey,
    ) -> Option<core_rows::scope::Moment> {
        tier_of::last_use_of(self, thing)
    }

    /// Objective 52: writes every use that waits in one batch, as the host closes the vault. A host that stops
    /// without it loses only the uses that waited.
    pub fn write_last_uses(&mut self, times: Times) -> Result<(), core_base::register::Refusal> {
        tier_of::write_waiting(self, times)
    }
}

/// The deciding revision of one Setting slot in `read`: the single signed act id in a rooted
/// vault, or the stored `setting.value` row version in an unrooted vault.
pub fn setting_rule_revision(
    read: &types::ReadState,
    key: &core_base::register::Name,
    place: core_decls::setting::SettingPlace,
) -> Option<core_base::fingerprint::Id> {
    use core_rows::store::View;
    if read.folded.rooted {
        let heads = read.folded.setting.heads(&core_setting::SlotId {
            key: key.clone(),
            place,
        });
        (heads.len() == 1).then(|| heads[0])
    } else {
        read.snapshot
            .get(&core_setting::value_row_key(key, &place))
            .map(|r| r.version())
    }
}

/// Effective settled Setting value for `(key, place, person)` along `place`'s parent chain,
/// together with its deciding revision when decided by a stored row.
pub fn effective_setting_value(
    read: &types::ReadState,
    key: &core_base::register::Name,
    place: core_rows::scope::Place,
    person: Option<core_base::fingerprint::Id>,
) -> Option<(
    core_decls::setting::Value,
    Option<core_base::fingerprint::Id>,
)> {
    let chain = match place.project {
        core_rows::scope::Axis::One(project) => {
            core_project::parent_chain(&read.snapshot, core_project::ProjectId(project))
                .unwrap_or_default()
        }
        core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(place),
    };
    let at = core_setting::ReadAt {
        chain,
        person,
        machine: Some(read.machine),
        item: None,
        row: None,
    };
    let in_force =
        core_setting::value_in_force(&read.snapshot, &read.tables.keys, key, &at).ok()?;
    if in_force.standing != core_decls::setting::SlotStanding::Settled {
        return None;
    }
    let rev = match in_force.source {
        core_decls::setting::Source::Row(sp) => setting_rule_revision(read, key, sp),
        core_decls::setting::Source::Pin(sp) => {
            use core_rows::store::View;
            if read.folded.rooted {
                let heads = read.folded.setting.pin_heads(&core_setting::SlotId {
                    key: key.clone(),
                    place: sp,
                });
                (heads.len() == 1).then(|| heads[0])
            } else {
                read.snapshot
                    .get(&core_setting::pin_value_row_key(key, &sp))
                    .map(|r| r.version())
            }
        }
        _ => None,
    };
    Some((in_force.value, rev))
}

/// True when `grant_id` currently stands as an ordinary place-scoped Grant for `lead` holding
/// `power` at `place` at `now`.
pub fn grant_authorizes_job(
    read: &types::ReadState,
    lead: core_base::fingerprint::Id,
    grant_id: core_base::fingerprint::Id,
    place: core_rows::scope::Place,
    now: core_rows::scope::Moment,
    power: &core_base::register::Name,
) -> bool {
    let covers = |reach: core_grant::Reach| match reach {
        core_grant::Reach::Vault => true,
        core_grant::Reach::At(at) => place.is_inside(&at),
    };
    read.folded
        .grant
        .grant(&core_grant::GrantId(grant_id))
        .is_some_and(|(g, state)| {
            state == core_grant::GrantState::Standing
                && g.holder == core_decls::grant::Holder::person(lead)
                && g.powers.contains(power)
                && g.kind.is_ordinary()
                && matches!(g.reach, core_grant::Reach::At(at) if place.is_inside(&at))
                && g.kind.ends().is_none_or(|end| end > now)
                && !g
                    .narrowings
                    .iter()
                    .any(|n| covers(n.at) && n.removes.contains(power))
        })
}

/// The purpose of the boot number.
pub const PURPOSE_BOOT: core_base::fingerprint::Purpose =
    core_base::fingerprint::Purpose::new("gate.boot");

/// Two helpers of the walk (in core-gate-tests) that tests staying here also use. Tests only.
#[cfg(test)]
mod max_hops_sweep_guard;
#[cfg(test)]
mod walk;

/// One compiled pack whose declaration in this build is not the one in force in the vault ([`Gate::changed_packs`]).
#[derive(Clone, Debug)]
pub struct ChangedPack {
    pub pack: core_base::register::Name,
    pub in_force: core_pack_api::Version,
    pub linked: core_pack_api::Version,
    /// Exact `(pack, version, hash)` pin of the linked declaration waiting in this build.
    pub linked_pin: core_pack_api::Pin,
    /// True when this waiting upgrade is eligible to land without asking more (`core_pack::can_auto_land`).
    pub can_auto_land: bool,
    /// What the linked declaration asks beyond the one in force.
    pub asks: core_pack::Widening,
}

/// One bound home index embedder owned directly by [`Gate`] (no global static map), so dropping
/// the Gate releases the registry, [`host::model_channel::ModelPath`] and runtime transport.
pub(crate) struct BoundIndexEmbedder {
    pub(crate) embedder: std::sync::Weak<dyn core_memory::index::Embedder + Send + Sync>,
    pub(crate) registry: Arc<host::model_channel::Registry>,
    pub(crate) path: host::model_channel::ModelPath,
    pub(crate) generation: u64,
    /// The proved destination of the bound link: `Destination::Home` for home channels,
    /// `Destination::External(target)` for external endpoints.
    pub(crate) destination: core_gate_read::model_routes::Destination,
}

/// Exact state under which a `WORK_VECTOR` marker received `VectorFill::NoAnswer`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DeferredVectorWork {
    pub(crate) binding_gen: u64,
    pub(crate) session_gen: core_base::fingerprint::Id,
    pub(crate) space: core_base::fingerprint::Id,
    /// How far the embedder had come before it was asked ([`core_memory::index::Embedder::progress`]).
    pub(crate) progress: u64,
    pub(crate) marker_token: core_base::fingerprint::Id,
    pub(crate) text_version: core_base::fingerprint::Id,
    pub(crate) source_version: core_base::fingerprint::Id,
}

/// Exact document-row revision tuple bound into an entity's durable [`TextRevisionWitness`].
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct DocRevisionWitness {
    pub(crate) key: Vec<u8>,
    pub(crate) row_version: core_base::fingerprint::Id,
    pub(crate) lineage_version: Option<core_base::fingerprint::Id>,
    pub(crate) mark_version: Option<core_base::fingerprint::Id>,
    pub(crate) archive_version: Option<core_base::fingerprint::Id>,
}

/// Durable exact-revision witness binding one `TABLE_TEXT` version to the exact source row
/// (and, for `TABLE_ENTITY`, every document row) versions that produced it.
/// Structurally excludes ephemeral `marker.token` so staleness never depends on marker re-owing.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct TextRevisionWitness {
    pub(crate) text_version: core_base::fingerprint::Id,
    pub(crate) source_version: core_base::fingerprint::Id,
    pub(crate) lineage_version: Option<core_base::fingerprint::Id>,
    pub(crate) mark_version: Option<core_base::fingerprint::Id>,
    pub(crate) archive_version: Option<core_base::fingerprint::Id>,
    pub(crate) entity_docs: Vec<DocRevisionWitness>,
}

/// Exact source/text revision state observed stale in the store feed before feed pruning, kept for
/// the life of this open [`Gate`] without gating on ephemeral `marker.token`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StaleVectorWitness {
    pub(crate) revision: TextRevisionWitness,
}

/// A map of `WORK_VECTOR` marker keys with a count of every change made to it (job
/// oneiron-engine-perf-build-opus-20261229): what a kept answer of `tick::markers::has_runnable_vector_work` names of the
/// markers the embedder gave no answer for and of the stale witnesses, so that it is asked again after any change of
/// them, through whichever of these doors it came.
pub(crate) struct CountedMap<V> {
    entries: std::collections::BTreeMap<Vec<u8>, V>,
    changes: u64,
}

impl<V> Default for CountedMap<V> {
    fn default() -> Self {
        CountedMap { entries: std::collections::BTreeMap::new(), changes: 0 }
    }
}

impl<V> CountedMap<V> {
    pub(crate) fn get(&self, key: &[u8]) -> Option<&V> {
        self.entries.get(key)
    }
    pub(crate) fn insert(&mut self, key: Vec<u8>, value: V) {
        self.changes += 1;
        self.entries.insert(key, value);
    }
    pub(crate) fn extend(&mut self, values: impl IntoIterator<Item = (Vec<u8>, V)>) {
        for (key, value) in values {
            self.insert(key, value);
        }
    }
    pub(crate) fn remove(&mut self, key: &[u8]) {
        if self.entries.remove(key).is_some() {
            self.changes += 1;
        }
    }
    pub(crate) fn retain(&mut self, keep: impl FnMut(&Vec<u8>, &mut V) -> bool) {
        let before = self.entries.len();
        self.entries.retain(keep);
        if self.entries.len() != before {
            self.changes += 1;
        }
    }
    pub(crate) fn clear(&mut self) {
        if !self.entries.is_empty() {
            self.changes += 1;
            self.entries.clear();
        }
    }
    /// How many changes were made since the Gate opened.
    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }
}

/// Gate-owned binding, `NoAnswer` deferral and pre-prune stale-witness state for `WORK_VECTOR`.
#[derive(Default)]
pub(crate) struct IndexEmbedderState {
    pub(crate) binding: Option<BoundIndexEmbedder>,
    /// Set by a bind until a tick has looked whether the bound space lacks a vector that nothing owes.
    pub(crate) bound_anew: bool,
    pub(crate) next_binding_gen: u64,
    pub(crate) deferred_no_answer: CountedMap<DeferredVectorWork>,
    pub(crate) stale_witnesses: CountedMap<StaleVectorWitness>,
    /// What `tick::markers::has_runnable_vector_work` last answered, with everything that answer was made from
    /// (job oneiron-engine-perf-build-opus-20261229): asked twice a tick and once after each call, it walked every
    /// vector marker each time, and a vault whose markers all wait walked all of them at every look.
    pub(crate) runnable_looked: std::sync::Mutex<Option<(tick::RunnableVectorLook, bool)>>,
    /// What the kept feed says of each key, carried from one tick to the next (`FeedRecency`).
    pub(crate) recency: std::sync::Mutex<tick::FeedRecency>,
    /// The commit up to which every marker was looked at for the latch; `None`: none was in this open.
    pub(crate) latched: Option<u64>,
    /// The vectors owed by the commits since then (`commit::land_with_outcomes`).
    pub(crate) owed: std::collections::BTreeSet<Vec<u8>>,
}

impl Gate {
    /// Cancels one specific awaited duplex call (by its own `CallId` or its outer waiting
    /// `CallId`) without disturbing sibling calls.
    pub fn cancel_duplex(
        &mut self,
        call: CallId,
        times: Times,
    ) -> Result<Option<Receipt>, core_base::register::Refusal> {
        effect::duplex::cancel_duplex(self, call, times)
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.send_fence.revoke();
        effect::duplex::shutdown_all(self);
        if let Some((handle, _)) = self.read_handle.take() {
            handle.close();
        }
    }
}
