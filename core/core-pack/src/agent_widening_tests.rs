use crate::widening;
use core_base::register::Name;
use core_pack_api::{AgentBrought, Declaration, GrantAsked, Version};

fn scout(name: &'static str, definition: &str) -> AgentBrought {
    let name = Name::new(name);
    let powers = [Name::new("read")].into_iter().collect();
    AgentBrought {
        label: name.to_string(),
        name,
        definition: definition.to_string(),
        grant: GrantAsked { powers },
    }
}

// Guards PK-6: a changed agent definition must widen an upgrade even at the same powers.
#[test]
fn a_changed_agent_with_no_wider_powers_still_widens_an_upgrade() {
    let mut old = Declaration::new(Name::new("scouts"), Version::new(0, 1, 0));
    old.agents = vec![scout("scouts.reader", "Reads."), scout("scouts.writer", "Writes.")];
    let mut next = old.clone();
    next.version.minor += 1;
    next.agents[1].definition = "Writes and files.".into();
    let wider = widening(&old, &next);
    assert_eq!(wider.agents, [Name::new("scouts.writer")].into_iter().collect());
    assert!(!wider.is_empty());

    next.agents.truncate(1);
    old.agents.truncate(1);
    old.agents[0].grant.powers.insert(Name::new("work"));
    assert!(widening(&old, &next).is_empty());
    next.agents.clear();
    assert!(widening(&old, &next).is_empty());
}
