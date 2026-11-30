//! The port between machines against old chunks' rule (RP1).

use crate::path::{MemoryPort, Port};
use core_machine::MachineId;

/// RP1 (old FIX 8860, 8183, 145): an exchange of any count and any total size goes whole and in
/// order across sends; the port refuses none of it for its size or its count.
#[test]
fn an_exchange_of_any_count_and_size_goes_whole_and_in_order() {
    let mut port = MemoryPort::new();
    let (a, b) = (MachineId::of(&[b"a"]), MachineId::of(&[b"b"]));
    let mut units: Vec<Vec<u8>> = (0..20_000u32).map(|i| i.to_le_bytes().to_vec()).collect();
    units.push(vec![7; 4 << 20]);
    port.send(a, b, units[..10_000].to_vec()).expect("a first part");
    port.send(a, b, units[10_000..].to_vec()).expect("the rest, one large unit among it");
    let got: Vec<Vec<u8>> = port.take(b).into_iter().map(|(from, u)| {
        assert_eq!(from, a);
        u
    }).collect();
    assert_eq!(got, units);
}
