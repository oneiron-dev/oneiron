use super::*;
use core_pack_api::ActPowerDecl;

fn build(d: &Declaration) -> Tables {
    put_together(&core(), std::slice::from_ref(d)).unwrap()
}

#[test]
fn a_role_preset_joins_a_power_and_none_that_a_guarded_verb_of_the_pack_declares() {
    let mut d = mail(Version::new(1, 0, 0));
    let power = n("mail.message.list");
    d.verbs[0].power = power.clone();
    assert_eq!(build(&d).role_presets[&n("member")], [power].into());
    d.effects[0].guarded = true;
    assert!(!build(&d).role_presets.contains_key(&n("member")));
    d.verbs.reverse();
    assert!(!build(&d).role_presets.contains_key(&n("member")));
}

#[test]
fn declared_act_powers_join_presets_respect_guarded_effects_and_validate_shut() {
    let mut d = mail(Version::new(1, 0, 0));
    let verb = n("mail.message.list");
    let open = ActPowerDecl::open(verb.clone());
    let power = open.power.clone();
    d.act_powers.push(open);
    d.words.role_presets[0].powers.push(power.clone());

    let tables = build(&d);
    assert_eq!(tables.act_powers.get(&power).unwrap().verb, verb);
    assert!(tables.role_presets[&n("member")].contains(&power));
    assert_eq!(
        Declaration::decode(&d.encode()).unwrap().act_powers,
        d.act_powers
    );

    let mut guarded = d.clone();
    guarded.effects[0].guarded = true;
    assert!(build(&guarded).role_presets[&n("member")].contains(&power));
    guarded.verbs[2].effects.push(n("mail.send"));
    assert!(!build(&guarded).role_presets.contains_key(&n("member")));

    d.act_powers[0] = ActPowerDecl::shut(verb, Loss::SecretLeaving);
    refused_with(validate(&d), words::UNKNOWN_REFERENCE);
}
