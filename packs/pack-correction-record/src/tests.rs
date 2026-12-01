//! The declaration and the pure parts on their own.

use crate::{declaration, keys, kinds, verbs};
use core_pack_api::decls::setting::Value;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    assert!(d.kinds.iter().any(|k| k.name == kinds::RECORD));
    for verb in [verbs::CAPTURE, verbs::VOID, verbs::READ, verbs::LIST, verbs::TALLY, verbs::PAIRS, verbs::STREAK] {
        assert!(d.verbs.iter().any(|v| v.name == verb), "{verb} is declared");
    }
    let key = |name| d.keys.iter().find(|k| k.name == name).expect("declared");
    assert_eq!(key(keys::MEASURE_MOVED).default, Value::Int(200));
    assert_eq!(key(keys::PAIRS_LEAVE_OUT_WITHHELD).default, Value::Bool(true));
}
