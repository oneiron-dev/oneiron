//! Unclaimed or tampered pins must fail. Ordinary edits must replay without any stamp.
use core_pack_api::base::register::Name;
use serde_json::{Value, json};
use std::process::Command;
#[path = "lane/repo.rs"]
mod repo;
use repo::{Repo, pin_line, run};
#[path = "lane/stamp.rs"]
mod stamp;
use stamp::refused;

#[path = "lane/notes.rs"]
mod notes;
use notes::{BRIEF, CALLER, CHANGED, NOTES, OWN};

const LIB: &str = "packs/pack-notes/src/lib.rs";
const MANIFEST: &str = "packs/pack-notes/Cargo.toml";
const BUILD: &str = "packs/pack-notes/build.rs";
const LANE_TEST: &str = "packs/pack-notes/tests/lane_a.rs";
const LENS_COPY: &str = "packs/pack-lens/tests/lens_forms.rs";
const PIN_LINE_COPY: &str = "packs/pack-artifacts/tests/artifacts_forms.rs";
const HELPER: &str = "packs/declaration_pin.rs";
const SHARED: &str = "core/core-pack-api/src/declaration.rs";
const HOST: &str = "hosts/home/src/main.rs";
const CORE: &str = "core/core-gate/src/lib.rs";
const TOOL: &str = "tools/lane/lane_note.md";
const LANE_TEST_TEXT: &str = "//! An ordinary test of the pack, beside its declaration.

#[test]
fn lane_a() {
    assert!(!pack_notes::declaration().verbs.is_empty());
}
";
impl Repo {
    fn append(&self, file: &str, line: &str) {
        let text = self.read(file);
        self.write(file, &format!("{text}{line}\n"));
    }

    /// A hand-in made in the index alone: an entry whose mode the worktree does not hold.
    fn index_hand_in(&self, entry: &[&str]) -> String {
        self.git(&["reset", "--hard", "-q"]);
        self.git(&[&["update-index"], entry].concat());
        self.commit_index()
    }

    fn commit_index(&self) -> String {
        let tree = self.git(&["write-tree"]);
        let commit = self.git(&["commit-tree", &tree, "-p", "HEAD", "-m", "hand-in"]);
        self.git(&["reset", "--hard", "-q"]);
        commit
    }

    fn tree_of(&self, commit: &str) -> String {
        self.git(&["rev-parse", &format!("{commit}^{{tree}}")])
    }

    /// A merge that moved no declaration: no stamp and no pin, the hand-in's own tree.
    #[track_caller]
    fn rejects(&self, change: impl FnOnce(&Repo)) {
        let hand = self.hand_in(change);
        refused(&self.prepare(&[&hand], json!([{}])));
    }

    fn unstamped(&self, hand: &str, stamp: &Value) {
        assert_eq!(stamp["tree"], self.tree_of(hand), "{stamp}");
        assert_eq!(stamp["generated_diff"], "");
        assert_eq!(stamp["caller_pins"], json!({}));
        self.replay(&[hand], stamp);
    }
}

#[test]
fn lane_non_pin_paths() {
    let repo = Repo::new();
    let caller = repo.read(CALLER);
    let one = json!({"pack-notes": "adds"});

    // a host, a core crate that no pack builds on and a tool, with no intent.
    let ordinary = repo.hand_in(|r| {
        r.append(HOST, "// An ordinary edit of the home host.");
        r.append(
            CORE,
            "// An ordinary edit of a core crate that no pack builds on.",
        );
        r.write(TOOL, "An ordinary note beside the lane's tools.\n");
    });
    let first = repo.prepare(&[&ordinary], json!([{}]));
    assert_eq!(first, repo.prepare(&[&ordinary], json!([{}])));
    repo.unstamped(&ordinary, &first);
    // The core crate every declaration is built from, with no declaration moved: every pack is
    // measured, and none is stamped.
    let shared_note = repo.hand_in(|r| {
        r.append(
            SHARED,
            "// An ordinary comment in the crate every pack builds on.",
        )
    });
    let measured = repo.prepare(&[&shared_note], json!([{}]));
    repo.unstamped(&shared_note, &measured);

    // the declaration adds, and an ordinary test file of the pack comes with it.
    let adds = repo.hand_in(|r| {
        r.add_purpose();
        r.write(LANE_TEST, LANE_TEST_TEXT);
    });
    let stamped = repo.prepare(&[&adds], json!([one]));
    assert_ne!(stamped["generated_diff"], "", "{stamped}");
    repo.replay(&[&adds], &stamped);
    let mut notes = pack_notes::declaration();
    notes.words.purposes.push(Name::new("notes.lane_a"));
    notes.version.patch += 1;
    repo.check_notes(&stamped, &notes, &caller);
    assert_eq!(repo.read(LANE_TEST), LANE_TEST_TEXT);

    // a test right in front of the pin test, a note beside a pin's copy, a
    // dev-dependency in the manifest and in the workspace's lockfile (so every pack is
    // measured), a build script.
    let builds = repo.hand_in(|r| {
        r.edit(
            OWN,
            "#[test]\nfn declaration_pin",
            "#[test]\nfn lane_c() {\n    assert!(!declaration().verbs.is_empty());\n}\n\n\
             #[test]\nfn declaration_pin",
        );
        r.append(
            CALLER,
            "// An ordinary note beside the pin's copy, which stays as it is.",
        );
        let lock = r.read("Cargo.lock");
        r.edit(
            MANIFEST,
            "proptest = { workspace = true }\n",
            "proptest = { workspace = true }\ntempfile = { workspace = true }\n",
        );
        run(Command::new("cargo").current_dir(r.local.path()).args([
            "metadata",
            "--offline",
            "--format-version",
            "1",
        ]));
        assert_ne!(
            r.read("Cargo.lock"),
            lock,
            "the lockfile takes the dependency"
        );
        r.write(BUILD, "fn main() {}\n");
    });
    let built = repo.prepare(&[&builds], json!([{"pack-notes": "none"}]));
    repo.unstamped(&builds, &built);

    // what the landing writes, and what keeps a pin checked, stays as it is.
    let v = pack_notes::declaration().version;
    let version = |patch| format!("Version::new({}, {}, {patch})", v.major, v.minor);
    let tests = "#[cfg(test)]\nmod tests;\n";
    let old_pin = pin_line(&[pack_notes::declaration()]);
    let head = repo.git(&["rev-parse", "HEAD"]);
    let link = repo.git(&["hash-object", "-w", "--", CORE]);
    const PIN_TEST: &str = "#[test]\nfn declaration_pin";
    repo.rejects(|r| r.write("VERSION", "0.0.2\n"));
    repo.rejects(|r| {
        r.edit(NOTES, &version(v.patch), &version(v.patch + 1));
        r.write(TOOL, "A version by hand, beside an ordinary note.\n");
    });
    repo.rejects(|r| r.append(HELPER, "// An edit of the pin helper."));
    for (path, before, after) in [
        (
            OWN,
            "&[crate::declaration()],",
            "&[crate::declaration()][..],",
        ),
        (OWN, PIN_TEST, "#[test]\n#[ignore]\nfn declaration_pin"),
        (CALLER, &old_pin, &pin_line(std::slice::from_ref(&notes))),
        (
            PIN_LINE_COPY,
            "const PIN_LINE: &str = \"",
            "const PIN_LINE: &str = \"1",
        ),
        (
            LENS_COPY,
            "    assert_eq!(\n        line,",
            "    assert_ne!(\n        line,",
        ),
        (LIB, tests, "#[cfg(any())]\nmod tests;\n"),
        (LIB, tests, ""),
    ] {
        eprintln!("checking {path}: {before:?} -> {after:?}");
        repo.rejects(|r| r.edit(path, before, after));
    }
    repo.rejects(|r| {
        let own = r.read(OWN);
        let start = own.find(PIN_TEST).unwrap();
        let end = start + own[start..].find("\n}\n").unwrap() + 3;
        r.write(OWN, &format!("{}{}", &own[..start], &own[end..]));
    });
    repo.rejects(|r| r.write(OWN, &format!("#![cfg(any())]\n{}", r.read(OWN))));

    for hand in [
        repo.index_hand_in(&[
            "--add",
            "--cacheinfo",
            &format!("120000,{link},hosts/linked"),
        ]),
        repo.index_hand_in(&[
            "--add",
            "--cacheinfo",
            &format!("160000,{head},hosts/vendored"),
        ]),
        repo.index_hand_in(&["--chmod=+x", NOTES]),
    ] {
        refused(&repo.prepare(&[&hand], json!([{}])));
    }
    let left = repo.hand_in(|r| r.append(HOST, "// One edit of the host's last line."));
    let right = repo.hand_in(|r| r.append(HOST, "// Another edit of the host's last line."));
    refused(&repo.prepare(&[&left, &right], json!([{}, {}])));
    refused(&repo.prepare(&[&adds], json!([{}])));
    let removal = repo.hand_in(|r| {
        r.edit(NOTES, BRIEF, CHANGED);
        r.write(TOOL, "A changed verb, claimed as an addition.\n");
    });
    refused(&repo.prepare(&[&removal], json!([one])));
    // A shared input: every declaration starts from `Declaration::new`, and no intent names one.
    repo.rejects(|r| {
        r.edit(
            SHARED,
            "direct_only: Vec::new(),",
            "direct_only: vec![Name::new(\"lane.shared\")],",
        )
    });

    // both orders, the same stamp twice, a staged and an unstaged change in the caller.
    repo.git(&["reset", "--hard", "-q"]);
    repo.write(TOOL, "Staged in the caller.\n");
    repo.git(&["add", "--", TOOL]);
    repo.write(NOTES, "not Rust\n");
    let [forward, reverse] = repo.both_orders(&adds, &ordinary, one, json!({}));
    for (hands, stamp) in [
        ([&*adds, &*ordinary], forward),
        ([&*ordinary, &*adds], reverse),
    ] {
        repo.replay(&hands, &stamp);
        repo.check_notes(&stamp, &notes, &caller);
        assert_eq!(repo.read(LANE_TEST), LANE_TEST_TEXT);
        assert_eq!(
            repo.read(TOOL),
            "An ordinary note beside the lane's tools.\n"
        );
    }
}

#[test]
fn lane_stamp_fix_hold_regressions() {
    let repo = Repo::new();
    let ordinary = repo.hand_in(|r| {
        r.write(LANE_TEST, &format!("#![cfg(unix)]\n{LANE_TEST_TEXT}"));
        r.write("hosts/home/tests/plain.rs", "#![cfg(test)]\n");
    });
    repo.unstamped(&ordinary, &repo.prepare(&[&ordinary], json!([{}])));

    let smoke = repo.hand_in(|r| {
        r.edit(
            OWN,
            "#[test]\nfn declaration_pin",
            r##"#[test]
fn markers() { let _ = ("/*{", '{', r#"//{ " /*"#); /* nested /* { */ */ } // {
#[test]
fn smoke() {}
#[test]
fn declaration_pin"##,
        );
    });
    repo.unstamped(&smoke, &repo.prepare(&[&smoke], json!([{}])));

    let ignore = repo.hand_in(|r| r.write("tools/.gitignore", "local-output\n"));
    repo.unstamped(&ignore, &repo.prepare(&[&ignore], json!([{}])));
    for path in [".gitignore", "tools/.gitattributes", ".cargo/config.toml"] {
        repo.rejects(|r| r.write(path, "# control\n"));
    }

    repo.rejects(|r| {
        r.edit(
            LIB,
            "#[cfg(test)]\nmod tests;",
            "/* outer /* inner */\n#[cfg(test)]\nmod tests;\n*/",
        );
    });
    repo.rejects(|r| {
        r.edit(
            OWN,
            "#[test]\nfn declaration_pin",
            "/*\n#[test]\nfn declaration_pin",
        );
        r.edit(OWN, "#[path =", "*/\n#[path =");
    });
    for path in [LIB, CALLER] {
        repo.rejects(|r| {
            r.write(path, &format!("#![cfg(any())]\n{}", r.read(path)));
        });
    }

    // Keep the base declaration identical, but read the default from outside the pack.
    let input = "tools/kind.txt";
    repo.write(input, "kind");
    repo.edit(
        NOTES,
        "AS_THE_KIND_SAYS: &str = \"kind\";",
        "AS_THE_KIND_SAYS: &str = include_str!(\"../../../tools/kind.txt\");",
    );
    repo.git(&["add", NOTES, input]);
    repo.git(&["commit", "-qm", "read the default from a file"]);
    let change = repo.hand_in(|r| r.write(input, "other"));
    refused(&repo.prepare(&[&change], json!([{}])));
    let stamp = repo.prepare(&[&change], json!([{"pack-notes": "changes"}]));
    repo.replay(&[&change], &stamp);
    assert_ne!(stamp["generated_diff"], "");
    assert!(stamp["caller_pins"][CALLER].is_string());

    // Seed both special modes in the parent. Only the object IDs change in each hand-in.
    repo.git(&["reset", "--hard", "-q"]);
    let old = repo.git(&["rev-parse", "HEAD"]);
    let target = repo.git(&["rev-parse", &format!("HEAD:{input}")]);
    repo.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("120000,{target},tools/link"),
        "--cacheinfo",
        &format!("160000,{old},tools/vendor"),
    ]);
    repo.git(&["commit", "-qm", "existing links"]);
    let new = repo.git(&["rev-parse", "HEAD"]);
    let other = repo.git(&["rev-parse", &format!("{change}:{input}")]);
    for entry in [
        format!("120000,{other},tools/link"),
        format!("160000,{new},tools/vendor"),
    ] {
        let updated = repo.index_hand_in(&["--cacheinfo", &entry]);
        refused(&repo.prepare(&[&updated], json!([{}])));
    }
}
