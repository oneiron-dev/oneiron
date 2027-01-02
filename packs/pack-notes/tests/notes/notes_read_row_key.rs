//! Read answers carry each note's exact entity row key, and none of a note the caller may not see. The file holds a copy of
//! the pack's pin, which the landing writes with the pin itself.

use crate::laboratory::{Notes, Who, id, key, locked, note};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Place;
use pack_notes::declaration;

const PIN: &str = "0.21.0 d7b3bc064daa496da2cb2e973fef634d3ac4ef48497e0516b03b15fcdab33e45";

fn seen(notes: &mut Notes, who: Who, words: &str) -> Vec<Id> {
    let mut ids = notes.listed(who);
    ids.sort();
    let mut found = notes.found(who, words);
    found.sort();
    assert_eq!(found, ids);
    ids
}

#[test]
fn a_caller_with_no_sight_of_a_note_gets_no_key_of_it_from_list_or_find() {
    let mut notes = Notes::open();
    let words = "about irrigation";
    let shown = notes.write(None, &note("observation", "Shown", words));
    let bea = Some(notes.member("Bea"));
    let hidden = notes.write(bea, &locked("diary", "Private", words));
    assert_eq!(seen(&mut notes, None, words), [shown]);
    let mut both = [shown, hidden];
    both.sort();
    assert_eq!(seen(&mut notes, bea, words), both);

    let review = notes.for_review();
    let keys: Vec<_> = review.iter().map(|item| &item.key).collect();
    assert_eq!(keys, [&key(shown)]);
    let read = notes.diary(None, hidden, "checking the private note");
    assert_eq!(read.note.key, key(hidden));

    notes.at = Place::whole_world(id("elsewhere"));
    let away = notes.write(None, &note("observation", "Away", words));
    assert_eq!(seen(&mut notes, None, words), [away]);
}

#[test]
fn the_declaration_pin_is_unchanged() {
    let pin = declaration().pin();
    assert_eq!(format!("{} {}", pin.version, hex::encode(&pin.hash.0)), PIN);
}
