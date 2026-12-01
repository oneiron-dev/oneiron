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
