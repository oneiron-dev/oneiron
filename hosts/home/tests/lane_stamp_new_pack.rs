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

struct Repo(tempfile::TempDir, tempfile::TempDir);

impl Repo {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let repo = Self(tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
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
        let head = repo.git(&["symbolic-ref", "HEAD"]);
        let branch = head.strip_prefix("refs/heads/").unwrap().to_owned();
        let origin = repo.remote_path();
        run(
            Command::new("git")
                .args(["init", "-q", "--bare", "-b", &branch])
                .arg(&origin),
            "",
        );
        repo.git(&["remote", "add", "origin", origin.to_str().unwrap()]);
        repo.git(&["push", "-q", "origin", &branch]);
        repo
    }

    fn remote_path(&self) -> PathBuf {
        self.1.path().join("origin.git")
    }

    fn remote_git(&self, args: &[&str]) -> String {
        run(
            Command::new("git")
                .arg("--git-dir")
                .arg(self.remote_path())
                .args(args),
            "",
        )
        .trim_end()
        .to_owned()
    }

    fn refs_and_head(&self) -> (String, String, String, String, Vec<u8>, Vec<u8>) {
        (
            self.git(&["for-each-ref"]),
            self.remote_git(&["for-each-ref"]),
            self.git(&["symbolic-ref", "HEAD"]),
            self.remote_git(&["symbolic-ref", "HEAD"]),
            fs::read(self.path(".git/HEAD")).unwrap(),
            fs::read(self.remote_path().join("HEAD")).unwrap(),
        )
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
        let refs_before = self.refs_and_head();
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
        assert_eq!(self.refs_and_head(), refs_before);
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
    let no_diff = match stamp.get("generated_diff") {
        None | Some(Value::Null) => true,
        Some(Value::String(diff)) => diff.is_empty(),
        Some(_) => false,
    };
    let no_callers = match stamp.get("caller_pins") {
        None | Some(Value::Null) => true,
        Some(Value::Object(pins)) => pins.is_empty(),
        Some(_) => false,
    };
    assert!(
        stamp["conflict"] == true
            && stamp.get("tree").is_none()
            && !reason.is_empty()
            && no_diff
            && no_callers,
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

#[test]
fn lane_stamp_hold_regressions() {
    let repo = Repo::new();
    repo.git(&["reset", "--hard", "-q"]);
    repo.write(
        "hosts/home/tests/copy.rs",
        "#[test]\nfn copy_present() {}\n",
    );
    repo.write(
        "tracked.txt",
        "keep\n-- declaration_pin::holds(removed);\nkeep again\n",
    );
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "augmented base"]);

    // (1) An unlinked VERSION slot does not drive declaration().
    let unlinked_lib = r#"//! A fern counter.

use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, Version};

pub const PACK: Name = Name::new("fern");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.words.purposes.push(Name::new("fern.count"));
    d
}
"#;
    let unlinked = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", unlinked_lib);
        r.write(
            "packs/pack-fern/src/unused.rs",
            "use core_pack_api::Version;\n\npub const VERSION: Version = Version::new(0, 1, 0);\n",
        );
    });
    refused(&repo.prepare(&[&unlinked], json!([{"pack-fern": "adds"}])));

    // (2) A second VERSION outside src/ is not the checked starter slot.
    let extra_version = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(
            "packs/pack-fern/tests/extra.rs",
            "use core_pack_api::Version;\n\npub const VERSION: Version = Version::new(0, 1, 0);\n",
        );
    });
    refused(&repo.prepare(&[&extra_version], json!([{"pack-fern": "adds"}])));

    // (3a) A directory test module is refused instead of colliding with tests.rs.
    let module_lib = format!("{FERN_LIB}\n#[cfg(test)]\nmod tests;\n");
    let directory_module = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &module_lib);
        r.write(
            "packs/pack-fern/src/tests/mod.rs",
            "#[test]\nfn in_module() {}\n",
        );
    });
    refused(&repo.prepare(&[&directory_module], json!([{"pack-fern": "adds"}])));

    // (3b) A nested test module does not count as the crate-root link.
    let nested_lib = format!("{FERN_LIB}\nmod detail {{\n    #[cfg(test)]\n    mod tests;\n}}\n");
    let nested = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &nested_lib);
        r.write(
            "packs/pack-fern/src/detail/tests.rs",
            "#[test]\nfn detail_present() {}\n",
        );
    });
    let nested_stamp = repo.prepare(&[&nested], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&nested], &nested_stamp);
    let nested_lib_text = repo.read("packs/pack-fern/src/lib.rs");
    assert_eq!(nested_lib_text.matches("mod tests;").count(), 2);
    assert!(nested_lib_text.ends_with("#[cfg(test)]\nmod tests;\n"));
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

    // (4) Two pending reservations on one line are ambiguous.
    let two_pending = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(
            "hosts/home/tests/two_pending.rs",
            "const PIN: &str = \"pending:pack-fern\"; const PIN_LINE: &str = \"pending:pack-fern\";\n",
        );
    });
    refused(&repo.prepare(&[&two_pending], json!([{"pack-fern": "adds"}])));

    // (5a) A file that existed at the base cannot reappear as a new caller.
    let deleted = repo.hand_in(|r| {
        fs::remove_file(r.path("hosts/home/tests/copy.rs")).unwrap();
    });
    let recreated = repo.hand_in_on(&deleted, |r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(
            "hosts/home/tests/copy.rs",
            "const PIN: &str = \"pending:pack-fern\";\n\n#[test]\nfn copy_present() {\n    assert!(!PIN.is_empty());\n}\n",
        );
    });
    refused(&repo.prepare(&[&deleted, &recreated], json!([{}, {"pack-fern": "adds"}])));

    // (5b) A reservation must name a pack born in its own hand-in.
    let fern_birth = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
    });
    let cross_reservation = repo.hand_in_on(&fern_birth, |r| {
        r.write("packs/pack-lichen/Cargo.toml", LICHEN_CARGO);
        r.write("packs/pack-lichen/src/lib.rs", LICHEN_LIB);
        r.write("packs/pack-lichen/src/tests.rs", LICHEN_TESTS);
        r.write(
            "hosts/home/tests/cross_pending.rs",
            "const PIN: &str = \"pending:pack-fern\";\n",
        );
    });
    refused(&repo.prepare(
        &[&fern_birth, &cross_reservation],
        json!([{"pack-fern": "adds"}, {"pack-lichen": "adds"}]),
    ));

    // (6) A removed protected line inside a hunk is not a diff file header.
    let removed_protected = repo.hand_in(|r| {
        r.edit("tracked.txt", "-- declaration_pin::holds(removed);\n", "");
    });
    refused(&repo.prepare(&[&removed_protected], json!([{}])));

    // (7) TOML literal strings and comments, and a comment naming the
    // helper file in an ordinary tests.rs, are accepted.
    let fern_cargo = r#"[package]
name = 'pack-fern'
version.workspace = true # inherited
edition.workspace = true # inherited
publish = false

[dependencies]
core-pack-api = { workspace = true }
"#;
    let moss_cargo = r#"[package]
name = 'pack-moss'
version.workspace = true # inherited
edition.workspace = true # inherited
publish = false

[dependencies]
"#;
    let ordinary_tests = r#"// See declaration_pin.rs for the format.

#[test]
fn ordinary_present() {
    let _ = crate::declaration();
}
"#;
    let commented = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", fern_cargo);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write("packs/pack-fern/src/tests.rs", ordinary_tests);
        r.write("packs/pack-moss/Cargo.toml", moss_cargo);
        r.write("packs/pack-moss/src/lib.rs", "pub mod forms;\n");
        r.write(
            "packs/pack-moss/src/forms.rs",
            "#[derive(Clone, Debug, PartialEq, Eq)]\npub struct Frond {\n    pub blades: u32,\n}\n",
        );
    });
    let commented_stamp = repo.prepare(&[&commented], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&commented], &commented_stamp);
    let fern_tests = repo.read("packs/pack-fern/src/tests.rs");
    assert!(fern_tests.starts_with(ordinary_tests));
    assert_eq!(fern_tests.matches("fn declaration_pin").count(), 1);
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
        "--lib",
        "--",
        "--exact",
        "tests::ordinary_present",
    ]);
}

#[test]
fn lane_stamp_hold_2_regressions() {
    let repo = Repo::new();
    let starter = version_in(FERN_LIB);
    let fern_pin = pin_line(&[fern(starter, false)]);
    repo.git(&["reset", "--hard", "-q"]);
    repo.write(
        "tracked_ff.txt",
        "keep\x0cstill\ndeclaration_pin::holds(removed);\n",
    );
    repo.git(&["add", "-A"]);
    repo.git(&["commit", "-qm", "form-feed base"]);
    let base = repo.git(&["rev-parse", "HEAD"]);

    // (1) Each newly born pack's VERSION slot is proved independently, so an
    // unlinked VERSION in a second pack that delegates to another born pack's
    // VERSION is refused instead of falsely passing.
    let delegated_cargo = r#"[package]
name = "pack-lichen"
version.workspace = true
edition.workspace = true
publish = false

[dependencies]
core-pack-api = { workspace = true }
pack-fern = { path = "../pack-fern" }
"#;
    let delegated_lib = r#"//! A lichen declaration that borrows another pack's VERSION.

use core_pack_api::Declaration;
use core_pack_api::base::register::Name;

pub const PACK: Name = Name::new("lichen");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, pack_fern::VERSION);
    d.words.purposes.push(Name::new("lichen.spread"));
    d
}
"#;
    let delegated = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write("packs/pack-lichen/Cargo.toml", delegated_cargo);
        r.write("packs/pack-lichen/src/lib.rs", delegated_lib);
        r.write(
            "packs/pack-lichen/src/unused.rs",
            "use core_pack_api::Version;\n\npub const VERSION: Version = Version::new(0, 1, 0);\n",
        );
    });
    refused(&repo.prepare(
        &[&delegated],
        json!([{"pack-fern": "adds", "pack-lichen": "adds"}]),
    ));

    // (2a) Nested #[cfg(test)] mod tests; beside a normal crate-root link is
    // not miscounted as a second root link.
    let nested_with_root_lib = format!(
        "{FERN_LIB}\nmod detail {{\n    #[cfg(test)]\n    mod tests;\n}}\n\n#[cfg(test)]\nmod tests;\n"
    );
    let root_tests = "#[test]\nfn root_present() {}\n";
    let nested_with_root = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &nested_with_root_lib);
        r.write(
            "packs/pack-fern/src/detail/tests.rs",
            "#[test]\nfn detail_present() {}\n",
        );
        r.write("packs/pack-fern/src/tests.rs", root_tests);
    });
    let nested_with_root_stamp = repo.prepare(&[&nested_with_root], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&nested_with_root], &nested_with_root_stamp);
    assert_eq!(
        repo.read("packs/pack-fern/src/lib.rs"),
        nested_with_root_lib
    );
    let fern_tests = repo.read("packs/pack-fern/src/tests.rs");
    assert!(fern_tests.starts_with(root_tests));
    assert!(fern_tests.contains(&fern_pin));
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

    // (2b) Multiple nested #[cfg(test)] mod tests; modules without a root link
    // do not block appending the missing crate-root link.
    let multi_nested_lib = format!(
        "{FERN_LIB}\nmod alpha {{\n    #[cfg(test)]\n    mod tests;\n}}\n\nmod beta {{\n    #[cfg(test)]\n    mod tests;\n}}\n"
    );
    let multi_nested = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &multi_nested_lib);
        r.write(
            "packs/pack-fern/src/alpha/tests.rs",
            "#[test]\nfn alpha_present() {}\n",
        );
        r.write(
            "packs/pack-fern/src/beta/tests.rs",
            "#[test]\nfn beta_present() {}\n",
        );
    });
    let multi_nested_stamp = repo.prepare(&[&multi_nested], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&multi_nested], &multi_nested_stamp);
    let multi_nested_text = repo.read("packs/pack-fern/src/lib.rs");
    assert_eq!(multi_nested_text.matches("mod tests;").count(), 3);
    assert!(multi_nested_text.ends_with("#[cfg(test)]\nmod tests;\n"));
    assert!(
        repo.read("packs/pack-fern/src/tests.rs")
            .contains(&fern_pin)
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

    // (3) A crate-root #[cfg(test)] mod tests; after another item on the same
    // line is recognized without appending a duplicate root link.
    let same_line_lib = format!(
        "{}}} #[cfg(test)] mod tests;\n",
        FERN_LIB.strip_suffix("}\n").unwrap()
    );
    let same_line_tests = "#[test]\nfn same_line_present() {}\n";
    let same_line = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &same_line_lib);
        r.write("packs/pack-fern/src/tests.rs", same_line_tests);
    });
    let same_line_stamp = repo.prepare(&[&same_line], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&same_line], &same_line_stamp);
    assert_eq!(repo.read("packs/pack-fern/src/lib.rs"), same_line_lib);
    assert!(
        repo.read("packs/pack-fern/src/tests.rs")
            .contains(&fern_pin)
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

    // (4) Optional whitespace before ';' in a pending reservation is recognized
    // both for stamping and for ambiguity refusal.
    let spaced_caller = FERN_CALLER
        .replace(
            "const PIN: &str = \"pending:pack-fern\";",
            "const PIN_LINE: &str = \"pending:pack-fern\" ;",
        )
        .replace("assert_eq!(line, PIN);", "assert_eq!(line, PIN_LINE);");
    let spaced_pending = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(FERN_CALLER_PATH, &spaced_caller);
    });
    let spaced_stamp = repo.prepare(&[&spaced_pending], json!([{"pack-fern": "adds"}]));
    assert_eq!(
        spaced_stamp["caller_pins"],
        json!({(FERN_CALLER_PATH): fern_pin})
    );
    repo.replay(&[&spaced_pending], &spaced_stamp);
    assert_eq!(
        repo.read(FERN_CALLER_PATH),
        spaced_caller.replace("pending:pack-fern", &fern_pin)
    );
    let two_spaced = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(
            "hosts/home/tests/two_spaced_pending.rs",
            "const PIN: &str = \"pending:pack-fern\";\nconst PIN_LINE: &str = \"pending:pack-fern\" ;\n",
        );
    });
    refused(&repo.prepare(&[&two_spaced], json!([{"pack-fern": "adds"}])));

    // (5) A non-column-zero same-line const PIN slot stamped from a pending
    // reservation is also recognized and updated by a subsequent repin.
    let same_line_caller = format!(
        "use pack_fern::declaration; const PIN: &str = \"pending:pack-fern\";\n{}",
        FERN_CALLER
            .strip_prefix("const PIN: &str = \"pending:pack-fern\";\n")
            .unwrap()
            .replace("pack_fern::declaration()", "declaration()")
    );
    let same_line_birth = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", FERN_LIB);
        r.write(FERN_CALLER_PATH, &same_line_caller);
    });
    let birth_stamp = repo.prepare(&[&same_line_birth], json!([{"pack-fern": "adds"}]));
    assert_eq!(
        birth_stamp["caller_pins"],
        json!({(FERN_CALLER_PATH): fern_pin})
    );
    repo.replay(&[&same_line_birth], &birth_stamp);
    repo.git(&["commit", "-qm", "land same-line caller"]);
    let grown = repo.hand_in(|r| {
        r.edit(
            "packs/pack-fern/src/lib.rs",
            "d.words.purposes.push(Name::new(\"fern.count\"));",
            "d.words.purposes.push(Name::new(\"fern.count\"));\n    d.words.purposes.push(Name::new(\"fern.grow\"));",
        );
    });
    let repin_stamp = repo.prepare(&[&grown], json!([{"pack-fern": "adds"}]));
    let mut raised = starter;
    raised.patch += 1;
    let raised_pin = pin_line(&[fern(raised, true)]);
    assert_eq!(
        repin_stamp["caller_pins"],
        json!({(FERN_CALLER_PATH): raised_pin})
    );
    repo.replay(&[&grown], &repin_stamp);
    assert_eq!(
        repo.read(FERN_CALLER_PATH),
        same_line_caller.replace("pending:pack-fern", &raised_pin)
    );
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
    repo.git(&["reset", "--hard", "-q", &base]);

    // (6) A form-feed inside a tracked context line does not split a Git hunk
    // line or hide a following protected declaration_pin::holds deletion.
    let ff_delete = repo.hand_in(|r| {
        r.edit(
            "tracked_ff.txt",
            "declaration_pin::holds(removed);\n",
            "replacement\n",
        );
    });
    refused(&repo.prepare(&[&ff_delete], json!([{}])));

    // (7) A comment between #[cfg(test)] and mod tests; mentioning
    // declaration_pin.rs does not falsely trigger "supplied pin".
    let commented_link_lib = format!(
        "{FERN_LIB}\n#[cfg(test)]\n// See declaration_pin.rs for the format.\nmod tests;\n"
    );
    let commented_link_tests = "#[test]\nfn commented_link_present() {}\n";
    let commented_link = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        r.write("packs/pack-fern/src/lib.rs", &commented_link_lib);
        r.write("packs/pack-fern/src/tests.rs", commented_link_tests);
    });
    let commented_link_stamp = repo.prepare(&[&commented_link], json!([{"pack-fern": "adds"}]));
    repo.replay(&[&commented_link], &commented_link_stamp);
    assert_eq!(repo.read("packs/pack-fern/src/lib.rs"), commented_link_lib);
    assert!(
        repo.read("packs/pack-fern/src/tests.rs")
            .contains(&fern_pin)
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
}

#[test]
fn refused_requires_clean_refusal() {
    refused(&json!({"conflict": true, "reason": "clean"}));
    refused(&json!({
        "conflict": true,
        "reason": "clean",
        "generated_diff": null,
        "caller_pins": null
    }));
    refused(&json!({
        "conflict": true,
        "reason": "clean",
        "generated_diff": "",
        "caller_pins": {}
    }));
    for dirty in [
        json!({
            "conflict": true,
            "reason": "dirty diff",
            "generated_diff": "diff --git a/x b/x\n"
        }),
        json!({
            "conflict": true,
            "reason": "dirty caller",
            "caller_pins": {"packs/pack-fern/tests/fern_pin.rs": "0.1.0 0000"}
        }),
        json!({
            "conflict": true,
            "reason": "dirty tree",
            "tree": "0000000000000000000000000000000000000000"
        }),
    ] {
        assert!(
            std::panic::catch_unwind(|| refused(&dirty)).is_err(),
            "expected panic for {dirty}"
        );
    }
}
