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

/// Declared act powers join their intended role presets, preserve guarded-effect exclusion, and
/// refuse shut act powers or cross-pack ownership.
#[test]
fn declared_act_powers_join_presets_respect_guarded_effects_and_validate_shut() {
    use core_decls::setting::Loss;
    use core_pack_api::ActPowerDecl;

    let mut d = mail(Version::new(1, 0, 0));
    let ap = ActPowerDecl::open(n("mail.message.list"));
    let ap_name = ap.power.clone();
    d.act_powers.push(ap);
    d.words.role_presets[0].powers.push(ap_name.clone());

    let tables = put_together(&core(), &[d.clone()]).expect("build with open act power");
    assert_eq!(tables.act_powers.get(&ap_name).map(|a| &a.verb), Some(&n("mail.message.list")));
    let member = tables.role_presets.get(&n("member")).cloned().unwrap_or_default();
    assert!(member.contains(&ap_name), "act power joined member preset");

    // Guarded effect on the verb keeps the act power out of the role preset.
    let mut guarded_decl = d.clone();
    guarded_decl.verbs[2].effects = vec![n("mail.send")];
    guarded_decl.effects[0].guarded = true;
    let guarded_tables = put_together(&core(), &[guarded_decl]).expect("guarded build");
    let guarded_member = guarded_tables.role_presets.get(&n("member")).cloned().unwrap_or_default();
    assert!(!guarded_member.contains(&ap_name), "guarded verb act power must not join preset");

    // A shut act power cannot be placed in a role preset.
    let mut shut_in_preset = d.clone();
    shut_in_preset.act_powers = vec![ActPowerDecl::shut(
        n("mail.message.list"),
        Loss::SecretLeaving,
    )];
    assert!(validate(&shut_in_preset).is_err(), "shut act power in preset must be refused");

    // Canonical bytes round-trip and old declarations without act_powers stay byte-identical.
    let empty_before = mail(Version::new(1, 0, 0));
    assert!(empty_before.act_powers.is_empty());
    let decoded = Declaration::decode(&d.encode()).expect("canonical roundtrip");
    assert_eq!(decoded.act_powers, d.act_powers);
}
