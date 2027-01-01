//! Ranking contracts through the Gate.

mod a_leg_by_fields_and_a_find_by_its_span;
mod a_plan_is_asked;
mod a_plan_is_saved_and_chosen;
mod any_read_is_a_leg;
mod blocks;
mod calibration;
mod gate;
mod inside;
mod legacy;
#[path = "../../../test_memory.rs"]
mod memory;
mod operators;
mod passages;
mod plans;
mod prewarm;
mod program_synth_v4;
mod reads;
mod replaced;
mod scoped_lexical;
mod set_up;
mod stats;
mod stretches;
mod telemetry;
mod two_plans_one_verdict;
mod vectors;
mod walk;
mod writers;
