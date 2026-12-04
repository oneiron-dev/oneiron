//! The declaration's own checks: it validates with no body, its pin is stable, and every name sits under the pack's.

use crate::{PACK, declaration, kinds};
use core_pack_api::BodyForm;

#[test]
fn the_declaration_validates_with_no_body_and_its_pin_is_stable() {
    let d = declaration();
    assert_eq!(core_pack::validate(&d), Ok(()));
    assert_eq!(d.content_hash(), declaration().content_hash());
    assert_eq!((d.name.clone(), d.body), (PACK, BodyForm::None));
    assert!(d.verbs.is_empty() && d.jobs.is_empty() && d.hooks.is_empty() && d.requests.shapes.is_empty(), "nothing runs it");
    assert_eq!(d.kinds.iter().map(|k| k.name.clone()).collect::<Vec<_>>(), vec![kinds::PROFILE]);
    assert_eq!(d.keys.len(), 6);
    assert!(d.keys.iter().all(|k| k.name.as_str().starts_with("care.") && k.set_by.is_normal()), "six keys of its own, none risky");
}
