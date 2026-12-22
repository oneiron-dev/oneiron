//! A note's pin at the program's door: it names one text for good, and a revision made on an older text deletes
//! nothing that was written after it.
use proofs_host::program::Home;
use proofs_host::shows;
use serde_json::{Value, json};

/// The note's text at a pin, at heads, or as it stands.
fn at(home: &Home, note: &Value, at: Value) -> Value {
    let args = json!({"document": {"entity": note, "fork": null}, "at": at});
    home.owner("memory.read_document_at", args)
}

/// Puts `words` in the place of `remove` characters at the note's start.
fn revise(home: &Home, note: &Value, remove: usize, words: &str) -> Value {
    home.owner("memory.edit_document", json!({"entity": note, "offset": 0, "remove": remove, "insert": words, "source": "UserStated", "written_from": []}))
}

const FIRST: &str = "the plan: read each page, keep each line";
const SECOND: &str = "the plan, revised: read each page twice";

#[test]
fn the_pin_of_a_notes_create_reads_that_text_after_a_revision_and_the_new_pin_reads_the_revision() {
    let home = Home::with(&["notes"]);
    let made = home.note("observation", "Plan", FIRST, &[]);
    let (note, pin) = (&made["note"], &made["pin"]);
    assert_eq!(made["bytes"], FIRST.len());
    let next = revise(&home, note, FIRST.len(), SECOND)["pin"].take();
    assert_ne!(&next, pin);
    shows!(at(&home, note, pin.clone()), {"text": FIRST, "pin": pin});
    let now = at(&home, note, Value::Null);
    shows!(now, {"text": SECOND, "pin": next});
    shows!(at(&home, note, now["version"].clone()), {"text": SECOND, "version": now["version"]});
}

#[test]
fn a_revision_computed_on_an_older_pin_does_not_delete_the_text_written_after_it() {
    let home = Home::with(&["notes"]);
    let note = home.note("observation", "Plan", FIRST, &[])["note"].take();
    // The reviser's read: the text its offsets are counted on.
    at(&home, &note, Value::Null);
    revise(&home, &note, 0, "P: ");
    revise(&home, &note, FIRST.len(), SECOND);
    let now = at(&home, &note, Value::Null)["text"].take();
    assert!(now.as_str().unwrap().starts_with("P: "), "{now}");
}
