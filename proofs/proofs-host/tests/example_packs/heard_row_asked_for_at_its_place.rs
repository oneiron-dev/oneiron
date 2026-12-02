//! A pack that hears a row asks for it AT THE ROW'S PLACE (the packs' needs C-9 and TASK-FILL-PLACE), from a
//! pack's seat: `shelfreader` hears the library's shelves, calls the library's read of the shelf and a platform's
//! fill at the shelf's place, and keeps what each answered. Install, call, tick; a rooted vault.

use super::library::{self, BareArgs, LOAN_DAYS_DEFAULT, verbs};
use super::memory_from_a_body::elsewhere;
use super::platform_filler::{Encodes, filler, table_encoded};
use super::shelf_reader::{self, FILLER, HEARD, KIND_KEPT, Kept, RELAY, Relay};
use super::{home, platforms, vault_place};
use core_gate::types::ReceiptEnd;
use core_grant::fold::TakeBack;
use core_grant::{GrantId, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{HolderKind, powers};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault};

const OUTSIDE_THE_PLACE: Name = Name::new("gate.outside_the_place");
const MISSING_POWER: Name = Name::new("grant.missing_power");
/// The platform the example names as its filler (`shelf_reader::FILLER`).
const PLATFORM: &str = "platform-a";

fn vault() -> Vault {
    let (platform, platform_body) = filler(PLATFORM, Encodes::Counting);
    let packs = [library::declaration(), platforms::declaration(), platform.clone(), shelf_reader::declaration()];
    let build = Build::default().with_pack(library::declaration(), library::body()).with_pack(platforms::declaration(), platforms::body());
    let mut vault = Vault::open(build.with_pack(platform, platform_body).with_pack(shelf_reader::declaration(), shelf_reader::body(elsewhere())));
    for pack in &packs {
        vault.install(pack);
    }
    vault
}

fn shelf(vault: &mut Vault, key: &[u8], place: Place) {
    let () = vault.owner(verbs::PUT_SHELF, &BareArgs { key: key.to_vec(), note: "books".into() }, place);
}

/// What the pack kept, by the shelf's key, with the place of the kept row; and the places of the platform's rows.
fn kept(vault: &mut Vault) -> (Vec<(Vec<u8>, Place, Kept)>, Vec<Place>) {
    let rows = vault.stored_rows();
    vault.reopen();
    let counted = rows.iter().filter(|(key, _)| key.table == table_encoded(PLATFORM)).map(|(_, row)| row.place).collect();
    (rows.into_iter().filter(|(key, _)| key.table == KIND_KEPT).map(|(key, row)| (key.key, row.place, row.read::<Kept>().expect("a kept row reads"))).collect(), counted)
}

/// The promise "a hearer reads the row it was told of through its publisher's verb": the entry that hears runs at
/// the vault's level, names the shelf's place in its inner call and in its port call, and both are done THERE:
/// the library's read answers, and the platform's entry writes its row at the shelf's place.
#[test]
fn an_entry_that_hears_calls_a_read_verb_and_a_fill_at_the_heard_rows_place() {
    let mut vault = vault();
    shelf(&mut vault, b"poetry", home());
    let receipts = vault.ticks(8);
    assert!(receipts.iter().any(|r| r.verb == HEARD && r.end == ReceiptEnd::Applied && r.actor.kind == HolderKind::Pack), "the entry that hears ran: {receipts:?}");
    let (kept, counted) = kept(&mut vault);
    assert_eq!(kept, vec![(b"poetry".to_vec(), home(), Kept { days: Ok(LOAN_DAYS_DEFAULT), framed: Ok(FILLER) })], "both calls were done at the shelf's place");
    assert_eq!(counted, vec![home()], "the filler's entry was handed the shelf's place as its own and wrote its row there");
}

/// What stays refused, one: a place the calling pack's own Grant does not reach. The Owner narrows the pack's read
/// to one world: a shelf there whose entry names the other world is told, and neither call is made, because the
/// pack read no row at the place it names. With the read given at the other world too, a shelf there is told and
/// both calls are judged there: the fill is done, and the library's read is refused by Grant, which gives the
/// pack that verb's power at the first world alone.
#[test]
fn a_place_the_hearing_packs_own_grant_does_not_reach_is_refused_to_its_calls() {
    let mut vault = vault();
    shelf(&mut vault, b"first", elsewhere());
    let receipts = vault.ticks(8);
    let own_act = receipts.iter().find(|r| r.verb == HEARD && r.actor.kind == HolderKind::Pack).expect("the pack's own act");
    let (pack, grant) = (own_act.actor, GrantId(own_act.under[0]));
    let taken = vault.owner_answer(Name::new("grant.take_back"), &TakeBack { grant }, vault_place());
    vault.done_or_confirmed(taken, &Name::new("grant.take_back"));
    vault.give(pack, None, &[powers::WORK], Reach::Vault);
    vault.give(pack, None, &[powers::READ, verbs::LOAN_DAYS, RELAY], Reach::At(home()));
    shelf(&mut vault, b"far shelf", home());
    vault.ticks(8);
    let far = kept(&mut vault).0.into_iter().find(|(key, ..)| key == b"far shelf").expect("the shelf at home was told").2;
    assert_eq!(far, Kept { days: Err(OUTSIDE_THE_PLACE), framed: Err(OUTSIDE_THE_PLACE) }, "no call is made at a place the pack reads no row at");

    vault.give(pack, None, &[powers::READ], Reach::At(elsewhere()));
    shelf(&mut vault, b"next", elsewhere());
    vault.ticks(8);
    let next = kept(&mut vault).0.into_iter().find(|(key, ..)| key == b"next").expect("the shelf at the other world is told now").2;
    assert_eq!(next, Kept { days: Err(MISSING_POWER), framed: Ok(FILLER) }, "judged at the named place under the pack's own Grant");
}

/// What stays refused, two and three. An act that is not at the vault's level names only a place inside its own:
/// the pack's relay, called by the entry at the shelf's place, names the other world and both calls are refused
/// (`gate.outside_the_place`). And an act a PERSON started names no other place at all: the Owner's own call of the
/// relay is told the frame's old refusal for the verb, and `gate.outside_the_place` for the fill.
#[test]
fn a_place_outside_the_calling_acts_own_and_any_other_place_in_a_persons_act_stay_refused() {
    let mut vault = vault();
    shelf(&mut vault, b"relay shelf", home());
    vault.ticks(8);
    let (kept, counted) = kept(&mut vault);
    assert_eq!(kept, vec![(b"relay shelf".to_vec(), home(), Kept { days: Err(OUTSIDE_THE_PLACE), framed: Err(OUTSIDE_THE_PLACE) })], "the relay at home may not name the other world");
    assert!(counted.is_empty(), "no fill ran: {counted:?}");

    let by_hand: Kept = vault.owner(RELAY, &Relay { shelf: b"relay shelf".to_vec(), at: elsewhere() }, home());
    assert_eq!(by_hand, Kept { days: Err(Name::new("pack.input_frame")), framed: Err(OUTSIDE_THE_PLACE) }, "a person's act names no other place");
    let own_place: Kept = vault.owner(RELAY, &Relay { shelf: b"relay shelf".to_vec(), at: home() }, home());
    assert_eq!(own_place.framed, Ok(FILLER), "its own place, named, is the place it has");
}
