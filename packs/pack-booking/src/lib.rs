//! Booking: on what terms someone outside may take a host's time. The pure rules, ported ahead of the declaration;
//! `PORTED.md` says which old file each module stands for.

pub mod abuse_rules;
pub mod civil_time;
pub mod constraint;
pub mod deposit_terms;
pub mod event_type;
pub mod refusal;
pub mod solver;
pub mod solver_stages;
pub mod span;
