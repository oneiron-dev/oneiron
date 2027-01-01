//! Independently compute the changed declaration and check every copy after replay.
use crate::repo::{Repo, holds, pin_line};
use core_pack_api::Declaration;
use serde_json::{Value, json};

pub const NOTES: &str = "packs/pack-notes/src/declaration.rs";
pub const OWN: &str = "packs/pack-notes/src/tests.rs";
pub const CALLER: &str = "packs/pack-notes/tests/notes/notes_read_row_key.rs";
pub const BRIEF: &str = "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::BRIEF_VIEW)";
pub const CHANGED: &str = "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::NOTE_STATE)";

impl Repo {
    pub fn add_purpose(&self) {
        self.edit(
            NOTES,
            "d.body = BodyForm::Compiled;",
            "d.body = BodyForm::Compiled;\n    d.words.purposes.push(Name::new(\"notes.lane_a\"));",
        );
    }

    pub fn check_notes(&self, stamp: &Value, notes: &Declaration, caller: &str) {
        let pin = stamp["caller_pins"][CALLER].as_str().unwrap();
        holds(std::slice::from_ref(notes), pin);
        assert_eq!(stamp["caller_pins"], json!({(CALLER): pin}));
        assert!(self.read(OWN).contains(pin));
        let old = pin_line(&[pack_notes::declaration()]);
        assert_ne!(old, pin);
        assert_eq!(self.read(CALLER), caller.replace(&old, pin));
        let v = notes.version;
        assert!(self.read(NOTES).contains(&format!(
            "Version::new({}, {}, {})",
            v.major, v.minor, v.patch
        )));
    }

    pub fn both_orders(&self, a: &str, b: &str, first: Value, second: Value) -> [Value; 2] {
        let forward = self.prepare(&[a, b], json!([first, second]));
        assert_eq!(forward, self.prepare(&[a, b], json!([first, second])));
        let reverse = self.prepare(&[b, a], json!([second, first]));
        for key in ["tree", "generated_diff", "caller_pins"] {
            assert_eq!(forward[key], reverse[key], "{key}");
        }
        [forward, reverse]
    }
}
