//! Local inference: how a machine of the vault runs pinned model weights (pack brief `local-inference`).
//!
//! The pack's body is an ORGAN, one supervised process on each machine (the owner's ruling of 3 Nov 2026). The node
//! host registers and dispatches this pack's verbs (`local.status`, `local.slot.describe`, `local.slot.serve`,
//! `local.weights.want`, `local.weights.drop`, and `local.weights.fetch`) through the Gate as a compiled body via
//! `hosts/node/src/local_models/organ.rs` (`LocalInferenceBody`), linked into the base host in
//! `hosts/home/src/linked.rs` (without a verified local runtime, serve answers `local.not_ready`; `want` does not yet
//! arm the fetch job and remote weight fetching is not enabled on the host). This crate holds the declaration, the
//! forms other packs read, and the organ's pure rules and entries as values in, values out.

pub mod declaration;
pub mod forms;
pub mod vault_bytes;

// The rules of the weights, one module per rule (each names its old file and lines).
pub mod served_at_home;
pub mod slot_failure;
pub mod this_machine;
pub mod weights_difference;
pub mod weights_licence;
pub mod weights_pin;
pub mod weights_state;

// The organ's entries, as values (called by `hosts/node/src/local_models/organ.rs`).
pub mod device_talk;
pub mod organ_entry;
pub mod settings_read;

// The pure modules ported ahead of the first build (`PORTED.md`).
pub mod bundle_ustar;
pub mod checkpoint_files;
pub mod dispatch_eligibility;
pub mod dispatch_turns;
pub mod drafter_load_set;
pub mod engine_preference;
pub mod exl3_frame;
pub mod hub_revision;
pub mod launch_identity;
pub mod llama_launch_identity;
pub mod runtime_probe;
pub mod score_read;
pub mod session_planner;
pub mod session_policy;
pub mod tagger_bundle_manifest;

#[cfg(test)]
#[path = "../../test_slot.rs"]
pub mod test_slot;

#[cfg(test)]
mod tests;

use core_pack_api::base::register::Name;

pub use declaration::{VERSION, declaration};

/// Walks every wire form owned by `pack-local-inference`.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

/// The pack's name.
pub const PACK: Name = Name::new("local");

/// The kinds: one table of the pack's own.
pub mod kinds {
    use super::Name;
    /// What is wanted, present or failed on one machine, for one pin: keyed by the pin's digest; it stays on its machine.
    pub const WEIGHTS: Name = Name::new("local.weights");
}

/// The verbs.
pub mod verbs {
    use super::Name;
    /// A read: what is wanted, present or failed on this machine.
    pub const STATUS: Name = Name::new("local.status");
    /// Pins a model on this machine; the licence is shown first; arms the fetch job for that pin.
    pub const WANT: Name = Name::new("local.weights.want");
    /// The job's verb: one GET for each pinned file, each hash checked.
    pub const FETCH: Name = Name::new("local.weights.fetch");
    /// Frees the disk, takes back a want, clears a failed one.
    pub const DROP: Name = Name::new("local.weights.drop");
    /// The entry that fills `model.slot`/`serve`.
    pub const SLOT_SERVE: Name = Name::new("local.slot.serve");
    /// The entry that fills `model.slot`/`describe` (a read).
    pub const SLOT_DESCRIBE: Name = Name::new("local.slot.describe");
}

/// The jobs.
pub mod jobs {
    use super::Name;
    /// Armed for one wanted pin by `local.weights.want`; fetches the files of that pin and checks each hash.
    pub const FETCH: Name = super::verbs::FETCH;
}

/// The Setting keys (all NORMAL: the brief's ruling (a)).
pub mod keys {
    use super::Name;
    pub const ON: Name = Name::new("local.on");
    pub const IDLE_STOP: Name = Name::new("local.idle_stop");
    pub const WARM: Name = Name::new("local.warm");
    pub const UPDATE: Name = Name::new("local.update");
    pub const LICENCES_NONCOMMERCIAL: Name = Name::new("local.licences.noncommercial");
    pub const FETCH_RETRY_FIRST_SECS: Name = Name::new("local.fetch.retry_first_secs");
    pub const FETCH_RETRY_LONGEST_SECS: Name = Name::new("local.fetch.retry_longest_secs");
    pub const DISPATCH_LIVE_STREAK_CAP: Name = Name::new("local.dispatch.live_streak_cap");
    pub const DISPATCH_LIVE_BATCH_CAP: Name = Name::new("local.dispatch.live_batch_cap");
    pub const DISPATCH_BULK_BATCH_CAP: Name = Name::new("local.dispatch.bulk_batch_cap");
    pub const DISPATCH_LIVE_PENDING_CAP: Name = Name::new("local.dispatch.live_pending_cap");
    pub const DISPATCH_BULK_PENDING_CAP: Name = Name::new("local.dispatch.bulk_pending_cap");
    pub const ENGINE_PREFERRED_P50_GAIN_PERMILLE: Name =
        Name::new("local.engine.preferred_p50_gain_permille");
    pub const ENGINE_PREFERRED_P95_SLACK_PERMILLE: Name =
        Name::new("local.engine.preferred_p95_slack_permille");
    pub const SESSION_PARK_IDLE_AFTER_SECS: Name = Name::new("local.session.park_idle_after_secs");
    pub const SESSION_PARK_SWEEP_EVERY_SECS: Name =
        Name::new("local.session.park_sweep_every_secs");
    pub const SESSION_SNAPSHOT_MIN_FRONTIER_TOKENS: Name =
        Name::new("local.session.snapshot_min_frontier_tokens");
    pub const SESSION_PLANNER_BINDINGS: Name = Name::new("local.session.planner_bindings");
    pub const EMBED_FORWARD_TOKENS: Name = Name::new("local.embed.forward_tokens");
    pub const TRACE_CAPACITY: Name = Name::new("local.trace.capacity");
}

/// The port the pack offers for its one outside request, and its one operation (a read outside the vault).
pub mod ports {
    use super::Name;
    /// The weights' source: the hub that serves a pinned file.
    pub const SOURCE: Name = Name::new("local.source");
    /// A GET of one pinned file, no body, no login.
    pub const SOURCE_FILE: Name = Name::new("local.source.file");
}

/// The effects.
pub mod effects {
    use super::Name;
    /// The rows of `local.weights` changed.
    pub const ROWS: Name = Name::new("local.rows");
    /// A pinned file was fetched and its hash checked.
    pub const FILE_FETCHED: Name = Name::new("local.file_fetched");
}

/// The words the pack ends in.
pub mod words {
    use super::Name;
    /// A call reached this machine while its process was not ready (starting, or the weights not present).
    pub const NOT_READY: Name = Name::new("local.not_ready");
    /// The machine has no room for the weights a call needs.
    pub const NO_MEMORY: Name = Name::new("local.no_memory");
    /// A fetched file's bytes do not match the pinned hash or length: nothing of the pin is loaded.
    pub const HASH_MISMATCH: Name = Name::new("local.hash_mismatch");
    /// The licence line was shown and the person's yes is asked before the want is taken.
    pub const LICENCE_SHOWN: Name = Name::new("local.licence_shown");
    /// A pin that does not read: a path, a hash, a revision or a count out of form (the refusal names which).
    pub const PIN_REFUSED: Name = Name::new("local.pin_refused");
    /// Every word, for the declaration.
    pub const ALL: [Name; 5] = [
        NOT_READY,
        NO_MEMORY,
        HASH_MISMATCH,
        LICENCE_SHOWN,
        PIN_REFUSED,
    ];
}

/// Names of other packs this pack leans on: copied from their published names, never from their crate.
pub mod leans_on {
    use super::Name;
    // NAMES[model-routing]: the port `model.slot` and its operations (shared/names/model-routing.md, part 1).
    pub const MODEL_SLOT: Name = Name::new("model.slot");
    pub const MODEL_SLOT_SERVE: Name = Name::new("model.slot.serve");
    pub const MODEL_SLOT_DESCRIBE: Name = Name::new("model.slot.describe");
    pub const FORM_SLOT_REQUEST: Name = Name::new("model.form.slot_request");
    pub const FORM_SLOT_ANSWER: Name = Name::new("model.form.slot_answer");
    pub const FORM_SLOT_DESCRIBED: Name = Name::new("model.form.slot_described");
    pub const FORM_NOTHING: Name = Name::new("model.form.nothing");
    /// The codec a provider row with no host names for this pack's offers.
    pub const CODEC_LOCAL: &str = "local";
}
