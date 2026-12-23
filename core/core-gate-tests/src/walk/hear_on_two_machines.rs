//! Need G2 on two machines of one vault, walked through the entries: the machine that is the home runs the entry
//! that hears, the other does not, and when the home moves and the first machine is removed the other goes on
//! from what was told. The packs and their bodies are those of `tick::hear_tests`; the two machines are the
//! walk's own bench (a second machine that holds the vault, paired through the Gate's entries).

use super::bench::*;
use crate::tick::TickBudget;
use crate::Gate;
use core_base::register::Name;

fn ticks(gate: &mut Gate, from: u64) {
    for n in 0..3 {
        gate.tick(at(from + n * 10), TickBudget::default());
    }
}

fn memo(origin: &str) -> crate::core_body::part_a::memory::PutRecordInput {
    crate::core_body::part_a::memory::PutRecordInput {
        kind: Name::new("desk.memo"),
        text: format!("the memo {origin}"),
        fields: Default::default(),
        source: core_rows::memory::Source::UserStated,
        level: core_rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    }
}
