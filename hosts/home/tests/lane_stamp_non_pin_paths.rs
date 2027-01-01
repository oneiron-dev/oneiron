//! Hand-ins that edit ordinary paths merge through `tools/lane/day_stamp.py`: a host, the core,
//! a tool, and a pack's own tests, manifest, lockfile and build script. A hand-in that touches a
//! VERSION, the pin helper, `declaration_pin::holds`, a pin's copy or its assertion, or that
//! switches off or removes `mod tests;` or a pin test is still refused; so is a change of a
//! declaration that no intent names, also when it comes through `Declaration::new`, which every
//! pack builds on. A refusal is `conflict: true` with a reason, and no `tree` key.
//!
//! Case A: ordinary non-pack paths, no intent: no stamp, the hand-in's own tree, repeatable.
//! Case B: a declaration that adds, with an ordinary test file of the pack: bumped and re-pinned.
//! Case C: ordinary non-pin edits of a pack's `src/tests.rs`, `Cargo.toml`, `build.rs`, of the
//! lockfile, and of a pack test beside a pin's copy.
//! Case D: every refusal still holds, on any path.
//! Case E: two orders, one tree, with a dirty index and worktree in the caller.

#[path = "lane/probe.rs"]
mod probe;

use core_pack_api::Declaration;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const NOTES: &str = "packs/pack-notes/src/declaration.rs";
const OWN: &str = "packs/pack-notes/src/tests.rs";
const LIB: &str = "packs/pack-notes/src/lib.rs";
const MANIFEST: &str = "packs/pack-notes/Cargo.toml";
const BUILD: &str = "packs/pack-notes/build.rs";
const CALLER: &str = "packs/pack-notes/tests/notes/notes_read_row_key.rs";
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
    /// A private repository of the workspace this test was compiled from: HEAD is its one commit.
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

    fn append(&self, file: &str, line: &str) {
        let text = self.read(file);
        self.write(file, &format!("{text}{line}\n"));
    }

    /// Start at the common parent and leave HEAD there. Only the returned commit carries `change`.
    fn hand_in(&self, change: impl FnOnce(&Repo)) -> String {
        self.git(&["reset", "--hard", "-q"]);
        change(self);
        self.git(&["add", "-A"]);
        self.commit_index()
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

    fn prepare(&self, hands: &[&str], intents: Value) -> Value {
        let base = self.git(&["rev-parse", "HEAD"]);
        let index = self.git(&["write-tree"]);
        let before = self.git(&["diff"]);
        let stamp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_stamp.py");
        // At the lowest priority: a merge that measures every pack builds them all, and the
        // tests that run beside this one must not starve.
        let text = run(
            probe::command("nice")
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

    /// A merge that moved no declaration: no stamp and no pin, the hand-in's own tree.
    fn unstamped(&self, hand: &str, stamp: &Value) {
        assert_eq!(stamp["tree"], self.tree_of(hand), "{stamp}");
        assert_eq!(stamp["generated_diff"], "");
        assert_eq!(stamp["caller_pins"], json!({}));
        self.replay(&[hand], stamp);
    }

    /// After a replay: VERSION moved by one patch, every pin holds `notes`, the test is kept.
    fn check_notes(&self, stamp: &Value, notes: &Declaration, caller: &str) {
        let pin = pin_line(notes);
        assert_eq!(stamp["caller_pins"], json!({(CALLER): pin}));
        assert!(self.read(OWN).contains(&pin));
        let old_line = pin_line(&pack_notes::declaration());
        assert_ne!(old_line, pin);
        assert_eq!(self.read(CALLER), caller.replace(&old_line, &pin));
        let v = notes.version;
        assert!(self.read(NOTES).contains(&format!(
            "Version::new({}, {}, {})",
            v.major, v.minor, v.patch
        )));
        assert_eq!(self.read(LANE_TEST), LANE_TEST_TEXT);
    }
}

/// The pin line of one declaration, as `packs/declaration_pin.rs` writes it: VERSION, then the
/// content hash in lowercase hex.
fn pin_line(declaration: &Declaration) -> String {
    let digest = hex::encode(&declaration.content_hash().0);
    format!("{} {digest}", declaration.version)
}

/// A refusal as `prepare` answers one: `conflict: true`, a reason, and no `tree` key.
fn refused(stamp: &Value, what: &str) {
    let reason = stamp["reason"].as_str().unwrap_or_default();
    assert!(
        stamp["conflict"] == true && stamp.get("tree").is_none() && !reason.is_empty(),
        "{what}: {stamp}"
    );
}

#[test]
fn lane_non_pin_paths() {
    let repo = Repo::new();
    let caller = repo.read(CALLER);
    let one = json!({"pack-notes": "adds"});

    // Case A: a host, a core crate that no pack builds on and a tool, with no intent.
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

    // Case B: the declaration adds, and an ordinary test file of the pack comes with it.
    let adds = repo.hand_in(|r| {
        r.edit(
            NOTES,
            "d.body = BodyForm::Compiled;",
            "d.body = BodyForm::Compiled;\n    d.words.purposes.push(Name::new(\"notes.lane_a\"));",
        );
        r.write(LANE_TEST, LANE_TEST_TEXT);
    });
    let stamped = repo.prepare(&[&adds], json!([one]));
    assert_ne!(stamped["generated_diff"], "", "{stamped}");
    repo.replay(&[&adds], &stamped);
    let mut notes = pack_notes::declaration();
    notes.words.purposes.push(Name::new("notes.lane_a"));
    notes.version.patch += 1;
    repo.check_notes(&stamped, &notes, &caller);

    // Case C: a test right in front of the pin test, a note beside a pin's copy, a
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
        run(
            Command::new("cargo").current_dir(r.0.path()).args([
                "metadata",
                "--offline",
                "--format-version",
                "1",
            ]),
            "",
        );
        assert_ne!(
            r.read("Cargo.lock"),
            lock,
            "the lockfile takes the dependency"
        );
        r.write(BUILD, "fn main() {}\n");
    });
    let built = repo.prepare(&[&builds], json!([{"pack-notes": "none"}]));
    repo.unstamped(&builds, &built);

    // Case D: what the landing writes, and what keeps a pin checked, stays as it is.
    let v = pack_notes::declaration().version;
    let version = |patch| format!("Version::new({}, {}, {patch})", v.major, v.minor);
    let tests = "#[cfg(test)]\nmod tests;\n";
    let old_pin = pin_line(&pack_notes::declaration());
    let head = repo.git(&["rev-parse", "HEAD"]);
    let link = repo.git(&["hash-object", "-w", "--", CORE]);
    let refusals = [
        (
            "a hand-edited VERSION file",
            repo.hand_in(|r| r.write("VERSION", "0.0.2\n")),
        ),
        (
            "a VERSION by hand, beside an ordinary note",
            repo.hand_in(|r| {
                r.edit(NOTES, &version(v.patch), &version(v.patch + 1));
                r.write(TOOL, "A version by hand, beside an ordinary note.\n");
            }),
        ),
        (
            "an edit of packs/declaration_pin.rs",
            repo.hand_in(|r| r.append(HELPER, "// An edit of the pin helper.")),
        ),
        (
            "an edit of declaration_pin::holds",
            repo.hand_in(|r| {
                r.edit(
                    OWN,
                    "&[crate::declaration()],",
                    "&[crate::declaration()][..],",
                )
            }),
        ),
        (
            "the pin test ignored",
            repo.hand_in(|r| {
                r.edit(
                    OWN,
                    "#[test]\nfn declaration_pin",
                    "#[test]\n#[ignore]\nfn declaration_pin",
                )
            }),
        ),
        (
            "the pin test removed",
            repo.hand_in(|r| {
                let own = r.read(OWN);
                let start = own.find("#[test]\nfn declaration_pin").unwrap();
                let end = start + own[start..].find("\n}\n").unwrap() + 3;
                r.write(OWN, &format!("{}{}", &own[..start], &own[end..]));
            }),
        ),
        (
            "the pin tests switched off",
            repo.hand_in(|r| r.write(OWN, &format!("#![cfg(any())]\n{}", r.read(OWN)))),
        ),
        (
            "a const PIN copy by hand",
            repo.hand_in(|r| r.edit(CALLER, &old_pin, &pin_line(&notes))),
        ),
        (
            "a PIN_LINE copy by hand",
            repo.hand_in(|r| {
                r.edit(
                    PIN_LINE_COPY,
                    "const PIN_LINE: &str = \"",
                    "const PIN_LINE: &str = \"1",
                )
            }),
        ),
        (
            "a pin assertion turned around",
            repo.hand_in(|r| {
                r.edit(
                    LENS_COPY,
                    "    assert_eq!(\n        line,",
                    "    assert_ne!(\n        line,",
                )
            }),
        ),
        (
            "mod tests; switched off",
            repo.hand_in(|r| r.edit(LIB, tests, "#[cfg(any())]\nmod tests;\n")),
        ),
        (
            "mod tests; removed",
            repo.hand_in(|r| r.edit(LIB, tests, "")),
        ),
        (
            "a symlink",
            repo.index_hand_in(&[
                "--add",
                "--cacheinfo",
                &format!("120000,{link},hosts/linked"),
            ]),
        ),
        (
            "a submodule",
            repo.index_hand_in(&[
                "--add",
                "--cacheinfo",
                &format!("160000,{head},hosts/vendored"),
            ]),
        ),
        (
            "a mode change of a pack file",
            repo.index_hand_in(&["--chmod=+x", NOTES]),
        ),
    ];
    for (what, tip) in &refusals {
        refused(&repo.prepare(&[tip], json!([{}])), what);
    }
    let left = repo.hand_in(|r| r.append(HOST, "// One edit of the host's last line."));
    let right = repo.hand_in(|r| r.append(HOST, "// Another edit of the host's last line."));
    refused(
        &repo.prepare(&[&left, &right], json!([{}, {}])),
        "overlapping edits",
    );
    refused(
        &repo.prepare(&[&adds], json!([{}])),
        "a declaration change that no intent names",
    );
    let removal = repo.hand_in(|r| {
        r.edit(
            NOTES,
            "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::BRIEF_VIEW)",
            "verbs::BRIEF_VIEW, form::NOTE_NAMED, form::NOTE_STATE)",
        );
        r.write(TOOL, "A changed verb, claimed as an addition.\n");
    });
    refused(
        &repo.prepare(&[&removal], json!([one])),
        "an incompatible change claimed as \"adds\"",
    );
    // A shared input: every declaration starts from `Declaration::new`, and no intent names one.
    let shared = repo.hand_in(|r| {
        r.edit(
            SHARED,
            "direct_only: Vec::new(),",
            "direct_only: vec![Name::new(\"lane.shared\")],",
        )
    });
    refused(
        &repo.prepare(&[&shared], json!([{}])),
        "a change of Declaration::new without pack intent",
    );

    // Case E: both orders, the same stamp twice, a staged and an unstaged change in the caller.
    repo.git(&["reset", "--hard", "-q"]);
    repo.write(TOOL, "Staged in the caller.\n");
    repo.git(&["add", "--", TOOL]);
    repo.write(NOTES, "not Rust\n");
    let forward = repo.prepare(&[&adds, &ordinary], json!([one, {}]));
    assert_eq!(forward, repo.prepare(&[&adds, &ordinary], json!([one, {}])));
    let reverse = repo.prepare(&[&ordinary, &adds], json!([{}, one]));
    assert_eq!(forward["tree"], reverse["tree"]);
    assert_eq!(forward["generated_diff"], reverse["generated_diff"]);
    assert_eq!(forward["caller_pins"], reverse["caller_pins"]);
    repo.replay(&[&adds, &ordinary], &forward);
    repo.check_notes(&forward, &notes, &caller);
    assert_eq!(
        repo.read(TOOL),
        "An ordinary note beside the lane's tools.\n"
    );
    repo.replay(&[&ordinary, &adds], &reverse);
    repo.check_notes(&reverse, &notes, &caller);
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
        let control = repo.hand_in(|r| r.write(path, "# control\n"));
        refused(&repo.prepare(&[&control], json!([{}])), path);
    }

    let module = repo.hand_in(|r| {
        r.edit(
            LIB,
            "#[cfg(test)]\nmod tests;",
            "/* outer /* inner */\n#[cfg(test)]\nmod tests;\n*/",
        );
    });
    refused(&repo.prepare(&[&module], json!([{}])), "commented module");
    let check = repo.hand_in(|r| {
        r.edit(
            OWN,
            "#[test]\nfn declaration_pin",
            "/*\n#[test]\nfn declaration_pin",
        );
        r.edit(OWN, "#[path =", "*/\n#[path =");
    });
    refused(&repo.prepare(&[&check], json!([{}])), "commented pin test");
    for path in [LIB, CALLER] {
        let disabled = repo.hand_in(|r| {
            r.write(path, &format!("#![cfg(any())]\n{}", r.read(path)));
        });
        refused(&repo.prepare(&[&disabled], json!([{}])), path);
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
    refused(&repo.prepare(&[&change], json!([{}])), "unclaimed default");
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
        refused(&repo.prepare(&[&updated], json!([{}])), &entry);
    }
}
