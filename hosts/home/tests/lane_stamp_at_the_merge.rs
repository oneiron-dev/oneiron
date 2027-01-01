//! Merge the same two hand-ins in either order. Build the expected pins from the
//! installed Rust declarations, independently of the scratch build in day_stamp.

use core_pack_api::Version;
use core_pack_api::base::register::Name;
use host_home as _;
use serde_json::json;
#[path = "lane/repo.rs"]
mod repo;
use repo::{Repo, pin_line};
#[path = "lane/stamp.rs"]
mod stamp;
use stamp::refused;

#[path = "lane/notes.rs"]
mod notes;
use notes::{BRIEF, CHANGED, NOTES};
const CALLER: &str = include_str!("../../../packs/pack-notes/tests/notes/notes_read_row_key.rs");
const WIRES: &str = "packs/pack-model-wire/src/declaration.rs";
const WIRE_PIN: &str = "packs/pack-model-wire/src/tests.rs";
impl Repo {
    fn edits(&self, edits: &[(&str, &str, &str)]) -> String {
        self.hand_in(|repo| {
            for &(file, from, to) in edits {
                repo.edit(file, from, to);
            }
        })
    }
}

#[test]
fn lane_piece() {
    let repo = Repo::new();
    let a = repo.hand_in(Repo::add_purpose);
    let b = repo.edits(&[
        (
            NOTES,
            "d.files = vec!",
            "d.words.receipt_words.push(Name::new(\"notes.lane_b\"));\n    d.files = vec!",
        ),
        (
            WIRES,
            "d.body = BodyForm::Compiled;",
            "d.body = BodyForm::Compiled;\n    d.words.purposes.push(wire.name(\"lane\"));",
        ),
    ]);
    let shape = repo.edits(&[(NOTES, BRIEF, CHANGED)]);
    let comment = repo.edits(&[(
        NOTES,
        "d.kinds = declared_kinds();",
        "d.kinds = declared_kinds(); // same",
    )]);
    let v = pack_notes::declaration().version;
    let version = |patch| format!("Version::new({}, {}, {patch})", v.major, v.minor);
    let manual = repo.edits(&[(NOTES, &version(v.patch), &version(v.patch + 1))]);
    let clash = repo.edits(&[(
        NOTES,
        "d.body = BodyForm::Compiled;",
        "d.body = BodyForm::Compiled;\n    d.body = BodyForm::None;",
    )]);
    let one = json!({"pack-notes":"adds"});
    let both = json!({"pack-notes":"adds", "pack-model-wire":"adds"});
    refused(&repo.prepare(&[&manual], json!([{}])));
    refused(&repo.prepare(&[&a, &clash], json!([one, {"pack-notes":"changes"}])));
    refused(&repo.prepare(&[&shape], json!([one])));
    refused(&repo.prepare(&[&a], json!([{}])));

    let same = repo.prepare(&[&comment], json!([{"pack-notes":"none"}]));
    assert_eq!(same["caller_pins"], json!({}));
    assert_eq!(same["generated_diff"], "");
    repo.replay(&[&comment], &same);

    // Keep the no-op staged and an unstaged change while the client runs.
    repo.write(NOTES, "not Rust\n");
    let [forward, reverse] = repo.both_orders(&a, &b, one, both);
    repo.replay(&[&a, &b], &forward);
    let mut notes = pack_notes::declaration();
    notes.words.purposes.push(Name::new("notes.lane_a"));
    notes.words.receipt_words.push(Name::new("notes.lane_b"));
    notes.version.patch += 1;
    repo.check_notes(&forward, &notes, CALLER);
    let mut wires = pack_model_wire::declarations();
    for (d, wire) in wires.iter_mut().zip(pack_model_wire::Wire::ALL) {
        d.words.purposes.push(wire.name("lane"));
        d.version.patch += 1;
    }
    assert!(repo.read(WIRE_PIN).contains(&pin_line(&wires)));
    repo.replay(&[&b, &a], &reverse);
    repo.check_notes(&reverse, &notes, CALLER);

    // The same old-parent shape change on either base. The second stamp must
    // retain both additions, increment minor and clear the nonzero patch.
    let changes = json!([{"pack-notes":"changes"}]);
    let earlier = repo.prepare(&[&shape], changes.clone());
    assert!(earlier["tree"].is_string(), "{earlier}");
    repo.git(&["commit", "-qm", "stamped additions"]);
    let later = repo.prepare(&[&shape], changes);
    assert_ne!(later["check_input_digest"], earlier["check_input_digest"]);
    repo.replay(&[&shape], &later);
    let verb = notes
        .verbs
        .iter_mut()
        .find(|v| v.name == pack_notes::verbs::BRIEF_VIEW)
        .unwrap();
    verb.output = pack_notes::forms::names::NOTE_STATE;
    notes.version = Version::new(notes.version.major, notes.version.minor + 1, 0);
    repo.check_notes(&later, &notes, CALLER);
}
