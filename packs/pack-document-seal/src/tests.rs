//! The declaration checked alone, and the pure parts' properties.
use crate::*;
use core_pack::{CORE, put_together, validate};
use core_pack_api::decls::setting::SetBy;
use core_pack_api::{Declaration, Version};

#[test]
fn the_declaration_validates_its_pin_is_stable_and_every_name_it_uses_resolves() {
    let d = declaration();
    validate(&d).expect("the declaration validates");
    put_together(&Declaration::new(CORE, Version::new(0, 0, 1)), &[d.clone()]).expect("it joins the core's own declaration");
    assert_eq!(d.pin(), declaration().pin());
    let names: Vec<_> = d.verbs.iter().map(|verb| verb.name.clone()).collect();
    assert!(d.words.role_presets.iter().flat_map(|preset| &preset.powers).all(|power| names.contains(power)));
}

#[test]
fn s9_the_pack_asks_no_grant_for_itself_beyond_the_entry_powers_of_the_port_it_fills() {
    let d = declaration();
    let entries: Vec<_> = d.verbs.iter().filter(|verb| verb.fills.is_some()).map(|verb| verb.name.clone()).collect();
    assert_eq!(entries, verbs::ENTRIES.to_vec(), "one entry per operation, in the port's order");
    assert_eq!(d.grant_asked.powers.iter().cloned().collect::<Vec<_>>(), { let mut sorted = entries.clone(); sorted.sort(); sorted });
    assert_eq!(d.ports_filled, vec![port::SEAL]);
    assert!(d.ports_offered.is_empty() && d.hears.is_empty() && d.jobs.is_empty());
}

#[test]
fn the_two_risky_settings_are_the_revocation_origins_and_the_default_identity() {
    let risky: Vec<_> = declaration().keys.iter().filter(|key| key.set_by == SetBy::Risky).map(|key| key.name.clone()).collect();
    assert_eq!(risky, vec![keys::REVOCATION_ORIGINS, keys::IDENTITY_DEFAULT]);
}

#[test]
fn the_identity_set_is_the_one_write_and_no_role_preset_gives_it() {
    let d = declaration();
    let writes: Vec<_> = d.verbs.iter().filter(|verb| verb.is_write()).map(|verb| verb.name.clone()).collect();
    assert_eq!(writes, vec![verbs::IDENTITY_SET]);
    assert!(d.words.role_presets.iter().all(|preset| !preset.powers.contains(&verbs::IDENTITY_SET)));
}
