//! `grant.hosted_guests` shows the Owner every guest Grant under every pact, ended ones too, with the pact's state
//! beside the Grant's. To anybody else there are none, and a guest is no member of the vault.

#[path = "../laboratory/mod.rs"]
mod laboratory;
use core_decls::grant::GuestPower::{Propose, Read};
use core_decls::grant::PactState::{Disconnected, Live, Suspended};
use core_decls::grant::powers;
use core_gate::core_body::part_b::grant_hosted_guests::{HOSTED_GUESTS, HostedGuestRow};
use core_gate::core_body::part_b::grant_pact_disconnect::PACT_DISCONNECT;
use core_grant::GrantState::{Ended, Standing};
use core_grant::act_kinds;
use core_grant::fold::GuestTakeBack;
use laboratory::*;

fn rows<'a>(home: &mut Lab, who: impl Into<Option<&'a Device>>) -> Vec<HostedGuestRow> {
    home.read(who, HOSTED_GUESTS, &())
}

#[test]
fn grant_hosted_guests() {
    let mut home = Lab::rooted();
    let peers = [Lab::rooted(), Lab::rooted()];
    let place = world("ours");
    let offered = terms(&home, &peers[0], 1, place, &[Read]);
    home.owner_signs(act_kinds::PACT_OFFER, &offer(&peers[0], &offered));
    assert!(rows(&mut home, OWNER).is_empty());

    let [a, b] = [0, 1].map(|n| {
        let agreed = terms(&home, &peers[n], 1, place, &[Read, Propose]);
        home.match_pact(&peers[n], &agreed)
    });
    let first = home.give_guest(a, &peers[0], place, &[Read]);
    let second = home.give_guest(a, &peers[0], place, &[Read, Propose]);
    let other = home.give_guest(b, &peers[1], place, &[Read]);
    let shown = rows(&mut home, OWNER);
    assert!(shown.is_sorted_by_key(|r| (r.pact, r.grant.id)));
    let row = shown.iter().find(|r| r.grant.id == first).unwrap();
    assert_eq!((row.pact, row.peer_vault), (a, peers[0].party().vault));
    assert_eq!(
        (row.grant.guest, row.grant.place),
        (peers[0].owner.0, place)
    );
    assert!(
        !home
            .gate
            .folded
            .people
            .everyone_in()
            .contains(&peers[0].owner)
    );

    let reader = home.let_in("Reader", &[powers::READ, HOSTED_GUESTS]);
    assert!(rows(&mut home, &reader).is_empty());

    let mut check = |home: &mut Lab, expected: [_; 3]| {
        let shown = rows(home, OWNER);
        let state = |grant| {
            let row = shown.iter().find(|r| r.grant.id == grant).unwrap();
            (row.pact_state, row.grant.state)
        };
        assert_eq!([first, second, other].map(state), expected);
    };
    check(&mut home, [(Live, Standing); 3]);
    let back = GuestTakeBack {
        pact: a,
        grant: second,
    };
    home.owner_signs(act_kinds::GUEST_TAKE_BACK, &back);
    check(
        &mut home,
        [(Live, Standing), (Live, Ended), (Live, Standing)],
    );
    // A second match of the epoch suspends the pact: its Grants stand, and nobody may use them.
    let conflict = terms(&home, &peers[0], 1, place, &[Read]);
    home.match_pact(&peers[0], &conflict);
    let suspended = [(Suspended, Standing), (Suspended, Ended), (Live, Standing)];
    check(&mut home, suspended);
    assert!(home.guest_may(a, &peers[0], Read, place).is_err());
    home.owner(PACT_DISCONNECT, &a);
    let ended = [
        (Disconnected, Ended),
        (Disconnected, Ended),
        (Live, Standing),
    ];
    check(&mut home, ended);
}
