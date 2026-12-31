//! The **asr** pack: dictation that understands ONE person. It fills the hub's slot `model.transcribe` for that
//! person with a small speech model that runs on the person's own machine, tuned on recordings of their own voice.
//! The recordings never leave the vault; the names the person is shown become the vocabulary; a tuning run is one
//! order at `gpu-jobs`; every tuned adapter is a numbered version, and the person can go back to an earlier one in
//! one act. An erase of the person takes the clips, the labels, the runs and every adapter, with their bytes.
//!
//! The pack's code holds no model runtime: the model runs behind the port `asr.runtime`, which a host fills.
//! A host adds the pack with [`declaration`] and [`body`]. Every name it declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod gpu_forms;
pub mod post_edit;
pub mod rows;
pub mod scoring;
pub mod slot_forms;

#[cfg(test)]
mod tests;

pub use body::AsrBody;
pub use declaration::declaration;
pub use post_edit::{
    LocalLmPolicy, PostEditError, PostEditFallback, PostEditOptions, PostEditResult, PostEditRoute,
    build_local_post_edit_prompt, post_edit_deterministic, post_edit_with_local_lm,
    verify_local_post_edit_reply,
};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("asr");

/// Its kinds of row, each a plain table of its own name, keyed by the person (`<person id>/...`) and going with the
/// erase of that person.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One clip of a person's own speech: its audio as large bytes, the microphone's tag, its length, its split.
    pub const CLIP: Name = Name::new("asr.clip");
    /// The label of one clip: its text and who wrote it (a teacher model, or the person, whose label wins).
    pub const LABEL: Name = Name::new("asr.label");
    /// One tuned adapter of a person: its version, base, run, bytes, held-out numbers and state.
    pub const ADAPTER: Name = Name::new("asr.adapter");
    /// One tuning run of a person: the order at `gpu-jobs`, the splits' version, the settings, its end.
    pub const RUN: Name = Name::new("asr.run");
}

/// Its verbs and jobs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A person keeps a clip of their own speech (only while `asr.retain_audio` is on for them).
    pub const CLIP_KEEP: Name = Name::new("asr.clip.keep");
    /// A person drops one of their clips, its label and its bytes.
    pub const CLIP_DROP: Name = Name::new("asr.clip.drop");
    /// A person corrects the label of one of their clips; their label replaces a teacher's.
    pub const CLIP_CORRECT: Name = Name::new("asr.clip.correct");
    /// The caller's own clips with their labels.
    pub const CLIPS_LIST: Name = Name::new("asr.clips.list");
    /// The caller's hotwords as they stand, each with the row it came from.
    pub const VOCABULARY_READ: Name = Name::new("asr.vocabulary.read");
    /// Asks for one tuning run of the caller's adapter now: one order at `gpu-jobs`.
    pub const TUNE: Name = Name::new("asr.tune");
    /// The caller's adapters, every version with its numbers and state.
    pub const ADAPTERS_LIST: Name = Name::new("asr.adapters.list");
    /// Puts a candidate in force when its held-out numbers are better; else says which number is not.
    pub const ADAPTER_PROMOTE: Name = Name::new("asr.adapter.promote");
    /// Puts the version in force before the current one in force again.
    pub const ADAPTER_BACK: Name = Name::new("asr.adapter.back");
    /// One run of the caller's, as it stands.
    pub const RUN_READ: Name = Name::new("asr.run.read");
    /// The job: labels for clips that have none, by a teacher at a route attested local.
    pub const LABEL_OWED: Name = Name::new("asr.label.owed");
    /// The job: a run for each person with enough labelled minutes since their last run.
    pub const TUNE_DUE: Name = Name::new("asr.tune.due");
    /// The job: reads each open run's order; at its end writes the adapter as a candidate with its numbers.
    pub const RUN_SETTLE: Name = Name::new("asr.run.settle");
    /// The entry that fills the hub's `model.slot.serve` for `Transcribe`.
    pub const SLOT_SERVE: Name = Name::new("asr.slot.serve");
    /// The entry that fills the hub's `model.slot.describe`.
    pub const SLOT_DESCRIBE: Name = Name::new("asr.slot.describe");
}

/// The port this pack offers. A HOST fills it with the model runtime of the machine (need ASR-N1); until one does,
/// the filler is the pack named in `asr.runtime.filled_by`.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const RUNTIME: Name = Name::new("asr.runtime");
    /// Audio, the base, the adapter or none, the hotwords with their score in: the text and the seconds it took out.
    pub const RUNTIME_DECODE: Name = Name::new("asr.runtime.decode");
    /// Which bases this machine can run.
    pub const RUNTIME_DESCRIBE: Name = Name::new("asr.runtime.describe");
}

/// The names of other packs this pack calls or fills, spelled from their names pages (a pack names no other pack).
pub mod other {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]: the hub's port and the kind of call a teacher label is asked by.
    pub const SLOT: Name = Name::new("model.slot");
    pub const SLOT_SERVE: Name = Name::new("model.slot.serve");
    pub const SLOT_DESCRIBE: Name = Name::new("model.slot.describe");
    pub const TRANSCRIBE: Name = Name::new("model.transcribe");
    /// The offers able to serve a role, each with where it runs; and one attempt at one named offer.
    pub const OFFERS: Name = Name::new("model.offers");
    /// The hub's attempt OFF THE RECORD: the Gate keeps no answer of it, so the teacher's transcript of a clip stays
    /// in no kept answer past an erase.
    pub const ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    /// The hub's fill turn of a place: named in `ActInput::binds` by a call that may be held (its section 0a).
    pub const FILL_TURN: Name = Name::new("model.fill");
    // NAMES[gpu-jobs]: one pinned trainer and order per run, the order's read and its outputs.
    pub const GPU_WORKLOAD_READ: Name = Name::new("gpu.workload.read");
    pub const GPU_WORKLOAD_PIN: Name = Name::new("gpu.workload.pin");
    pub const GPU_WORKLOAD_WITHDRAWN: Name = Name::new("gpu.workload_withdrawn");
    pub const GPU_ORDER_PLACE: Name = Name::new("gpu.order.place");
    pub const GPU_ORDER_READ: Name = Name::new("gpu.order.read");
    pub const GPU_OUTPUT_READ: Name = Name::new("gpu.output.read");
    // NAMES[entity-resolution]: the names the person is shown, for the vocabulary.
    pub const RESOLVE_READ: Name = Name::new("resolve.read");
    /// The core's kind of a person's row: every row of this pack goes with its erase.
    pub const PERSON: Name = Name::new("people.person");
}

/// Its Setting keys. Each is read by code.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Bool at a person, OFF: nothing of the person's speech is kept until they turn it on.
    pub const RETAIN_AUDIO: Name = Name::new("asr.retain_audio");
    /// The base model's name, as the runtime knows it. Empty by default: the vault names its base.
    pub const BASE: Name = Name::new("asr.base");
    /// Labelled minutes a person's training split must hold before the job orders a run for them (30). Their own call
    /// (`asr.tune`) is never held to it.
    pub const TUNE_MIN_MINUTES: Name = Name::new("asr.tune.min_minutes");
    /// The adapter's rank handed to the trainer; absent: the trainer's own default.
    pub const TUNE_RANK: Name = Name::new("asr.tune.rank");
    /// The pinned trainer workload at `gpu-jobs` (its id in hex); empty: no run can be placed.
    pub const TUNE_WORKLOAD: Name = Name::new("asr.tune.workload");
    /// The hotwords' score in thousandths, a Map with the entries `stock` and `tuned`; a missing entry: the
    /// runtime's own default. The score that is sent follows the model in force.
    pub const HOTWORDS_SCORE: Name = Name::new("asr.hotwords.score");
    /// Bool, off: a candidate that beats the one in force is promoted by the person, not by the settle job.
    pub const PROMOTE_AUTO: Name = Name::new("asr.promote.auto");
    /// RISKY, off: a teacher model at a route that is not attested local may label clips.
    pub const TEACHER_OUTSIDE: Name = Name::new("asr.teacher.outside");
    /// RISKY: the pack that fills `asr.runtime` until a host does (need ASR-N1). Empty: none; the offer is not ready.
    pub const RUNTIME_FILLED_BY: Name = Name::new("asr.runtime.filled_by");
    /// The role the teacher's `model.transcribe` is bound to (`asr_teacher`).
    pub const TEACHER_ROLE: Name = Name::new("asr.teacher.role");
    /// The cadences of the three jobs (default one hour each).
    pub const LABEL_OWED_EVERY: Name = Name::new("asr.label.owed.every");
    pub const TUNE_DUE_EVERY: Name = Name::new("asr.tune.due.every");
    pub const RUN_SETTLE_EVERY: Name = Name::new("asr.run.settle.every");
}

/// The one effect its writes reach: rows of its own tables. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("asr.rows");

/// The words a refusal or an answer of this pack can end in. No word, and no text of a refusal, carries a clip, a
/// label or a vocabulary line.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("asr.input_unreadable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("asr.no_such_entry");
    /// `asr.retain_audio` is off for the person: nothing of their speech is kept.
    pub const AUDIO_NOT_RETAINED: Name = Name::new("asr.audio_not_retained");
    /// No clip, adapter or run of that id stands for the caller inside the act's place.
    pub const NO_SUCH_CLIP: Name = Name::new("asr.no_such_clip");
    pub const NO_SUCH_ADAPTER: Name = Name::new("asr.no_such_adapter");
    pub const NO_SUCH_RUN: Name = Name::new("asr.no_such_run");
    /// A clip is empty, longer than the pack keeps, or its tag or media type is malformed.
    pub const BAD_CLIP: Name = Name::new("asr.bad_clip");
    /// The candidate is not better on the held-out clips: the answer names the number.
    pub const NOT_BETTER: Name = Name::new("asr.not_better");
    /// The adapter is not a candidate (promote), or no earlier version stands (back).
    pub const NOT_A_CANDIDATE: Name = Name::new("asr.not_a_candidate");
    pub const NO_EARLIER_VERSION: Name = Name::new("asr.no_earlier_version");
    /// `asr.base`, `asr.tune.workload` or `asr.runtime.filled_by` names nothing: the key that would let it through.
    pub const NO_BASE: Name = Name::new("asr.no_base");
    pub const NO_WORKLOAD: Name = Name::new("asr.no_workload");
    pub const NO_RUNTIME: Name = Name::new("asr.no_runtime");
    /// The slot was asked for another kind than `Transcribe`, or with no audio.
    pub const NOT_TRANSCRIBE: Name = Name::new("asr.not_transcribe");
    /// A run's order is open: it waits (for a GPU of the vault), and its blockers are in the answer; a run asked
    /// while one of the person's is open is refused with it, and no order is placed.
    pub const RUN_WAITS: Name = Name::new("asr.run_waits");
    /// A run is asked while the person's training clips hold no speech they corrected or confirmed: there is nothing
    /// to train on, and no order is placed.
    pub const TOO_FEW_MINUTES: Name = Name::new("asr.too_few_minutes");
    /// No local teacher: the clips wait unlabelled (`asr.teacher.outside` would let an outside one label).
    pub const NO_LOCAL_TEACHER: Name = Name::new("asr.no_local_teacher");
    /// A Setting's value is outside what the pack can read.
    pub const SETTING_UNREADABLE: Name = Name::new("asr.setting_unreadable");
    /// The act is no person's (a pack's own act or a machine's): a person's verb needs a person.
    pub const NOT_A_PERSON: Name = Name::new("asr.not_a_person");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, AUDIO_NOT_RETAINED, NO_SUCH_CLIP, NO_SUCH_ADAPTER, NO_SUCH_RUN, BAD_CLIP,
        NOT_BETTER, NOT_A_CANDIDATE, NO_EARLIER_VERSION, NO_BASE, NO_WORKLOAD, NO_RUNTIME, NOT_TRANSCRIBE, RUN_WAITS,
        TOO_FEW_MINUTES, NO_LOCAL_TEACHER, SETTING_UNREADABLE, NOT_A_PERSON,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AsrBody {
    AsrBody::new()
}

/// Walks the forms of the pack's verbs and runtime port for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
