//! The declaration and the pure parts.

use crate::forms::ToolClass;
use crate::tools::Tool;

#[test]
fn the_declaration_validates_and_its_pin_is_stable() {
    let d = crate::declaration();
    assert_eq!(d.pin(), crate::declaration().pin());
    assert_eq!(d.verbs.len(), 3);
    assert!(d.kinds.is_empty() && d.jobs.is_empty() && d.hooks.is_empty());
}

#[test]
fn thirteen_tools_nine_read_and_four_write() {
    assert_eq!(Tool::ALL.len(), 13);
    assert_eq!(Tool::ALL.iter().filter(|tool| tool.class() == ToolClass::Read).count(), 9);
}
