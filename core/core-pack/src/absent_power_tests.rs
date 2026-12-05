//! DISP-N5's consequence (the lead's answer of 3 Dec): an offerer asks the powers of its fillers' inner calls, and a
//! power asked for a verb of a pack NOT in the build waits for that pack, as a hook on an absent pack's verb does
//! (card T15); it never stops the build, the install or the vault's opening. A misspelt verb of a pack that IS in the
//! build still stops it.

use crate::tests::{core, notes};
use crate::{NameTable, check_install, put_together, words};
use core_base::register::Name;
use core_pack_api::{Declaration, Version};

fn asking(power: &'static str) -> Declaration {
    let mut d = notes();
    d.grant_asked.powers.insert(Name::new(power));
    d
}

#[test]
fn a_power_of_a_verb_of_a_pack_not_in_the_build_waits_and_refuses_nothing() {
    let dispatch = asking("tools.module.run");
    let tables = put_together(&core(), &[dispatch.clone()]).expect("a power of a pack that is not here does not stop the build");
    assert_eq!(tables.waiting.iter().map(|u| (u.table, u.name.clone())).collect::<Vec<_>>(), vec![(NameTable::Power, Name::new("tools.module.run"))]);
    let in_force = put_together(&core(), &[]).expect("the core alone");
    let waits = check_install(&in_force, &dispatch).expect("an install is not refused for a pack that is not here");
    assert_eq!(waits.iter().map(|u| u.name.clone()).collect::<Vec<_>>(), vec![Name::new("tools.module.run")]);
    // Once a pack named `tools` is in the build, a verb it does not declare stops the build: the name is misspelt.
    let tools = Declaration::new(Name::new("tools"), Version::new(1, 0, 0));
    let refused = put_together(&core(), &[dispatch, tools]).expect_err("a verb its pack does not declare");
    assert_eq!(refused.word, words::UNKNOWN_REFERENCE, "{refused}");
}
