//! The **experiment** pack (`experiment-loop`): the one improver of the engine. So far, the pure rules ported from
//! the old code ahead of the pack's first build; `PORTED.md` beside `Cargo.toml` lists them.

pub mod blind_pairs;
pub mod campaign_dominance;
pub mod campaign_verdict;
pub mod goal_vector;
pub mod honesty_audit;
pub mod judge_statistics;
pub mod lineage_walks;
pub mod live_give_up;
pub mod online_axis;
pub mod output_archive;
pub mod paired_estimate;
pub mod parent_selection;
pub mod speech_scoring;
pub mod sufficiency_card;
pub mod tradeoff_steps;
pub mod writer_brief;
