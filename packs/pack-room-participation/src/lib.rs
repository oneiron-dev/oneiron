//! The room pack (`room`): who answers in a room. This build holds the pure rules ported from the old engine; the
//! declaration and the body come with the pack's first build (PORTED.md lists what each module stands for).

pub mod claim_settle;
pub mod host_walk;
pub mod posture;
pub mod speech_grounds;
pub mod thread_liveness;
pub mod turns_awaiting_answer;
pub mod wake_rule;
