//! The **discovery** pack (`discovery`): how an owner states what he assumes about a business, tests it with
//! evidence and comes to a call: fit, pivot or kill. A pack with no body: two kinds of claim, five skills and one
//! agent definition. No verb, no job, no hook today; the standing watch over a market waits for a job that calls
//! another pack's verb (need G22) and is kept ready in [`watch_job`].
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{VERSION, declaration, watch_job};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("discovery");

/// Its two kinds of row, both Claims of Memory's (table `memory.claim`) whose subject is the project's entity.
///
/// HOW A CLAIM OF EACH KIND IS WRITTEN (`NewClaim`'s own fields; the pack adds no form of its own):
/// - `discovery.assumption`: `predicate` is one of [`predicates::assumption`] (its state), `value` the statement in
///   one sentence, `stake` how much rests on it (`Critical` or `Ordinary`), `written_from` the evidence rows. A change
///   of state is a newer claim beside the old one, superseding it.
/// - `discovery.call`: `predicate` is one of [`predicates::call`] (fit, pivot or kill), `value` the reason in one
///   line, `written_from` the `discovery.assumption` claims it rests on. Who made the call is the claim's proved
///   writer (its receipt), never a field.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A business assumption of a project, with its state and its evidence as sources.
    pub const ASSUMPTION: Name = Name::new("discovery.assumption");
    /// A person's call on a project: fit, pivot or kill, resting on its assumptions.
    // CHOICE[DISC-1]: the call is a person's claim; the pack proposes (skill `prepare-the-call`) and writes none.
    pub const CALL: Name = Name::new("discovery.call");
}

/// The predicates a claim of each kind carries: the assumption's state, the call's verdict.
pub mod predicates {
    /// The three states of an assumption.
    pub mod assumption {
        use core_pack_api::base::register::Name;
        pub const UNTESTED: Name = Name::new("discovery.assumption.untested");
        // NEED[CORE-WRITES-PACK-ROWS]: SUPPORTED, REFUTED and ALL are used by the first test that writes a graded assumption.
        pub const SUPPORTED: Name = Name::new("discovery.assumption.supported");
        pub const REFUTED: Name = Name::new("discovery.assumption.refuted");
        pub const ALL: [Name; 3] = [UNTESTED, SUPPORTED, REFUTED];
    }
    /// The three calls.
    // NEED[CORE-WRITES-PACK-ROWS]: used by the first test that writes a person's call (the gate's sentence 4).
    pub mod call {
        use core_pack_api::base::register::Name;
        pub const FIT: Name = Name::new("discovery.call.fit");
        pub const PIVOT: Name = Name::new("discovery.call.pivot");
        pub const KILL: Name = Name::new("discovery.call.kill");
        pub const ALL: [Name; 3] = [FIT, PIVOT, KILL];
    }
}

/// The six files, by their paths inside the pack's folder: five skills in the form of `skills`
/// (`skills/<name>/SKILL.md`) and one agent definition (`agents/<name>/AGENT.md`).
pub mod files {
    pub const MAP_THE_ASSUMPTIONS: &str = "skills/map-the-assumptions/SKILL.md";
    pub const GRADE_THE_EVIDENCE: &str = "skills/grade-the-evidence/SKILL.md";
    // CHOICE[DISC-2]: an experiment is a task with a pass line, handed to an experiment loop only where it has cases a
    // program can run; the skill says so, and the pack writes no task itself.
    pub const DESIGN_A_TEST: &str = "skills/design-a-test/SKILL.md";
    pub const PREPARE_THE_CALL: &str = "skills/prepare-the-call/SKILL.md";
    pub const MARKET_WATCH: &str = "skills/market-watch/SKILL.md";
    pub const MARKET_WATCHER: &str = "agents/market-watcher/AGENT.md";

    /// Every file with its bytes, in the order the declaration pins them.
    pub const ALL: [(&str, &[u8]); 6] = [
        (MAP_THE_ASSUMPTIONS, include_bytes!("../skills/map-the-assumptions/SKILL.md")),
        (GRADE_THE_EVIDENCE, include_bytes!("../skills/grade-the-evidence/SKILL.md")),
        (DESIGN_A_TEST, include_bytes!("../skills/design-a-test/SKILL.md")),
        (PREPARE_THE_CALL, include_bytes!("../skills/prepare-the-call/SKILL.md")),
        (MARKET_WATCH, include_bytes!("../skills/market-watch/SKILL.md")),
        (MARKET_WATCHER, include_bytes!("../agents/market-watcher/AGENT.md")),
    ];
}

/// The standing watch over a market (not declared today: need G22).
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed by a person, once for each market, with the cadence given at the arming.
    // CHOICE[DISC-3]: the watch's cadence is set at the arming, not by a key.
    pub const WATCH: Name = Name::new("discovery.watch");
    /// The verb it calls when due: `agent-dispatch`'s wake (`WakeArgs` in, `Woken` out), under the armer's power.
    // NAMES[agent-dispatch]: `dispatch.wake`, as its published names give it.
    // NEED[G22]: used by the watch's declaration the day a job can name the verb it calls and run for its armer.
    pub const CALLS: Name = Name::new("dispatch.wake");
    /// The skill the woken agent runs.
    // NEED[G22]: handed to the woken agent by the watch's call, the day the watch is declared.
    pub const SKILL: &str = "market-watch";
}
