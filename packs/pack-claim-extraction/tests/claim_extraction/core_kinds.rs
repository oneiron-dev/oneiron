//! Extract hears the core's kinds of a conversation (`memory.turn`, `memory.message`, need G50), as the real `talk`
//! writes them: no stand-in declares a kind of talk.

use super::gate::home;
use core_gate::core_body::part_a::scope::{MAKE_ROOM, Nothing};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::scope::{Axis, Place};
use pack_claim_extraction::{declaration, theirs};
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, TurnPlacing};
use pack_talk::kept_forms::turn_row_key;
use proofs_host::{Build, Vault, decode, done};

/// The open with the real `talk` installed beside this pack is not refused: the kinds it hears are the core's own,
/// which no pack declares; a turn the Owner posts through `talk` is stored in the core's kind and the vault ticks on.
/// (The owed list does not list it yet: a room's turn is read by the room's roster and the Owner alone, and the
/// pack's own act that hears is neither; question q7.)
#[test]
fn extract_opens_on_the_cores_turn_and_message_kinds() {
    assert_eq!((theirs::TURN, theirs::MESSAGE), (TABLE_TURN, TABLE_MESSAGE));
    let ours = declaration();
    assert!(ours.hears.contains(&TABLE_TURN) && ours.hears.contains(&TABLE_MESSAGE), "{:?}", ours.hears);
    let build = Build::default().with_pack(pack_talk::declaration(), pack_talk::body()).with_pack(declaration(), pack_claim_extraction::body());
    let mut vault = Vault::open(build);
    // Each install is the core's verb; a refused open (`pack.unknown_reference`) fails it.
    vault.install(&pack_talk::declaration());
    vault.install(&ours);
    vault.never_ask_for_reversible_work();
    let place = Place { relationship: Axis::One(Id::of(Purpose::new("extract.test"), &[b"the room"])), ..home() };
    let made = |args: Vec<u8>| ActInput { place: Some(place), args, ..ActInput::default() };
    let room: Id = decode(&done(vault.owner_frame(MAKE_ROOM, made(postcard::to_allocvec(&Nothing).expect("plain")), place), &MAKE_ROOM).0);
    let placing = TurnPlacing { room, thread: None, head: None, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None };
    let post = PostArgs { placing, parts: vec![PartArgs { text: "Ingrid moved the heron survey to Tuesday near Kettleby.".into(), quote: None }], end: End::Complete, level: None };
    let posted: Posted = decode(&done(vault.owner_frame(pack_talk::verbs::TURN_POST, made(postcard::to_allocvec(&post).expect("plain")), place), &pack_talk::verbs::TURN_POST).0);
    vault.ticks(4);
    let turn = turn_row_key(room, posted.turn);
    let stored = vault.stored_rows().into_iter().find(|(key, _)| key == &turn).map(|(_, row)| row.kind);
    assert_eq!(stored, Some(TABLE_TURN), "the turn stands in the core's kind");
}
