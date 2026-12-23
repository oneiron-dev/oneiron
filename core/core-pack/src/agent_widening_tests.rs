//! The pack tap at an upgrade: an agent that is new, has another definition (another digest) or a wider Grant widens
//! the upgrade, so it asks again (PK-6); an upgrade that changes none of them asks nothing for its agents.

use crate::widening;
use core_base::register::Name;
use core_pack_api::{AgentBrought, Declaration, GrantAsked, Version};

fn agent(name: &'static str, definition: &str, powers: &[&'static str]) -> AgentBrought {
    AgentBrought { name: Name::new(name), label: name.to_string(), definition: definition.to_string(), grant: GrantAsked { powers: powers.iter().map(|p| Name::new(p)).collect() } }
}

fn version(minor: u32, agents: Vec<AgentBrought>) -> Declaration {
    let mut d = Declaration::new(Name::new("scouts"), Version::new(0, minor, 0));
    d.agents = agents;
    d
}

// Guards PK-6: a changed agent definition must widen an upgrade even at the same powers.
#[test]
fn a_changed_agent_with_no_wider_powers_still_widens_an_upgrade() {
    let old = version(1, vec![agent("scouts.reader", "Reads.", &["read"]), agent("scouts.writer", "Writes.", &["read"])]);
    let new = version(2, vec![agent("scouts.reader", "Reads.", &["read"]), agent("scouts.writer", "Writes and files.", &["read"])]);
    let wider = widening(&old, &new);
    let names: Vec<&str> = wider.agents.iter().map(|n| n.as_str()).collect();
    assert_eq!(names, vec!["scouts.writer"], "the changed agent; not the unchanged reader");
    assert!(!wider.is_empty(), "an upgrade that brings a changed agent asks again");
}

#[test]
fn an_upgrade_that_keeps_or_narrows_its_agents_asks_nothing_for_them() {
    let old = version(1, vec![agent("scouts.reader", "Reads.", &["read", "work"])]);
    let same = version(2, vec![agent("scouts.reader", "Reads.", &["read"])]);
    assert!(widening(&old, &same).is_empty(), "the same definition with fewer powers asks nothing");
    let dropped = version(2, Vec::new());
    assert!(widening(&old, &dropped).is_empty(), "an agent no longer brought asks nothing");
}
