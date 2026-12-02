//! The declaration on its own: it is the pack's only item.

use super::*;

#[test]
fn the_declaration_has_no_body_reaches_no_effect_and_declares_its_files_only() {
    let d = declaration();
    assert_eq!(d.body, BodyForm::None);
    assert!(d.verbs.is_empty() && d.kinds.is_empty() && d.keys.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
    assert!(d.effects.is_empty() && d.requests == Default::default() && d.risky_asked.is_empty(), "it reaches no effect and sends nothing");
    assert!(d.ports_offered.is_empty() && d.ports_filled.is_empty() && d.hears.is_empty() && d.work.is_empty());
    assert!(d.grant_asked.powers.is_empty(), "an install asks no power");
    let paths: Vec<&str> = d.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, FILES.iter().map(|(p, _)| *p).collect::<Vec<_>>());
    assert_eq!(declaration().content_hash(), d.content_hash(), "its pin is stable");
}
