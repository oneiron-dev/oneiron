//! The **sandbox** pack (`pack-sandbox-runner`): behind which fence a piece of code runs. Since the core's runner
//! join (J1) the Gate serves the runner port itself; this pack gives the port ONE interpreter, [`InProgram`], that a
//! host hands in under `core_pack_api::runner::FENCE_IN_PROGRAM` and that FAILS CLOSED in this build (its load
//! refuses every guest, `words::FENCE_NOT_ADMITTED_HERE`, until the core hands it the START's origin and the Owner's
//! keys: SBX-N2, SBX-N3), the guest format it runs ([`forms::GuestProgram`]), and a read verb, [`verbs::FENCES`], that answers which fence a guest of each origin
//! gets here under this pack's Settings. It starts no guest, no process, no thread and no clock: no verb of it runs
//! a guest beside the Gate's runner.
//!
//! The pure modules below (`container_run` to `step_output`) are the rules of the old fences ported ahead
//! (`PORTED.md`); the two strong fences they serve wait for the host's process join (J5).
//!
//! A host adds it with [`declaration`] and [`body`]. Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod forms;
pub mod interpreter;

pub mod container_run;
pub mod edit_lowering;
pub mod fence_choice;
pub mod guest_frame;
pub mod guest_path;
pub mod interpreter_pin;
pub mod microvm_launch;
pub mod overlay_entries;
pub mod proposal_receiver;
pub mod proposed_change;
pub mod step_output;

#[cfg(test)]
mod tests;

pub use body::{SandboxBody, body};
pub use declaration::{VERSION, declaration};
pub use interpreter::InProgram;

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("sandbox");

/// Its one verb. The power of it is its own name, held by every member (the brief's `sandbox.read`).
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Which fences this machine has, whether each is proved, and the fence a guest of the asked origin gets here
    /// under the four keys below (or the refusal it gets): the in-program fence, or `fences::NONE` under the Owner's
    /// `none`. A read: it starts nothing and writes nothing. It is the Settings' judgement only: the in-program fence
    /// of this build admits no guest (`words::FENCE_NOT_ADMITTED_HERE`, SBX-N2). Input `forms::FencesAsked`, output
    /// `forms::FencesAnswer`.
    pub const FENCES: Name = Name::new("sandbox.fences");
}

/// The kinds this pack would write. NOT DECLARED in this build: no code of this pack can write a manifest, because
/// the Gate's runner tells this pack of no START (NEED SBX-N1 in `CORE-CHANGE-REQUESTS.md`). The name and its form
/// (`forms::Manifest`) are published so that callers build against them.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One guest run: the fence that really ran and whether it was proved, the budget, the network, the guest's hash,
    /// its labels. Read by the readers of the caller's run; erased with it.
    pub const MANIFEST: Name = Name::new("sandbox.manifest");
}

/// Its Settings. The RISKY ones are changed only by the Owner or under a Grant of his that names them.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// RISKY. The weakest fence foreign code may get, by name, strictest first: `microvm`, `microvm_else_container`
    /// (the default), `in_program`, `none`. A value that does not read counts as `microvm`. The last two run foreign
    /// code where it can reach the engine's files and memory (the taint line).
    pub const FOREIGN_FENCE: Name = Name::new("sandbox.foreign.fence");
    /// RISKY. The network of foreign code, strictest first: `none`, `relay` (the default), `direct`. A value that
    /// does not read counts as `none`. Own code has no network import.
    pub const NETWORK: Name = Name::new("sandbox.network");
    /// RISKY. Off (the default, the strictest): a guest on a fence that is not proved is lent no payment key.
    pub const UNPROVEN_FENCE_PAYMENT_KEYS: Name = Name::new("sandbox.unproven_fence.payment_keys");
    /// NORMAL. `refuse` (the strictest) or `run_labelled` (the default): a guest on a fence that is not proved is
    /// refused, or runs with the label `fence_unproven`. A value that does not read counts as `refuse`.
    pub const UNPROVEN_FENCE: Name = Name::new("sandbox.unproven_fence");
    /// NORMAL. Off by default (`false`): on an unfenced macOS run, when turned on, starts the guest disclaimed so
    /// macOS asks for permissions in the program's own name, grants given to the Engine do not reach the program,
    /// and responsible-process tracking is added beside the public tracker.
    pub const UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY: Name =
        Name::new("sandbox.unproven_fence.disclaim_responsibility");
    pub const WORKSPACE_PLACEMENT: Name =
        Name::new("sandbox.workspace.placement");
    pub const WORKSPACE_LAY_MODE: Name =
        Name::new("sandbox.workspace.lay_mode");
    pub const WORKSPACE_HEADROOM_MIN_BYTES: Name =
        Name::new("sandbox.workspace.headroom_min_bytes");
    pub const WORKSPACE_RESCUE_RESERVE_BYTES: Name =
        Name::new("sandbox.workspace.rescue_reserve_bytes");
    pub const WORKSPACE_ALLOW_DEGRADED_PLACEMENT: Name =
        Name::new("sandbox.workspace.allow_degraded_placement");
    pub const WORKSPACE_EVICT_ON_FAILED_RESCUE: Name =
        Name::new("sandbox.workspace.evict_on_failed_rescue");
    /// In declaration order.
    pub const ALL: [Name; 11] = [
        FOREIGN_FENCE,
        NETWORK,
        UNPROVEN_FENCE_PAYMENT_KEYS,
        UNPROVEN_FENCE,
        UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY,
        WORKSPACE_PLACEMENT,
        WORKSPACE_LAY_MODE,
        WORKSPACE_HEADROOM_MIN_BYTES,
        WORKSPACE_RESCUE_RESERVE_BYTES,
        WORKSPACE_ALLOW_DEGRADED_PLACEMENT,
        WORKSPACE_EVICT_ON_FAILED_RESCUE,
    ];
}

/// The values of the keys, by name.
pub mod values {
    pub const SPLIT_BUILD_VOLUME: &str = "split_build_volume";
    pub const VAULT_BESIDE_STORE: &str = "vault_beside_store";
    pub const REFLINK_ELSE_DELTA: &str = "reflink_else_delta";
    pub const OVERLAY: &str = "overlay";
    pub const STREAM_COPY: &str = "stream_copy";
    pub const MICROVM: &str = "microvm";
    pub const MICROVM_ELSE_CONTAINER: &str = "microvm_else_container";
    pub const IN_PROGRAM: &str = "in_program";
    pub const NONE: &str = "none";
    pub const RELAY: &str = "relay";
    pub const DIRECT: &str = "direct";
    pub const REFUSE: &str = "refuse";
    pub const RUN_LABELLED: &str = "run_labelled";
}

/// The labels a run carries (in `forms::FenceFor::Runs` and the manifest).
pub mod labels {
    use core_pack_api::base::register::Name;
    /// The fence the guest runs behind is not proved (`sandbox.unproven_fence` is `run_labelled`).
    pub const FENCE_UNPROVEN: Name = Name::new("sandbox.fence_unproven");
    /// Foreign code runs where it can reach the engine's files and memory (`sandbox.foreign.fence` lowered by the
    /// Owner to `in_program` or `none`).
    pub const FOREIGN_CODE_REACHES_THE_ENGINE: Name = Name::new("sandbox.foreign_code_reaches_the_engine");
}

/// The words of its refusals, and the words a guest of [`InProgram`] ends with (`GuestStep::Trapped`, or the load's
/// refusal, which the Gate's runner hands the caller as `RunnerStep::Trapped`).
pub mod words {
    use core_pack_api::base::register::Name;
    /// No fence the Setting `sandbox.foreign.fence` allows can start on this machine.
    pub const NO_FENCE_HERE: Name = Name::new("sandbox.no_fence_here");
    /// The fence is not proved and `sandbox.unproven_fence` is `refuse`.
    pub const UNPROVEN_FENCE_REFUSED: Name = Name::new("sandbox.unproven_fence_refused");
    /// The verb's arguments do not read as its input form.
    pub const INPUT_UNREADABLE: Name = Name::new("sandbox.input_unreadable");
    /// The pack has no verb, job or hook of that name.
    pub const NO_SUCH_ENTRY: Name = Name::new("sandbox.no_such_entry");
    /// The words of the body's refusals.
    pub const ERROR_ALL: &[Name] = &[NO_FENCE_HERE, UNPROVEN_FENCE_REFUSED, INPUT_UNREADABLE, NO_SUCH_ENTRY];

    /// Load: the code is no guest program of this interpreter (not the form, another format version, a byte after
    /// the form, or past the program's bound).
    pub const GUEST_UNKNOWN: Name = Name::new("sandbox.guest_unknown");
    /// Load: an op asks an import the program's own table does not name (the link step: only the imports a guest
    /// names are linked). The START's own list is the Gate's to judge (`gate.runner_import_not_named`).
    pub const IMPORT_NOT_ALLOWED: Name = Name::new("sandbox.import_not_allowed");
    /// Step: the guest was handed an answer it did not wait on, or none when it waited on one.
    pub const ANSWER_NOT_ASKED: Name = Name::new("sandbox.answer_not_asked");
    /// Step: an op took a value from an empty stack.
    pub const STACK_EMPTY: Name = Name::new("sandbox.stack_empty");
    /// Step: the guest would hold more bytes than its memory budget.
    pub const MEMORY_BUDGET_SPENT: Name = Name::new("sandbox.memory_budget_spent");
    /// Step: an import's arguments or the output are past the frame's bound.
    pub const FRAME_TOO_LARGE: Name = Name::new("sandbox.frame_too_large");
    /// Step: the program ran out of ops with no `Done`.
    pub const ENDED_WITHOUT_OUTPUT: Name = Name::new("sandbox.ended_without_output");
    /// Load: the fuel of the first step does not cover the load (one unit per op and per KiB of code).
    pub const FUEL_SPENT_AT_LOAD: Name = Name::new("sandbox.fuel_spent_at_load");
    /// Step: an op ran after the guest ended (the runner stepped a guest that was done or trapped).
    pub const GUEST_ENDED: Name = Name::new("sandbox.guest_ended");
    /// Load: EVERY guest, in this build. The fence inside the program runs in the engine's own process, and the
    /// rules that must refuse foreign code there (`sandbox.foreign.fence`, `sandbox.unproven_fence`, the payment
    /// key) are not handed to it: a START carries no origin and the load no Setting (needs SBX-N2, SBX-N3). Until
    /// the core hands them in, no guest runs here at all: it fails closed.
    pub const FENCE_NOT_ADMITTED_HERE: Name = Name::new("sandbox.fence_not_admitted_here");
}

/// The fences a guest can be answered with, by the runner's name (`RunnerStart::fence`).
pub mod fences {
    use core_pack_api::base::register::Name;
    /// No fence: the host's own check runs the code (the old merge queue's check on the host). Only the Owner's
    /// `sandbox.foreign.fence = none` gives it; nothing in this pack starts it.
    pub const NONE: Name = Name::new("sandbox.fence.none");
}

/// The text for models (`PACK.md`).
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// Every form of the pack's verbs, for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
