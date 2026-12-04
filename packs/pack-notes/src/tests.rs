//! The declaration, and the pure parts that have no module of their own.

use crate::declaration;

#[test]
fn the_declaration_pins_the_same_twice_and_every_undo_names_a_declared_verb() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    for verb in &d.verbs {
        if let core_pack_api::Access::Write { undo, .. } = &verb.access {
            if let Some(by) = undo.verb() {
                assert!(d.verbs.iter().any(|v| &v.name == by), "{} names the undo {by}, which is no verb of the pack", verb.name);
            }
        }
    }
}
