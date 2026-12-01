//! The role presets the tables carry (`Tables::role_presets`): what joins the role table in force for the packs
//! that went into a build.

use super::*;

/// The door of a role preset at the build: a preset joins a verb of the pack's own, and never one that reaches a
/// guarded effect, which stays a power held by a Grant. The same declaration with the effect not guarded joins
/// both, so the guard is what keeps the send out.
#[test]
fn a_role_preset_joins_a_verb_of_the_packs_own_and_never_one_that_reaches_a_guarded_effect() {
    let mut d = mail(Version::new(1, 0, 0));
    d.words.role_presets[0].powers.push(n("mail.message.send"));
    let member = |d: &Declaration| put_together(&core(), &[d.clone()]).expect("a build").role_presets.get(&n("member")).cloned().unwrap_or_default();
    assert_eq!(member(&d), [n("mail.message.list"), n("mail.message.send")].into(), "no guarded effect: both join");
    d.effects[0].guarded = true;
    assert_eq!(member(&d), [n("mail.message.list")].into(), "the send reaches a guarded effect");
    d.words.role_presets.clear();
    assert!(put_together(&core(), &[d]).expect("a build").role_presets.is_empty(), "a version without presets joins nothing");
    assert!(put_together(&core(), &[]).expect("a build").role_presets.is_empty(), "the core's own declaration brings none");
}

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

/// The door at the install: a preset names a power, and a power is what a verb is guarded by. A preset that names
/// a verb whose power is another's (so no verb of the pack is guarded by the name) is refused, and the refusal names
/// it: it would join nothing a call is judged on, and said nothing.
#[test]
fn a_role_preset_that_names_a_power_no_verb_of_the_pack_declares_is_refused_by_name() {
    let mut d = mail(Version::new(1, 0, 0));
    d.verbs[2].power = n("mail.message.recall");
    let refused = refused_with(put_together(&core(), &[d]), words::UNKNOWN_REFERENCE);
    assert!(refused.why.contains("role preset") && refused.why.contains("mail.message.list"), "{}", refused.why);
}
