//! `grant.show` names how each ended Grant within the caller's reach ended: the cause, when, and the person whose
//! signature ended it. A standing Grant has no end.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::powers;
use core_gate::core_body::part_b::grant::{SHOW, Shown, TAKE_BACK};
use core_grant::EndCause;
use core_grant::fold::TakeBack;
use laboratory::*;

#[test]
fn the_shown_ends_round_trip_through_postcard() {
    let mut lab = Lab::rooted();
    let [mina, bea] = ["Mina", "Bea"].map(|name| lab.let_in(name, &[]));
    lab.make_owner(&bea);
    let mut ended = Vec::new();
    for (who, name) in [(OWNER, lab.owner), (Some(&bea), bea.person)] {
        let grant = lab.give(mina.holder(), &[powers::READ]);
        let (_, receipt) = done(lab.call(who, TAKE_BACK, &TakeBack { grant }));
        ended.push((grant, name, receipt.at));
    }
    let standing = lab.give(mina.holder(), &[powers::READ]);
    let bytes = done(lab.call(OWNER, SHOW, &())).0;
    let shown: Shown = decode(&bytes);
    assert_eq!(encode(&shown), bytes);
    assert!(shown.grants.iter().any(|(g, _)| g.id == standing));
    assert_eq!(shown.ends.len(), 2);
    for (grant, by, when) in ended {
        let end = shown.ends.iter().find(|e| e.grant == grant).unwrap();
        assert_eq!((end.cause, end.ended_by), (EndCause::TakenBack, Some(by)));
        assert_eq!(end.ended_at, Some(when));
    }
    // Who reaches one world alone reads no end of a Grant over the vault.
    let near = lab.let_in("Near", &[]);
    lab.give_at(near.holder(), &[powers::READ], world("near"));
    let shown: Shown = decode(&done(lab.call_at(&near, SHOW, &(), world("near"))).0);
    assert!(shown.ends.is_empty());
}
