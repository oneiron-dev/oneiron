//! ONE judge of an Owner for Scope's signed moves, and Grant's answer for its read (the readings of the roster slice,
//! c-roster-2, their two MED lines). The Owner here signs with a key of their own that is NOT of owner grade (a device
//! key, bound with no owner key record): `owner_standing` calls them Other.

use super::super::testing::*;
use super::*;
use core_decls::grant::Holder;
use core_pack_api::roster::{ScopeRoster, ScopeRosterQuery};
use core_people::PersonKind;
use core_rows::scope::Window;

/// A rooted vault whose Owner signs with a device key, and a room the Owner is not in, made by ana.
fn owner_on_a_device_key() -> (Bench, Holder, Id) {
    let mut b = Bench::new();
    let owner = b.person("owner", PersonKind::Human);
    b.owner(owner);
    let ana = b.person("ana", PersonKind::Human);
    let room: Id = output(
        &b.call(&MAKE_ROOM, ana, world(), &Nothing)
            .expect("ana makes a room"),
    );
    b.folded.rooted = true;
    let mut keys = core_secret::Keystore::in_memory();
    let handle = keys.generate();
    let device = keys.public(&handle).expect("a key of the Owner's device");
    b.folded
        .people
        .bind_key(owner.as_person().expect("a person"), device);
    b.signer = Some(device);
    (b, owner, room)
}

/// The roster read is no signed act and no fold judges it: an Owner reads a room from outside it whichever key of
/// theirs the act runs under (the read's own contract), here a device key.
#[test]
fn the_owner_reads_a_rooms_roster_from_outside_it_with_a_device_key() {
    let (mut b, owner, room) = owner_on_a_device_key();
    let seen: Option<ScopeRoster> = output(
        &b.call(
            &core_pack_api::roster::READ_ROSTER,
            owner,
            world(),
            &ScopeRosterQuery {
                of: room,
                within: Window::ALWAYS,
                labels: false,
            },
        )
        .expect("a read"),
    );
    let seen = seen.expect("the Owner reads the room from outside it");
    assert_eq!(seen.members.len(), 1, "ana alone is in it: {seen:?}");
}

/// A contact's scope widens what an outside contact reads (a signed move): the giver is judged an Owner as every other
/// Scope move judges one (`owner_standing`), so an Owner whose signing key is a device key gives none, as they move no
/// room from outside; under the Owner's key of owner grade (no root here: nothing is signed) the give lands.
#[test]
fn a_contacts_scope_is_given_only_by_an_owner_judged_as_every_scope_move_judges_one() {
    let (mut b, owner, _) = owner_on_a_device_key();
    let sights = ContactSights {
        contact: id("a contact"),
        sights: Vec::new(),
    };
    let refusal = b
        .call(&GIVE_CONTACT_SCOPE, owner, world(), &sights)
        .expect_err("a device key is not of owner grade");
    assert_eq!(refusal.word, core_scope::words::NOT_THE_OWNER, "{refusal}");
    b.folded.rooted = false;
    b.call(&GIVE_CONTACT_SCOPE, owner, world(), &sights)
        .expect("an Owner by Grant gives it where no key is judged");
}
