//! Booking: on what terms someone outside may take a host's time. The pure rules, ported ahead of the declaration;
//! `PORTED.md` says which old file each module stands for.

pub mod abuse_rules;
pub mod civil_time;
pub mod constraint;
pub mod constraint_front;
pub mod conversion_view;
pub mod deposit_moves;
pub mod deposit_terms;
pub mod emergency_proposals;
pub mod event_type;
pub mod hangout_proposal;
pub mod hold_expiry;
pub mod personal_link;
pub mod refusal;
pub mod reminder_plan;
pub mod solver;
pub mod solver_stages;
pub mod slot_occurrence;
pub mod snippet_links;
pub mod span;
