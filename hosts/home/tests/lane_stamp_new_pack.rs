//! A pack's first stamp installs the measured pin without bumping its starter version.
//! Callers may reserve one copy. Packs containing forms alone get no stamp.

#[path = "lane/repo.rs"]
mod repo;
#[path = "lane/stamp.rs"]
mod stamp;

use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, Version};
use repo::{Repo, pin_line, probe, run};
use serde_json::{Value, json};
use stamp::refused;
use std::fs;
use std::process::Command;

const FERN: &str = "packs/pack-fern/src/lib.rs";
const TESTS: &str = "packs/pack-fern/src/tests.rs";
const ROOT_TESTS: &str = "#[cfg(test)]\nmod tests;\n";
const VERSION: &str = "pub const VERSION: Version = Version::new(0, 1, 0);";
const UNUSED: &str =
    "use core_pack_api::Version;\n\npub const VERSION: Version = Version::new(0, 1, 0);\n";
const PIN_TEST: &str = "tests::declaration_pin";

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

fn moss(repo: &Repo, manifest: &str) {
    let cargo = manifest
        .replace("pack-fern", "pack-moss")
        .replace("core-pack-api = { workspace = true }\n", "");
    repo.write("packs/pack-moss/Cargo.toml", &cargo);
    repo.write("packs/pack-moss/src/lib.rs", "pub mod forms;\n");
    repo.write(
        "packs/pack-moss/src/forms.rs",
        "#[derive(Clone, Debug, PartialEq, Eq)]\npub struct Frond {\n    pub blades: u32,\n}\n",
    );
}

fn lichen_pack(repo: &Repo) {
    repo.write(
        "packs/pack-lichen/Cargo.toml",
        &FERN_CARGO.replace("pack-fern", "pack-lichen"),
    );
    repo.write("packs/pack-lichen/src/lib.rs", LICHEN_LIB);
    repo.write("packs/pack-lichen/src/tests.rs", LICHEN_TESTS);
}

fn grow(repo: &Repo) {
    repo.edit(FERN, "d.words.purposes.push(Name::new(\"fern.count\"));",
        "d.words.purposes.push(Name::new(\"fern.count\"));\n    d.words.purposes.push(Name::new(\"fern.grow\"));");
}

impl Repo {
    fn with_origin() -> Self {
        let repo = Self::new();
        let remote = repo.remote.path().to_str().unwrap();
        run(Command::new("git").args(["init", "-q", "--bare", "-b", "shared", remote]));
        repo.git(&["remote", "add", "origin", remote]);
        repo.git(&["push", "-q", "origin", "shared"]);
        repo
    }

    fn fern(&self, src: &str) {
        self.write("packs/pack-fern/Cargo.toml", FERN_CARGO);
        self.write(FERN, src);
    }

    fn birth(&self, src: &str, files: &[(&str, &str)]) -> String {
        self.hand_in(|repo| {
            repo.fern(src);
            for &(path, text) in files {
                repo.write(path, text);
            }
        })
    }

    fn stamp_fern(&self, hand: &str) -> Value {
        let stamp = self.prepare(&[hand], json!([{"pack-fern":"adds"}]));
        self.replay(&[hand], &stamp);
        stamp
    }

    fn cargo_test(&self, package: &str, target: &[&str], case: &str) {
        // These direct Cargo calls must share day_stamp's lock across checkouts.
        // Clean the synthetic pack inside the lock before testing so a newer
        // build of the same pack name from another concurrent checkout sharing
        // CARGO_TARGET_DIR cannot satisfy Cargo's mtime fingerprint with stale tests.
        let target_dir = probe::target();
        fs::create_dir_all(&target_dir).unwrap();
        let lock = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(target_dir.join("lane-stamp.lock"))
            .unwrap();
        lock.lock().unwrap();
        run(probe::command("cargo")
            .current_dir(self.local.path())
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TERM_COLOR", "never")
            .args(["clean", "--offline", "-p", package]));
        let out = run(probe::command("cargo")
            .current_dir(self.local.path())
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TERM_COLOR", "never")
            .args(["test", "--offline", "-p", package])
            .args(target)
            .args(["--", "--exact", case]));
        assert!(out.contains("test result: ok. 1 passed;"), "{out}");
    }

    fn check_caller(&self, stamp: &Value, caller: &str, expected: &Declaration) {
        let pin = stamp["caller_pins"][FERN_CALLER_PATH].as_str().unwrap();
        repo::holds(std::slice::from_ref(expected), pin);
        assert_eq!(stamp["caller_pins"], json!({(FERN_CALLER_PATH): pin}));
        assert_eq!(
            self.read(FERN_CALLER_PATH),
            caller.replace("pending:pack-fern", pin)
        );
    }
}

fn version_in(text: &str) -> Version {
    let (_, rest) = text.split_once("Version::new(").unwrap();
    let (version, _) = rest.split_once(')').unwrap();
    let mut nums = version.split(',').map(|n| n.trim().parse().unwrap());
    Version::new(
        nums.next().unwrap(),
        nums.next().unwrap(),
        nums.next().unwrap(),
    )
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

#[test]
fn lane_piece() {
    let repo = Repo::with_origin();
    let starter = version_in(FERN_LIB);
    let birth = repo.hand_in(|r| {
        r.fern(FERN_LIB);
        r.write(FERN_CALLER_PATH, FERN_CALLER);
        lichen_pack(r);
    });
    let grown = repo.hand_in_on(&birth, grow);
    let births = json!({"pack-fern": "adds", "pack-lichen": "adds"});
    refused(&repo.prepare(&[&birth], json!([{}])));
    let supplied = repo.birth(FERN_LIB, &[(TESTS,
        "#[test]\nfn declaration_pin() {\n    declaration_pin::holds(&[crate::declaration()], \"pending\");\n}\n")]);
    refused(&repo.prepare(&[&supplied], json!([{"pack-fern": "adds"}])));

    let plain = repo.hand_in(|r| moss(r, FERN_CARGO));
    let stamp = repo.prepare(&[&plain], json!([{}]));
    assert_eq!(
        stamp["tree"],
        repo.git(&["rev-parse", &format!("{plain}^{{tree}}")]),
        "{stamp}"
    );
    assert_eq!(stamp["generated_diff"], "");
    assert_eq!(stamp["caller_pins"], json!({}));
    repo.replay(&[&plain], &stamp);

    repo.git(&["reset", "--hard", "-q"]);
    repo.write("staged-note.md", "Staged in the caller.\n");
    repo.git(&["add", "--", "staged-note.md"]);
    repo.write("caller-note.md", "Untracked in the caller.\n");
    repo.write("packs/pack-notes/src/declaration.rs", "not Rust\n");
    let first = repo.prepare(&[&birth], json!([births]));
    assert_eq!(first, repo.prepare(&[&birth], json!([births])));
    assert_eq!(repo.read("caller-note.md"), "Untracked in the caller.\n");
    assert!(
        repo.git(&["status", "--porcelain"])
            .contains("staged-note.md")
    );

    let lichen_pin = pin_line(&lichen(starter));
    let mut raised = starter;
    raised.patch += 1;
    for (hands, stamp, version) in [
        (vec![birth.as_str()], first, starter),
        (
            vec![birth.as_str(), grown.as_str()],
            repo.prepare(&[&birth, &grown], json!([births, {"pack-fern":"adds"}])),
            raised,
        ),
    ] {
        repo.replay(&hands, &stamp);
        let expected = fern(version, version == raised);
        repo.check_caller(&stamp, FERN_CALLER, &expected);
        let fern_pin = pin_line(&[expected]);
        let lib = repo.read(FERN);
        assert_eq!(version_in(&lib), version);
        assert_eq!(lib.matches("mod tests;").count(), 1);
        let tests = repo.read(TESTS);
        assert_eq!(tests.matches("fn declaration_pin").count(), 1);
        for part in [
            "declaration_pin::holds",
            "&[crate::declaration()]",
            &fern_pin,
            "#[path = \"../../declaration_pin.rs\"]",
        ] {
            assert!(tests.contains(part), "{part}: {tests}");
        }
        assert_eq!(repo.read("packs/pack-lichen/src/lib.rs"), LICHEN_LIB);
        let lichen_tests = repo.read("packs/pack-lichen/src/tests.rs");
        assert!(lichen_tests.starts_with(LICHEN_TESTS));
        assert_eq!(lichen_tests.matches("fn declaration_pin").count(), 1);
        assert!(lichen_tests.contains("&crate::declarations()"));
        assert!(lichen_tests.contains(&lichen_pin));
        repo.cargo_test("pack-fern", &["--lib"], PIN_TEST);
        repo.cargo_test("pack-fern", &["--test", "fern_pin"], "copy_matches");
        if version == starter {
            assert!(lib.starts_with(FERN_LIB));
            repo.cargo_test("pack-lichen", &["--lib"], PIN_TEST);
        }
    }
}

#[test]
fn lane_stamp_hold_regressions() {
    let repo = Repo::with_origin();
    let copy = "hosts/home/tests/copy.rs";
    repo.write(copy, "#[test]\nfn copy_present() {}\n");
    repo.write(
        "tracked.txt",
        "keep\n-- declaration_pin::holds(removed);\nkeep again\n",
    );
    repo.commit();

    let unlinked = FERN_LIB
        .replace(VERSION, "")
        .replace("PACK, VERSION", "PACK, Version::new(0, 1, 0)");
    let linked = format!("{FERN_LIB}\n{ROOT_TESTS}");
    let doubled =
        "const PIN: &str = \"pending:pack-fern\"; const PIN_LINE: &str = \"pending:pack-fern\";\n";
    for (lib, path, source) in [
        (unlinked.as_str(), "packs/pack-fern/src/unused.rs", UNUSED),
        (FERN_LIB, "packs/pack-fern/tests/extra.rs", UNUSED),
        (
            &linked,
            "packs/pack-fern/src/tests/mod.rs",
            "#[test]\nfn in_module() {}\n",
        ),
        (FERN_LIB, "hosts/home/tests/two_pending.rs", doubled),
    ] {
        let hand = repo.birth(lib, &[(path, source)]);
        refused(&repo.prepare(&[&hand], json!([{"pack-fern":"adds"}])));
    }
    let deleted = repo.hand_in(|r| fs::remove_file(r.path(copy)).unwrap());
    let recreated = repo.hand_in_on(&deleted, |r| {
        r.fern(FERN_LIB);
        r.write(copy, "const PIN: &str = \"pending:pack-fern\";\n\n#[test]\nfn copy_present() {\n    assert!(!PIN.is_empty());\n}\n");
    });
    refused(&repo.prepare(&[&deleted, &recreated], json!([{}, {"pack-fern":"adds"}])));

    let fern_birth = repo.birth(FERN_LIB, &[]);
    let cross = repo.hand_in_on(&fern_birth, |r| {
        lichen_pack(r);
        r.write(
            "hosts/home/tests/cross_pending.rs",
            "const PIN: &str = \"pending:pack-fern\";\n",
        );
    });
    refused(&repo.prepare(
        &[&fern_birth, &cross],
        json!([{"pack-fern":"adds"}, {"pack-lichen":"adds"}]),
    ));
    let removed =
        repo.hand_in(|r| r.edit("tracked.txt", "-- declaration_pin::holds(removed);\n", ""));
    refused(&repo.prepare(&[&removed], json!([{}])));

    let commented = FERN_CARGO
        .replace("\"pack-fern\"", "'pack-fern'")
        .replace(".workspace = true", ".workspace = true # inherited");
    let ordinary = "// See declaration_pin.rs for the format.\n\n#[test]\nfn ordinary_present() {\n    let _ = crate::declaration();\n}\n";
    let hand = repo.hand_in(|r| {
        r.write("packs/pack-fern/Cargo.toml", &commented);
        r.write(FERN, FERN_LIB);
        r.write(TESTS, ordinary);
        moss(r, &commented);
    });
    repo.stamp_fern(&hand);
    let tests = repo.read(TESTS);
    assert!(tests.starts_with(ordinary));
    assert_eq!(tests.matches("fn declaration_pin").count(), 1);
    for test in [PIN_TEST, "tests::ordinary_present"] {
        repo.cargo_test("pack-fern", &["--lib"], test);
    }
}

#[test]
fn nested_test_modules_never_replace_the_root_pin_check() {
    let repo = Repo::with_origin();
    let pin = pin_line(&[fern(version_in(FERN_LIB), false)]);
    let nested = |name: &str| format!("\nmod {name} {{\n    #[cfg(test)]\n    mod tests;\n}}\n");
    let one = FERN_LIB.to_owned() + &nested("detail");
    let two = FERN_LIB.to_owned() + &nested("alpha") + &nested("beta");
    let same_line = format!("{} #[cfg(test)] mod tests;\n", FERN_LIB.trim_end());
    let commented = format!(
        "{FERN_LIB}\n#[cfg(test)]\n// See declaration_pin.rs for the format.\nmod tests;\n"
    );
    for (lib, modules, root) in [
        (one.clone(), &["detail"][..], None),
        (format!("{one}\n{ROOT_TESTS}"), &["detail"], Some("root")),
        (two, &["alpha", "beta"], None),
        (same_line, &[], Some("same_line")),
        (commented, &[], Some("commented_link")),
    ] {
        let hand = repo.hand_in(|r| {
            r.fern(&lib);
            for name in modules {
                r.write(
                    &format!("packs/pack-fern/src/{name}/tests.rs"),
                    &format!("#[test]\nfn {name}_present() {{}}\n"),
                );
            }
            if let Some(name) = root {
                r.write(TESTS, &format!("#[test]\nfn {name}_present() {{}}\n"));
            }
        });
        repo.stamp_fern(&hand);
        let linked = repo.read(FERN);
        let tests = repo.read(TESTS);
        if let Some(name) = root {
            assert_eq!(linked, lib);
            assert!(tests.starts_with(&format!("#[test]\nfn {name}_present() {{}}\n")));
        } else {
            assert!(linked.starts_with(&lib) && linked.ends_with(ROOT_TESTS));
        }
        assert_eq!(linked.matches("mod tests;").count(), modules.len() + 1);
        assert!(tests.contains(&pin));
        repo.cargo_test("pack-fern", &["--lib"], PIN_TEST);
    }
}

#[test]
fn lane_stamp_hold_2_regressions() {
    let repo = Repo::with_origin();
    let starter = version_in(FERN_LIB);
    let first = fern(starter, false);
    repo.write(
        "tracked_ff.txt",
        "keep\x0cstill\ndeclaration_pin::holds(removed);\n",
    );
    let base = repo.commit();

    // An unused VERSION must not mask a declaration borrowing another pack's version.
    let manifest = FERN_CARGO.replace("pack-fern", "pack-lichen")
        + "pack-fern = { path = \"../pack-fern\" }\n";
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
        r.fern(FERN_LIB);
        r.write("packs/pack-lichen/Cargo.toml", &manifest);
        r.write("packs/pack-lichen/src/lib.rs", delegated_lib);
        r.write("packs/pack-lichen/src/unused.rs", UNUSED);
    });
    refused(&repo.prepare(
        &[&delegated],
        json!([{"pack-fern":"adds", "pack-lichen":"adds"}]),
    ));
    let spaced_caller = FERN_CALLER
        .replace(
            "const PIN: &str = \"pending:pack-fern\";",
            "const PIN_LINE: &str = \"pending:pack-fern\" ;",
        )
        .replace("assert_eq!(line, PIN);", "assert_eq!(line, PIN_LINE);");
    let spaced = repo.birth(FERN_LIB, &[(FERN_CALLER_PATH, &spaced_caller)]);
    repo.check_caller(&repo.stamp_fern(&spaced), &spaced_caller, &first);
    let two = "const PIN: &str = \"pending:pack-fern\";\nconst PIN_LINE: &str = \"pending:pack-fern\" ;\n";
    let two_spaced = repo.birth(FERN_LIB, &[("hosts/home/tests/two_spaced_pending.rs", two)]);
    refused(&repo.prepare(&[&two_spaced], json!([{"pack-fern":"adds"}])));
    let same_line_caller = format!(
        "use pack_fern::declaration; const PIN: &str = \"pending:pack-fern\";\n{}",
        FERN_CALLER
            .strip_prefix("const PIN: &str = \"pending:pack-fern\";\n")
            .unwrap()
            .replace("pack_fern::declaration()", "declaration()")
    );
    let birth = repo.birth(FERN_LIB, &[(FERN_CALLER_PATH, &same_line_caller)]);
    repo.check_caller(&repo.stamp_fern(&birth), &same_line_caller, &first);
    repo.git(&["commit", "-qm", "land same-line caller"]);
    let hand = repo.hand_in(grow);
    let mut raised = starter;
    raised.patch += 1;
    let grown = fern(raised, true);
    repo.check_caller(&repo.stamp_fern(&hand), &same_line_caller, &grown);
    repo.cargo_test("pack-fern", &["--test", "fern_pin"], "copy_matches");
    repo.git(&["reset", "--hard", "-q", &base]);

    let ff_delete = repo.hand_in(|r| {
        r.edit(
            "tracked_ff.txt",
            "declaration_pin::holds(removed);\n",
            "replacement\n",
        )
    });
    refused(&repo.prepare(&[&ff_delete], json!([{}])));
    let helper = repo.hand_in(|r| {
        let path = "packs/declaration_pin.rs";
        r.write(path, &(r.read(path) + "// A hand edit.\n"));
    });
    refused(&repo.prepare(&[&helper], json!([{}])));
}
