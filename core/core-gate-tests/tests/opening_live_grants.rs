//! `grant.show` names the openings of the Owner's that each Grant gives, and since when: for the Owner, and only for
//! keys that are openings; gone when the Grant is taken back.

mod laboratory;
use core_base::register::Name;
use core_decls::grant::{owner_open_key, powers};
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::core_body::part_b::machine::SET_NAME;
use core_gate::core_body::part_b::vault::RECEIPTS;
use core_grant::judge::setting_key_power;
use laboratory::*;

fn openings(shown: &Shown) -> Vec<(core_decls::grant::GrantId, Name)> {
    shown
        .openings
        .iter()
        .map(|o| (o.grant, o.key.clone()))
        .collect()
}

#[test]
fn opening_live_grants() {
    for mut lab in [Lab::rooted(), Lab::unrooted()] {
        let reader = lab.let_in("Reader", &[]);
        let (receipts, receipts_power) = opening_of(&RECEIPTS);
        let (name, name_power) = opening_of(&SET_NAME);
        let no_verb = owner_open_key("vault.nothing").unwrap();
        let powers = [
            powers::READ,
            receipts_power.clone(),
            setting_key_power(&no_verb).unwrap(),
            receipts.clone(),
        ];
        let first = lab.give(reader.holder(), &powers);
        let given = lab.clock;
        let shown: Shown = lab.read(OWNER, SHOW, &());
        assert_eq!(openings(&shown), [(first, receipts.clone())]);
        let since = shown.openings[0].since.unwrap().0;
        assert!((given - 200..=given).contains(&since));

        // The same Grant widened has both, each since its own moment.
        let mut wider = grant_of(reader.holder(), &powers).widening(first);
        wider.powers.insert(name_power);
        lab.owner(GIVE, &wider);
        let shown: Shown = lab.read(OWNER, SHOW, &());
        let mut both = vec![(first, receipts.clone()), (first, name)];
        both.sort();
        assert_eq!(openings(&shown), both);
        assert_ne!(shown.openings[0].since, shown.openings[1].since);
        assert!(shown.openings.iter().any(|o| o.since.unwrap().0 == since));
        // Bytes from before the field read as they were.
        let old: Shown = decode(&encode(&(&shown.grants, &shown.ends)));
        assert_eq!((&old.grants, old.openings.len()), (&shown.grants, 0));
        let theirs: Shown = lab.read(&reader, SHOW, &());
        assert!(theirs.openings.is_empty());

        let second = lab.give(reader.holder(), &[receipts_power]);
        lab.take_back(first);
        let shown: Shown = lab.read(OWNER, SHOW, &());
        assert_eq!(openings(&shown), [(second, receipts)]);
    }
}
