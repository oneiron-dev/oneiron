//! The declarations and the pure parts, on their own.

use crate::{Wire, declaration, declarations};

#[test]
fn every_wire_declares_a_valid_pinned_pack_under_its_own_name() {
    for d in declarations() {
        let wire = Wire::of_pack(&d.name).expect("a wire's pack");
        assert_eq!(d.pin(), declaration(wire).pin(), "the pin of {} is stable", d.name);
        for verb in &d.verbs {
            assert!(verb.name.is_under(&d.name), "{} sits under {}", verb.name, d.name);
        }
    }
}
