//! The declaration and the pure parts on their own.

use crate::{declaration, keys, kinds, verbs, words};

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = declaration();
    core_pack::validate(&d).expect("the declaration validates");
    assert_eq!(d.pin(), declaration().pin());
    assert_eq!(d.kinds.len(), 3);
    assert!(d.kinds.iter().any(|k| k.name == kinds::FORK));
    assert_eq!(d.verbs.len(), 11);
    assert!(d.keys.iter().any(|k| k.name == keys::DIFF_WAIT));
    assert!(d.verbs.iter().any(|v| v.name == verbs::ACCEPT));
    assert!(d.words.error_words.contains(&words::BASE_MOVED));
}
