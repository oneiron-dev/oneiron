//! Read answers carry each note's exact entity row key, and none of a note the caller may not see. The file holds a copy of
//! the pack's pin, which the landing writes with the pin itself.

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::scope::Place;
use laboratory::{Notes, Who, id, key, locked, note};
use pack_notes::forms::*;
use pack_notes::{declaration, verbs};

const PIN: &str = "0.11.0 210f682aabfa9d20b5a622235bf778d4e75a994b3bee92999edd643823094228";

/// The notes the caller is shown by the list and by a search, each under its own key.
fn seen(notes: &mut Notes, who: Who, words: &str) -> Vec<Id> {
    let listed: Vec<NoteSeen> = notes.call(who, verbs::LIST, &ListArgs::default());
    assert!(listed.iter().all(|note| note.key == key(note.note)));
    let mut ids: Vec<Id> = listed.iter().map(|note| note.note).collect();
    ids.sort();
    let args = FindArgs {
        words: words.into(),
        kind: None,
        count: None,
    };
    let found: Vec<NoteFound> = notes.call(who, verbs::FIND, &args);
    assert!(found.iter().all(|hit| hit.note.key == key(hit.note.note)));
    assert!(found.iter().all(|hit| ids.contains(&hit.note.note)));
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

    let review: Vec<NoteForReview> =
        notes.call(None, verbs::REVIEW_NEXT, &ReviewNextArgs::default());
    let keys: Vec<_> = review.iter().map(|item| &item.key).collect();
    assert_eq!(keys, [&key(shown)]);
    let reason = "checking the private note".into();
    let args = DiaryReadArgs {
        note: hidden,
        reason,
    };
    let read: DiaryRead = notes.call(None, verbs::DIARY_READ, &args);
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
