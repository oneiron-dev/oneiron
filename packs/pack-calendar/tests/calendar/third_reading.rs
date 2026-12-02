//! The doors of the mends after the third reading: one test for each rule a mend holds, through the base host.

use crate::set_up::*;
use crate::wire_filler::{FILLER, Far, SET};
use core_pack_api::rows::scope::Place;
use pack_calendar::forms::{AccountArgs, AccountRef, AccountSeen, PullOutput, ReviewList, ReviewRef, SettleArgs, SettleOutput, StatusSaid};
use pack_calendar::{verbs, words};
use proofs_host::{Vault, refused};

const KEPT: &str = "kept-0001@example.com";
const LOST: &str = "lost-0001@example.com";

fn team_account() -> AccountArgs {
    AccountArgs { connector: FILLER, system: TEAM.to_owned(), calendar: "/calendars/team-0001/".to_owned(), read_only: true, own_address: None }
}

/// What the far calendar holds from now on, set at `place`: a pull at that place reads it.
fn far_holds_at(vault: &mut Vault, place: Place, uids: &[&str]) {
    let resources = uids.iter().map(|uid| (format!("/calendars/team-0001/{uid}.ics"), format!("\"etag-of-{uid}\""), resource(uid, &format!("event {uid}"), "20260312T090000Z", "20260312T100000Z"))).collect();
    let _: Far = done_as(vault.owner_answer(SET, &Far { login_refused: false, resources }, place));
}

fn waiting_at(vault: &mut Vault, place: Place) -> ReviewList {
    done_as(vault.owner_answer(verbs::REVIEW_LIST, &ReviewRef { system: TEAM.to_owned() }, place))
}

fn settle_at(vault: &mut Vault, place: Place) -> SettleOutput {
    let reviewed = waiting_at(vault, place).version;
    done_as(vault.owner_answer(verbs::REVIEW_SETTLE, &SettleArgs { system: TEAM.to_owned(), accept: true, reviewed }, place))
}

/// The third reading's HIGH line, at the attach: a system is held by one account along a line of places. A place
/// inside does not take the system an account of a wider place holds, a wider place does not take the system an
/// account of a place inside it holds, and each refusal's word says which of the two holds it.
#[test]
fn a_system_an_account_of_a_wider_or_of_a_narrower_place_holds_is_not_attached_and_the_word_says_which_holds_it() {
    let (mut vault, at_home) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let below = vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project);
    assert_eq!(refused(below).word, words::SYSTEM_TAKEN_WIDER, "the place above holds the system");
    let _: AccountSeen = owner(&mut vault, verbs::ACCOUNT_DETACH, &AccountRef { account: at_home });
    let inside: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project));
    assert!(inside.attached && inside.account != at_home, "a detached account holds no system");
    let above = vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), home());
    assert_eq!(refused(above).word, words::SYSTEM_TAKEN_NARROWER, "a place inside holds the system");
}

/// The third reading's HIGH line, at its root: a pull's sweep and a review read the events whose row sits AT the
/// call's place, and no event of a place inside it. So the whole view a wider place's account pulls ends no event
/// of a place inside that another account of the same system brought there, and a wider place's settle moves none.
#[test]
fn a_whole_view_pulled_at_a_place_ends_no_event_of_a_place_inside_it_and_a_settle_there_moves_none_of_them() {
    let (mut vault, at_home) = opened_with_an_account();
    let project = vault.start_project("team calendar", home().world);
    let _: AccountSeen = owner(&mut vault, verbs::ACCOUNT_DETACH, &AccountRef { account: at_home });
    let inside: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_ATTACH, &team_account(), project));
    far_holds_at(&mut vault, project, &[KEPT, LOST]);
    let first: PullOutput = done_as(vault.owner_answer(verbs::PULL, &AccountRef { account: inside.account }, project));
    assert_eq!(first.import.landed, 2, "{first:?}");
    // The review of the place above lists none of them, and its settle moves none.
    assert_eq!(waiting_at(&mut vault, home()).events, Vec::new(), "what waits at the project is the project's review");
    assert_eq!(settle_at(&mut vault, home()).events, 0);
    assert_eq!(waiting_at(&mut vault, project).events.len(), 2, "the settle above moved nothing of the project's");
    assert_eq!(settle_at(&mut vault, project).events, 2);
    // The project's account is detached (its events stay, with their passports), and the place above attaches the
    // same system: its whole view lists both events still.
    let _: AccountSeen = done_as(vault.owner_answer(verbs::ACCOUNT_DETACH, &AccountRef { account: inside.account }, project));
    let again: AccountSeen = owner(&mut vault, verbs::ACCOUNT_ATTACH, &team_account());
    far_holds_at(&mut vault, home(), &[KEPT, LOST]);
    let above = pull(&mut vault, again.account);
    assert_eq!((above.import.landed, above.import.cancelled, above.import.proposed), (2, 0, 2), "the place above lands its own two events and ends none of the project's: {above:?}");
    assert_eq!(waiting_at(&mut vault, home()).events.len(), 2, "only its own two wait");
    let event_at_the_project = |uid: &str| {
        let place = postcard::to_allocvec(&project).expect("plain data");
        let origin = core_pack_api::base::fingerprint::Id::of(pack_calendar::purposes::UID, &[&place, uid.as_bytes()]).to_stored();
        core_pack_api::rows::memory::EntityId::of(&[pack_calendar::kinds::EVENT.as_str().as_bytes(), &origin]).0
    };
    for uid in [KEPT, LOST] {
        let seen: pack_calendar::forms::EventSeen = done_as(vault.owner_answer(verbs::READ, &pack_calendar::forms::EventRef { event: event_at_the_project(uid) }, project));
        assert!(!seen.proposed && seen.status == StatusSaid::Confirmed && seen.passports.len() == 1 && seen.passports[0].present, "the project's event stands as its own account left it: {seen:?}");
    }
}
