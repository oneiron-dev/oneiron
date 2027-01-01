//! Merge the same two hand-ins in either order. Build the expected pins from the
//! installed Rust declarations, independently of the scratch build in day_stamp.

#[path = "lane/probe.rs"]
mod probe;

use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, Version};
use host_home as _;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[path = "../../../packs/declaration_pin.rs"]
mod declaration_pin;

const NOTES: &str = "packs/pack-notes/src/declaration.rs";
const OWN: &str = "packs/pack-notes/src/tests.rs";
const CALLER: &str = "packs/pack-notes/tests/notes/notes_read_row_key.rs";
const WIRES: &str = "packs/pack-model-wire/src/declaration.rs";
const WIRE_PIN: &str = "packs/pack-model-wire/src/tests.rs";
const DRIVER: &str = r#"
import importlib.util, json, sys
spec = importlib.util.spec_from_file_location("day_stamp", sys.argv[1])
stamp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(stamp)
json.dump(stamp.prepare(*json.loads(sys.argv[2])), sys.stdout)
"#;

fn run(command: &mut Command, input: &str) -> String {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{command:?}: {result:?}");
    String::from_utf8(result.stdout).unwrap()
}

struct Repo(tempfile::TempDir);

impl Repo {
    fn new(root: &Path) -> Self {
        let repo = Self(tempfile::tempdir().unwrap());
        // The build may be a source snapshot, not a clone. Seed a private
        // repository with the actual workspace used to compile this test.
        run(
            Command::new("cp")
                .current_dir(root)
                .args([
                    "-R",
                    "Cargo.toml",
                    "Cargo.lock",
                    "rust-toolchain.toml",
                    "core",
                    "leaves",
                    "packs",
                    "hosts",
                    "proofs",
                    "import",
                    "workspace-hack",
                ])
                .arg(repo.0.path()),
            "",
        );
        repo.git(&["init", "-q"]);
        repo.git(&["add", "-f", "."]);
        repo.git(&["commit", "-qm", "base"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        run(
            Command::new("git")
                .current_dir(self.0.path())
                .args([
                    "-c",
                    "user.name=Test",
                    "-c",
                    "user.email=test@example.invalid",
                ])
                .args(args),
            "",
        )
        .trim_end()
        .to_owned()
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.path().join(file)).unwrap()
    }

    /// Leave HEAD at the common parent. Only the returned commit carries these edits.
    fn hand_in(&self, edits: &[(&str, &str, &str)]) -> String {
        for &(file, from, to) in edits {
            let original = self.read(file);
            assert_eq!(original.matches(from).count(), 1, "{file}: {from}");
            fs::write(self.0.path().join(file), original.replace(from, to)).unwrap();
        }
        self.git(&["add", "-u"]);
        let tree = self.git(&["write-tree"]);
        let commit = self.git(&["commit-tree", &tree, "-p", "HEAD", "-m", "hand-in"]);
        self.git(&["reset", "--hard", "-q"]);
        commit
    }

    fn prepare(&self, hands: &[&str], intents: Value) -> Value {
        let base = self.git(&["rev-parse", "HEAD"]);
        let index = self.git(&["write-tree"]);
        let before = self.git(&["diff"]);
        let stamp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_stamp.py");
        let text = run(
            probe::command("python3")
                .current_dir(self.0.path())
                .args(["-I", "-B", "-c", DRIVER])
                .arg(stamp)
                .arg(json!([base, hands, intents]).to_string()),
            "",
        );
        assert_eq!(self.git(&["rev-parse", "HEAD"]), base);
        assert_eq!(self.git(&["write-tree"]), index);
        assert_eq!(self.git(&["diff"]), before);
        serde_json::from_str(&text).unwrap()
    }

    /// Cherry-pick without stamping, then apply only the generated patch.
    fn replay(&self, hands: &[&str], stamp: &Value) {
        assert!(stamp["tree"].is_string(), "{stamp}");
        let digest = stamp["check_input_digest"].as_str().unwrap();
        assert_eq!(digest.len(), 64);
        assert!(
            digest
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        self.git(&["reset", "--hard", "-q"]);
        for tip in hands {
            self.git(&["cherry-pick", "-n", tip]);
        }
        let patch = stamp["generated_diff"].as_str().unwrap();
        if !patch.is_empty() {
            run(
                Command::new("git")
                    .current_dir(self.0.path())
                    .args(["apply", "--index"]),
                patch,
            );
        }
        assert_eq!(stamp["tree"], self.git(&["write-tree"]));
    }

    fn check_notes(&self, stamp: &Value, notes: &Declaration) {
        let pin = stamp["caller_pins"][CALLER].as_str().unwrap();
        declaration_pin::holds(std::slice::from_ref(notes), pin);
        assert_eq!(stamp["caller_pins"], json!({(CALLER): pin}));
        assert!(self.read(OWN).contains(pin));
        let old_line = declaration_pin::line(&[pack_notes::declaration()]);
        let caller = include_str!("../../../packs/pack-notes/tests/notes/notes_read_row_key.rs");
        assert_eq!(self.read(CALLER), caller.replace(&old_line, pin));
        let v = notes.version;
        assert!(self.read(NOTES).contains(&format!(
            "Version::new({}, {}, {})",
            v.major, v.minor, v.patch
        )));
    }
}

fn refused(stamp: &Value) {
    assert!(
        stamp["conflict"] == true && stamp["tree"].is_null(),
        "{stamp}"
    );
}

#[test]
fn lane_piece() {
    let repo = Repo::new(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .as_path(),
    );
    let a = repo.hand_in(&[(
        NOTES,
        "d.body = BodyForm::Compiled;",
        "d.body = BodyForm::Compiled;\n    d.words.purposes.push(Name::new(\"notes.lane_a\"));",
    )]);
    let b = repo.hand_in(&[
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
    let shape = repo.hand_in(&[(
        NOTES,
        "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::BRIEF_VIEW)",
        "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::NOTE_STATE)",
    )]);
    let comment = repo.hand_in(&[(
        NOTES,
        "d.kinds = declared_kinds();",
        "d.kinds = declared_kinds(); // same",
    )]);
    let v = pack_notes::declaration().version;
    let version = |patch| format!("Version::new({}, {}, {patch})", v.major, v.minor);
    let manual = repo.hand_in(&[(NOTES, &version(v.patch), &version(v.patch + 1))]);
    let clash = repo.hand_in(&[(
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
    fs::write(repo.0.path().join(NOTES), "not Rust\n").unwrap();
    let forward = repo.prepare(&[&a, &b], json!([one, both]));
    assert_eq!(forward, repo.prepare(&[&a, &b], json!([one, both])));
    let reverse = repo.prepare(&[&b, &a], json!([both, one]));
    assert_eq!(forward["tree"], reverse["tree"]);
    assert_eq!(forward["generated_diff"], reverse["generated_diff"]);
    repo.replay(&[&a, &b], &forward);
    let mut notes = pack_notes::declaration();
    notes.words.purposes.push(Name::new("notes.lane_a"));
    notes.words.receipt_words.push(Name::new("notes.lane_b"));
    notes.version.patch += 1;
    repo.check_notes(&forward, &notes);
    let mut wires = pack_model_wire::declarations();
    for (d, wire) in wires.iter_mut().zip(pack_model_wire::Wire::ALL) {
        d.words.purposes.push(wire.name("lane"));
        d.version.patch += 1;
    }
    assert!(repo.read(WIRE_PIN).contains(&declaration_pin::line(&wires)));
    repo.replay(&[&b, &a], &reverse);
    repo.check_notes(&reverse, &notes);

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
    repo.check_notes(&later, &notes);
}
