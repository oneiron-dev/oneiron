//! The role presets the tables carry (`Tables::role_presets`): what joins the role table in force for the packs
//! that went into a build.

use super::*;

/// The door of a role preset is a POWER's door: a call is judged on its verb's power, not its name. A verb that
/// reaches a guarded effect and declares the power of an unguarded sibling keeps that power out of the role's row,
/// or the preset would hand the role the guarded verb.
#[test]
fn a_role_preset_joins_a_power_and_none_that_a_guarded_verb_of_the_pack_declares() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[0].power = n("mail.message.list");
    let member = |d: &Declaration| put_together(&core(), &[d.clone()]).expect("a build").role_presets.get(&n("member")).cloned().unwrap_or_default();
    assert_eq!(member(&d), [n("mail.message.list")].into(), "no guarded effect: the power joins, with both verbs under it");
    d.effects[0].guarded = true;
    assert!(member(&d).is_empty(), "the guarded send is under the power the preset names: {:?}", member(&d));
}
