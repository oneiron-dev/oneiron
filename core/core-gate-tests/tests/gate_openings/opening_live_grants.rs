//! Retired `grant.show` opening enumeration stays empty while live Grant ids and powers remain in
//! `grant.show`, and `grant.who_may` reports the active named act-power Grants for the Owner alone
//! (never unregistered spellings, never exposing another holder's Grants to a non-Owner, and gone
//! when the Grant is taken back).

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_base::register::Name;
use core_decls::grant::{GrantId, Holder, owner_open_key, powers};
use core_gate::core_body::part_b::act_switch::{PowerReason, WHO_MAY, WhoMayAnswer, WhoMayArgs};
use core_gate::core_body::part_b::grant::{GIVE, SHOW, Shown};
use core_gate::core_body::part_b::machine::SET_NAME;
use core_gate::core_body::part_b::vault::RECEIPTS;
use core_grant::GrantState;
use core_grant::judge::setting_key_power;
use laboratory::*;

fn named_act_grants(who_may: &WhoMayAnswer, holder: Holder) -> Vec<(GrantId, Name)> {
    let mut out = Vec::new();
    for act in &who_may.acts {
        for standing in &act.holders {
            if standing.holder != holder {
                continue;
            }
            for reason in &standing.reasons {
                if let PowerReason::Named { grant, .. } = reason {
                    out.push((*grant, act.power.clone()));
                }
            }
        }
    }
    out.sort();
    out
}

#[test]
fn opening_live_grants() {
    for mut lab in [Lab::rooted(), Lab::unrooted()] {
        let reader = lab.let_in("Reader", &[]);
        let other = lab.let_in("Other", &[powers::READ]);
        let (receipts, receipts_power) = opening_of(&RECEIPTS);
        let (_, name_power) = opening_of(&SET_NAME);
        let no_verb = owner_open_key("vault.nothing").unwrap();
        let powers = [
            powers::READ,
            receipts_power.clone(),
            setting_key_power(&no_verb).unwrap(),
            receipts.clone(),
        ];
        let first = lab.give(reader.holder(), &powers);
        let shown: Shown = lab.read(OWNER, SHOW, &());
        assert!(shown.openings.is_empty());
        assert!(shown.grants.iter().any(|(g, s)| {
            g.id == first && *s == GrantState::Standing && g.powers.contains(&receipts_power)
        }));
        let who_may: WhoMayAnswer = lab.read(OWNER, WHO_MAY, &WhoMayArgs { verb: None });
        assert_eq!(
            named_act_grants(&who_may, reader.holder()),
            [(first, receipts_power.clone())]
        );

        // The same Grant widened has both act powers on the same live Grant id.
        let mut wider = grant_of(reader.holder(), &powers).widening(first);
        wider.powers.insert(name_power.clone());
        lab.owner(GIVE, &wider);
        let shown: Shown = lab.read(OWNER, SHOW, &());
        assert!(shown.openings.is_empty());
        assert!(shown.grants.iter().any(|(g, s)| {
            g.id == first
                && *s == GrantState::Standing
                && g.powers.contains(&receipts_power)
                && g.powers.contains(&name_power)
        }));
        let who_may: WhoMayAnswer = lab.read(OWNER, WHO_MAY, &WhoMayArgs { verb: None });
        let mut both = vec![(first, receipts_power.clone()), (first, name_power)];
        both.sort();
        assert_eq!(named_act_grants(&who_may, reader.holder()), both);
        // Bytes from before the `openings` field read as they were.
        let old: Shown = decode(&encode(&(&shown.grants, &shown.ends)));
        assert_eq!((&old.grants, old.openings.len()), (&shown.grants, 0));
        let theirs: Shown = lab.read(&reader, SHOW, &());
        assert!(theirs.openings.is_empty());
        // Non-Owner `grant.who_may` never reveals another holder's Grants.
        let others_may: WhoMayAnswer = lab.read(&other, WHO_MAY, &WhoMayArgs { verb: None });
        assert!(named_act_grants(&others_may, reader.holder()).is_empty());
        assert!(
            others_may
                .acts
                .iter()
                .all(|act| act.holders.iter().all(|h| h.holder == other.holder()))
        );

        let second = lab.give(reader.holder(), &[receipts_power.clone()]);
        lab.take_back(first);
        let shown: Shown = lab.read(OWNER, SHOW, &());
        assert!(shown.openings.is_empty());
        assert!(shown.ends.iter().any(|e| e.grant == first));
        assert!(
            shown
                .grants
                .iter()
                .any(|(g, s)| g.id == second && *s == GrantState::Standing)
        );
        let who_may: WhoMayAnswer = lab.read(OWNER, WHO_MAY, &WhoMayArgs { verb: None });
        assert_eq!(
            named_act_grants(&who_may, reader.holder()),
            [(second, receipts_power)]
        );
    }
}
