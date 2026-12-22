//! Item 8 of "What a bare node can do": "Read, list and change every Setting. Keep what is due,
//! fire it once on one machine."

use super::bench::*;
use crate::Gate;
use crate::core_body::part_a::setting::{Nothing, ValueInForce};

fn list(gate: &mut Gate, name: &str) -> Vec<ValueInForce> {
    let me = owner(gate);
    done_as(call(gate, me, name, "setting.list", &Nothing, vault_place(), at(6_000)))
}
