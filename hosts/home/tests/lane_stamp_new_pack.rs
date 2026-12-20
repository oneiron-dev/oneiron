//! A new declaring pack is stamped at its birth: its starter VERSION is kept, its pin test is
//! written, and a caller that reserved its copy is given the measured line. A plain forms pack is
//! left unstamped.

use core_pack_api::base::register::Name;
use core_pack_api::{ContentHash, Declaration, Version};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const FERN_CARGO: &str = r#"[package]
name = "pack-fern"
version.workspace = true
edition.workspace = true
publish = false

[dependencies]
core-pack-api = { workspace = true }
"#;
const FERN_LIB: &str = r#"//! A fern counter.

use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, Version};

pub const PACK: Name = Name::new("fern");
pub const VERSION: Version = Version::new(0, 1, 0);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.words.purposes.push(Name::new("fern.count"));
    d
}
"#;
const FERN_CALLER_PATH: &str = "packs/pack-fern/tests/fern_pin.rs";
const FERN_CALLER: &str = r#"const PIN: &str = "pending:pack-fern";

#[test]
fn copy_matches() {
    let declaration = pack_fern::declaration();
    let line = format!(
        "{} {}",
        declaration.version,
        core_pack_api::base::hex::encode(&declaration.content_hash().0)
    );
    assert_eq!(line, PIN);
}
"#;
const LICHEN_CARGO: &str = r#"[package]
name = "pack-lichen"
version.workspace = true
edition.workspace = true
publish = false

[dependencies]
core-pack-api = { workspace = true }
"#;
const LICHEN_LIB: &str = r#"//! Two lichen declarations under one version.

use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, Version};

pub const PACK: Name = Name::new("lichen");
pub const VERSION: Version = Version::new(0, 1, 0);

pub fn declarations() -> Vec<Declaration> {
    let mut spread = Declaration::new(PACK, VERSION);
    spread.words.purposes.push(Name::new("lichen.spread"));
    let mut rock = Declaration::new(Name::new("lichen.rock"), VERSION);
    rock.words.purposes.push(Name::new("lichen.hold"));
    vec![spread, rock]
}

#[cfg(test)]
mod tests;
"#;
const LICHEN_TESTS: &str = r#"use crate::declarations;

#[test]
fn two_are_declared() {
    assert_eq!(declarations().len(), 2);
}
"#;
const MOSS_CARGO: &str = r#"[package]
name = "pack-moss"
version.workspace = true
edition.workspace = true
publish = false

[dependencies]
"#;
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
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let repo = Self(tempfile::tempdir().unwrap());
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

    fn path(&self, file: &str) -> PathBuf {
        self.0.path().join(file)
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.path(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn edit(&self, file: &str, from: &str, to: &str) {
        let text = self.read(file);
        assert_eq!(text.matches(from).count(), 1, "{file}: {from}");
        self.write(file, &text.replace(from, to));
    }

    fn hand_in(&self, change: impl FnOnce(&Repo)) -> String {
        self.git(&["reset", "--hard", "-q"]);
        change(self);
        self.git(&["add", "-A"]);
        let tree = self.git(&["write-tree"]);
        let commit = self.git(&["commit-tree", &tree, "-p", "HEAD", "-m", "hand-in"]);
        self.git(&["reset", "--hard", "-q"]);
        commit
    }

    fn hand_in_on(&self, parent: &str, change: impl FnOnce(&Repo)) -> String {
        let base = self.git(&["rev-parse", "HEAD"]);
        self.git(&["reset", "--hard", "-q", parent]);
        change(self);
        self.git(&["add", "-A"]);
        let tree = self.git(&["write-tree"]);
        let commit = self.git(&["commit-tree", &tree, "-p", parent, "-m", "hand-in"]);
        self.git(&["reset", "--hard", "-q", &base]);
        commit
    }

    fn tree_of(&self, commit: &str) -> String {
        self.git(&["rev-parse", &format!("{commit}^{{tree}}")])
    }

    fn prepare(&self, hands: &[&str], intents: Value) -> Value {
        let base = self.git(&["rev-parse", "HEAD"]);
        let index = self.git(&["write-tree"]);
        let before = self.git(&["diff"]);
        let stamp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_stamp.py");
        let text = run(
            Command::new("nice")
                .current_dir(self.0.path())
                .args(["-n", "19", "python3", "-I", "-B", "-c", DRIVER])
                .arg(stamp)
                .arg(json!([base, hands, intents]).to_string()),
            "",
        );
        assert_eq!(self.git(&["rev-parse", "HEAD"]), base);
        assert_eq!(self.git(&["write-tree"]), index);
        assert_eq!(self.git(&["diff"]), before);
        serde_json::from_str(&text).unwrap()
    }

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

    fn cargo_test(&self, args: &[&str]) {
        let output = run(
            Command::new("cargo")
                .current_dir(self.0.path())
                .env("CARGO_NET_OFFLINE", "true")
                .env("CARGO_TERM_COLOR", "never")
                .args(args),
            "",
        );
        assert!(output.contains("test result: ok. 1 passed;"), "{output}");
    }
}

fn pin_line(declarations: &[Declaration]) -> String {
    let first = declarations.first().unwrap();
    let digest = match declarations {
        [one] => one.content_hash(),
        many => ContentHash::of(
            &many
                .iter()
                .flat_map(|declaration| declaration.content_hash().0)
                .collect::<Vec<u8>>(),
        ),
    };
    format!(
        "{} {}",
        first.version,
        core_pack_api::base::hex::encode(&digest.0)
    )
}

fn version_in(text: &str) -> Version {
    let at = text.find("Version::new(").unwrap() + "Version::new(".len();
    let numbers: Vec<u32> = text[at..]
        .chars()
        .take_while(|c| *c != ')')
        .collect::<String>()
        .split(',')
        .map(|part| part.trim().parse().unwrap())
        .collect();
    Version::new(numbers[0], numbers[1], numbers[2])
}

fn fern(version: Version, grown: bool) -> Declaration {
    let mut declaration = Declaration::new(Name::new("fern"), version);
    declaration.words.purposes.push(Name::new("fern.count"));
    if grown {
        declaration.words.purposes.push(Name::new("fern.grow"));
    }
    declaration
}

fn lichen(version: Version) -> Vec<Declaration> {
    let mut spread = Declaration::new(Name::new("lichen"), version);
    spread.words.purposes.push(Name::new("lichen.spread"));
    let mut rock = Declaration::new(Name::new("lichen.rock"), version);
    rock.words.purposes.push(Name::new("lichen.hold"));
    vec![spread, rock]
}

fn refused(stamp: &Value) {
    let reason = stamp["reason"].as_str().unwrap_or_default();
    assert!(
        stamp["conflict"] == true && stamp.get("tree").is_none() && !reason.is_empty(),
        "{stamp}"
    );
}

#[test]
fn lane_piece() {
    let repo = Repo::new();
    let starter = version_in(FERN_LIB);
    let birth = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(FERN_CALLER_PATH, FERN_CALLER);
        r.write("packs/pack-lichen/Cargo.toml", LICHEN_CARGO);
        r.write("packs/pack-lichen/src/lib.rs", LICHEN_LIB);
        r.write("packs/pack-lichen/src/tests.rs", LICHEN_TESTS);
    });
    let grown = repo.hand_in_on(&birth, |r| {
        r.edit(
            "packs/pack-fern/src/lib.rs",
            "d.words.purposes.push(Name::new(\"fern.count\"));",
            "d.words.purposes.push(Name::new(\"fern.count\"));\n    d.words.purposes.push(Name::new(\"fern.grow\"));",
        );
    });
    let births = json!([{"pack-fern": "adds", "pack-lichen": "adds"}]);
    refused(&repo.prepare(&[&birth], json!([{}])));
    let helper = repo.hand_in(|r| {
        let text = r.read("packs/declaration_pin.rs");
        r.write(
            "packs/declaration_pin.rs",
            &format!("{text}// A hand edit.\n"),
        );
    });
    refused(&repo.prepare(&[&helper], json!([{}])));
    let supplied = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(
            "packs/pack-fern/src/tests.rs",
            "#[test]\nfn declaration_pin() {\n    declaration_pin::holds(&[crate::declaration()], \"pending\");\n}\n",
        );
    });
    refused(&repo.prepare(&[&supplied], json!([{"pack-fern": "adds"}])));

    let plain = repo.hand_in(|r| {
        r.write("packs/pack-moss/Cargo.toml", MOSS_CARGO);
        r.write("packs/pack-moss/src/lib.rs", "pub mod forms;\n");
        r.write(
            "packs/pack-moss/src/forms.rs",
            "#[derive(Clone, Debug, PartialEq, Eq)]\npub struct Frond {\n    pub blades: u32,\n}\n",
        );
    });
    let plain_stamp = repo.prepare(&[&plain], json!([{}]));
    assert_eq!(plain_stamp["tree"], repo.tree_of(&plain), "{plain_stamp}");
    assert_eq!(plain_stamp["generated_diff"], "");
    assert_eq!(plain_stamp["caller_pins"], json!({}));
    repo.replay(&[&plain], &plain_stamp);

    // A staged file, an unstaged edit and an untracked note in the caller do
    // not move while the stamp is prepared.
    repo.git(&["reset", "--hard", "-q"]);
    repo.write("staged-note.md", "Staged in the caller.\n");
    repo.git(&["add", "--", "staged-note.md"]);
    repo.write("caller-note.md", "Untracked in the caller.\n");
    repo.write("packs/pack-notes/src/declaration.rs", "not Rust\n");
    let first = repo.prepare(&[&birth], births.clone());
    assert_eq!(first, repo.prepare(&[&birth], births.clone()));
    assert_eq!(repo.read("caller-note.md"), "Untracked in the caller.\n");
    assert!(
        repo.git(&["status", "--porcelain"])
            .contains("staged-note.md")
    );
    repo.replay(&[&birth], &first);
    let fern_pin = pin_line(&[fern(starter, false)]);
    let lichen_pin = pin_line(&lichen(starter));
    assert_eq!(first["caller_pins"], json!({(FERN_CALLER_PATH): fern_pin}));
    assert_eq!(
        repo.read(FERN_CALLER_PATH),
        FERN_CALLER.replace("pending:pack-fern", &fern_pin)
    );
    let fern_lib = repo.read("packs/pack-fern/src/lib.rs");
    assert_eq!(version_in(&fern_lib), starter);
    assert!(fern_lib.starts_with(FERN_LIB));
    assert_eq!(fern_lib.matches("mod tests;").count(), 1);
    let fern_tests = repo.read("packs/pack-fern/src/tests.rs");
    assert_eq!(fern_tests.matches("fn declaration_pin").count(), 1);
    assert!(fern_tests.contains("declaration_pin::holds"));
    assert!(fern_tests.contains("&[crate::declaration()]"));
    assert!(fern_tests.contains(&fern_pin));
    assert!(fern_tests.contains("#[path = \"../../declaration_pin.rs\"]"));
    assert_eq!(repo.read("packs/pack-lichen/src/lib.rs"), LICHEN_LIB);
    let lichen_tests = repo.read("packs/pack-lichen/src/tests.rs");
    assert!(lichen_tests.starts_with(LICHEN_TESTS));
    assert_eq!(lichen_tests.matches("fn declaration_pin").count(), 1);
    assert!(lichen_tests.contains("&crate::declarations()"));
    assert!(lichen_tests.contains(&lichen_pin));
    repo.cargo_test(&[
        "test",
        "--offline",
        "-p",
        "pack-fern",
        "--lib",
        "--",
        "--exact",
        "tests::declaration_pin",
    ]);
    repo.cargo_test(&[
        "test",
        "--offline",
        "-p",
        "pack-fern",
        "--test",
        "fern_pin",
        "--",
        "--exact",
        "copy_matches",
    ]);
    repo.cargo_test(&[
        "test",
        "--offline",
        "-p",
        "pack-lichen",
        "--lib",
        "--",
        "--exact",
        "tests::declaration_pin",
    ]);

    // A later addition is bumped once from the starter, not once for the
    // birth and again for the addition.
    let later = repo.prepare(&[&birth, &grown], json!([births[0], {"pack-fern": "adds"}]));
    repo.replay(&[&birth, &grown], &later);
    let mut raised = starter;
    raised.patch += 1;
    let raised_pin = pin_line(&[fern(raised, true)]);
    assert_eq!(
        later["caller_pins"],
        json!({(FERN_CALLER_PATH): raised_pin})
    );
    assert_eq!(version_in(&repo.read("packs/pack-fern/src/lib.rs")), raised);
    assert!(
        repo.read("packs/pack-fern/src/tests.rs")
            .contains(&raised_pin)
    );
    assert_eq!(
        repo.read(FERN_CALLER_PATH),
        FERN_CALLER.replace("pending:pack-fern", &raised_pin)
    );
    assert_eq!(
        version_in(&repo.read("packs/pack-lichen/src/lib.rs")),
        starter
    );
    assert!(
        repo.read("packs/pack-lichen/src/tests.rs")
            .contains(&lichen_pin)
    );
    repo.cargo_test(&[
        "test",
        "--offline",
        "-p",
        "pack-fern",
        "--lib",
        "--",
        "--exact",
        "tests::declaration_pin",
    ]);
    repo.cargo_test(&[
        "test",
        "--offline",
        "-p",
        "pack-fern",
        "--test",
        "fern_pin",
        "--",
        "--exact",
        "copy_matches",
    ]);
}
