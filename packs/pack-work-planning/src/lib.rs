//! The **work-planning** pack (`plan`): the plan of a piece of work before it starts. This first part holds the
//! pure rules ported from the old engine; `PORTED.md` beside `Cargo.toml` lists them.

pub mod forecast;
pub mod learned_rates;
pub mod pattern_binding;
pub mod payoff;
pub mod planner;
pub mod spawn_need;
pub mod spend;
pub mod stack;
pub mod team_observations;
pub mod team_shape;
pub mod width_outcomes;
