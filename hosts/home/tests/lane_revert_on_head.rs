//! Submit a mechanical inverse against today's tree, not the published tip.

#[path = "lane/probe.rs"]
mod probe;

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::{Declaration, Version};
use host_home as _;
use pack_tasks::forms::{CreateArgs, Created};
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const SOURCE: &str = "packs/pack-notes/src/declaration.rs";
const OWN: &str = "packs/pack-notes/src/tests.rs";
const COPY: &str = "packs/pack-notes/tests/notes/notes_read_row_key.rs";
const ADD: &str = "    d.words.purposes.push(Name::new(\"notes.first\"));\n";
const LATER: &str = "    d.words.receipt_words.push(Name::new(\"notes.later\"));\n";
const MARK: &str = "// Beside a generated line.\n";
/// A function that ends in the same line as the one above it.
const HELPER: &str = "fn helper() {\n}\n";
const BLOCK: &str = "fn a() {
}
fn helper() {
}
const X: i32 = 1;
const Y: i32 = 2;
";
const DRIVER: &str = r#"
import importlib.util, json, subprocess, sys
from pathlib import Path

def installed(name):
    spec = importlib.util.spec_from_file_location(name, Path(sys.argv[1]) / (name + '.py'))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

def git(*args):
    return subprocess.check_output(['git', *args], text=True).strip()

policy = installed('day_stamp')
remote = sys.argv[2]
request = json.loads(sys.argv[3])
if 'prepare' in request:
    print(json.dumps(policy.prepare(*request['prepare'])))
    sys.exit(0)

client = installed('day_revert')
base, target, verdict = request['send']
calls = []

def submit(head, hand, kinds, stamp):
    assert not calls and base == head
    assert git('rev-list', '--parents', '-1', hand).split() == [hand, head]
    body = git('show', '-s', '--format=%B', hand).splitlines()[1:]
    assert f'This reverts commit {target}.' in body
    assert stamp == policy.prepare(head, [hand], [kinds]) and 'tree' in stamp
    calls.append(dict(hand=hand, kinds=kinds, stamp=stamp))
    if verdict == {'state': 'green', 'receipt': request['work']} and request['work']:
        assert git('--git-dir', remote, 'rev-parse', 'shared') == head
        tip = git('commit-tree', stamp['tree'], '-p', head, '-m', 'Checked inverse')
        git('push', remote, tip + ':refs/heads/shared')
    return verdict

outcome = client.revert(base, target, submit)
print(json.dumps(dict(outcome=outcome, calls=calls)))
"#;

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(output.status.success(), "{command:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

struct Repo {
    local: TempDir,
    remote: TempDir,
}

impl Repo {
    fn seed() -> Self {
        let r = Self {
            local: tempfile::tempdir().unwrap(),
            remote: tempfile::tempdir().unwrap(),
        };
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        run(Command::new("cp")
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
            .arg(r.local.path()));
        r.git(&["init", "-q", "-b", "shared"]);
        r.git(&["config", "user.name", "Fixture"]);
        r.git(&["config", "user.email", "fixture@example.invalid"]);
        r.write("example", "before\nother\n");
        r.write("removed", "restore this");
        r.commit();
        r
    }

    fn git(&self, args: &[&str]) -> String {
        run(Command::new("git")
            .current_dir(self.local.path())
            .args(args))
        .trim_end()
        .to_owned()
    }

    fn bare(&self, args: &[&str]) -> String {
        run(Command::new("git")
            .current_dir(self.remote.path())
            .args(args))
        .trim_end()
        .to_owned()
    }

    fn write(&self, path: &str, text: &str) {
        fs::write(self.local.path().join(path), text).unwrap();
    }

    fn insert(&self, path: &str, before: &str, addition: &str) {
        let text = fs::read_to_string(self.local.path().join(path)).unwrap();
        assert_eq!(text.matches(before).count(), 1);
        self.write(path, &text.replace(before, &format!("{addition}{before}")));
    }

    fn commit(&self) -> String {
        self.git(&["add", "-f", "."]);
        self.git(&["commit", "-qm", "Ordinary work"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn driver(&self, case: Value) -> Value {
        let kit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane");
        let text = run(probe::command("python3")
            .current_dir(self.local.path())
            .args(["-I", "-B", "-c", DRIVER])
            .arg(kit)
            .arg(self.remote.path())
            .arg(case.to_string()));
        serde_json::from_str(&text).unwrap()
    }

    /// Land an addition in the fixture, including its real generated bytes.
    fn addition(&self) -> String {
        let head = self.git(&["rev-parse", "HEAD"]);
        self.git(&["add", "-u"]);
        let tree = self.git(&["write-tree"]);
        let hand = self.git(&["commit-tree", &tree, "-p", &head, "-m", "Addition"]);
        let stamp = self.driver(json!({"prepare":[head, [hand], [{"pack-notes":"adds"}]]}));
        let stamped = stamp["tree"].as_str().unwrap_or_else(|| panic!("{stamp}"));
        self.git(&["read-tree", "--reset", "-u", stamped]);
        self.commit()
    }

    fn prepare_queue(&self) {
        self.git(&["clone", "--bare", ".", self.remote.path().to_str().unwrap()]);
        self.write("untracked", "private\n");
    }

    fn caller(&self) -> Vec<String> {
        vec![
            self.git(&["symbolic-ref", "HEAD"]),
            self.git(&["show-ref"]),
            self.git(&["ls-files", "-s", "-z"]),
            self.git(&["diff", "--binary"]),
            self.git(&["ls-files", "--others", "-z"]),
            fs::read_to_string(self.local.path().join("untracked")).unwrap(),
        ]
    }

    fn send(&self, base: &str, target: &str, verdict: Value, work: &str) -> Value {
        let caller = self.caller();
        let remote = self.bare(&["show-ref"]);
        let reply = self.driver(json!({"send": [base, target, verdict], "work":work}));
        assert_eq!(self.caller(), caller);
        if work.is_empty() {
            assert_eq!(self.bare(&["show-ref"]), remote);
        }
        reply
    }

    fn conflict(&self, base: &str, target: &str) -> String {
        let reply = self.send(base, target, Value::Null, "");
        assert_eq!(reply["calls"], json!([]), "{reply}");
        let outcome = &reply["outcome"];
        assert_eq!(outcome["conflict"], true, "{reply}");
        assert!(outcome["hand"].is_null());
        for key in ["tree", "handin", "hand_in", "H"] {
            assert!(outcome[key].is_null());
        }
        let why = outcome["reason"].as_str().unwrap();
        assert!(!why.is_empty());
        why.to_owned()
    }

    fn queued(&self, base: &str, target: &str, verdict: Value, work: &str) -> Value {
        let reply = self.send(base, target, verdict.clone(), work);
        assert_eq!(reply["outcome"], verdict, "{reply}");
        assert_eq!(reply["calls"].as_array().unwrap().len(), 1);
        reply["calls"][0].clone()
    }

    fn show(&self, tree: &str, path: &str) -> String {
        run(Command::new("git")
            .current_dir(self.local.path())
            .args(["show", &format!("{tree}:{path}")]))
    }
}

fn code_only(r: &Repo, base: &str, code: &str) {
    let refused = json!({"state":"refused", "reason":"review withheld"});
    let call = r.queued(base, code, refused, "");
    assert_eq!(
        call,
        r.queued(
            base,
            code,
            json!({"state":"wait", "reason":"checks busy"}),
            ""
        )
    );
    assert_eq!(call["kinds"], json!({}));
    let hand = call["hand"].as_str().unwrap();
    assert_eq!(
        call["stamp"]["tree"],
        r.git(&["rev-parse", &format!("{hand}^{{tree}}")])
    );
    assert_eq!(call["stamp"]["generated_diff"], "");
    assert_eq!(call["stamp"]["caller_pins"], json!({}));
    assert_eq!(
        r.git(&["diff", "--name-only", base, hand]),
        "added\nexample\nremoved"
    );
    assert_eq!(r.show(hand, "example"), "before\nlater\n");
    assert_eq!(r.show(hand, "removed"), "restore this");
    assert!(r.git(&["ls-tree", hand, "added"]).is_empty());
}

fn pin_line(d: &Declaration) -> String {
    format!("{} {}", d.version, hex::encode(&d.content_hash().0))
}

fn version(d: &Declaration) -> String {
    let v = d.version;
    format!("Version::new({}, {}, {})", v.major, v.minor, v.patch)
}

fn shape(r: &Repo, base: &str, target: &str) {
    let mut vault =
        Vault::open(Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()));
    vault.install(&pack_tasks::declaration());
    let place = Place::whole_world(Id::of(Purpose::new("test.inverse"), &[b"project"]));
    let due: Created = vault.owner(
        pack_tasks::verbs::CREATE,
        &CreateArgs::line(&format!("Reverse {target} on {base}")),
        place,
    );
    let work = due.task.to_hex();
    let call = r.queued(
        base,
        target,
        json!({"state":"green", "receipt":work}),
        &work,
    );
    assert_eq!(call["kinds"], json!({"pack-notes":"changes"}));
    let hand = call["hand"].as_str().unwrap();
    let tip = r.bare(&["rev-parse", "shared"]);
    let expected = BTreeSet::from([SOURCE, OWN, COPY]);
    let raw = r.git(&["diff", "--name-only", "--no-renames", "-z", base, hand]);
    let stamped = r.bare(&["diff", "--name-only", "--no-renames", "-z", base, &tip]);
    assert_eq!(
        raw.split_terminator('\0').collect::<BTreeSet<_>>(),
        expected,
        "raw hand-in {hand} against {base}"
    );
    assert_eq!(
        stamped.split_terminator('\0').collect::<BTreeSet<_>>(),
        expected,
        "stamped tip {tip} against {base}"
    );
    assert_eq!(r.show(hand, "example"), "landed\nlater\n");
    assert_eq!(
        run(Command::new("git")
            .current_dir(r.remote.path())
            .args(["show", &format!("{tip}:example")])),
        "landed\nlater\n"
    );
    assert_eq!(r.bare(&["rev-parse", "shared^"]), base);
    assert_eq!(r.bare(&["rev-parse", "published"]), target);
    r.bare(&["merge-base", "--is-ancestor", target, &tip]);
    assert_eq!(
        call["stamp"]["tree"],
        r.bare(&["rev-parse", "shared^{tree}"])
    );
    let mut current = pack_notes::declaration();
    current.words.receipt_words.push(Name::new("notes.later"));
    current.version.patch += 2; // The two fixture additions.
    let mut after = current.clone();
    current.words.purposes.push(Name::new("notes.first"));
    let v = current.version;
    after.version = Version::new(v.major, v.minor + 1, 0);
    let old = pin_line(&current);
    let pins = &call["stamp"]["caller_pins"];
    let pin = pins[COPY].as_str().unwrap();
    assert_eq!(pin, pin_line(&after));
    assert_eq!(*pins, json!({(COPY):pin}));
    for path in [SOURCE, OWN, COPY] {
        let raw = r.show(base, path).replace(ADD, "").replace(MARK, "");
        assert_eq!(r.show(hand, path), raw);
        let stamped = raw
            .replace(&old, pin)
            .replace(&version(&current), &version(&after));
        assert_eq!(r.show(&tip, path), stamped);
    }
    assert!(r.show(&tip, SOURCE).contains(LATER));

    // A fresh request at the advanced head restores the addition. An
    // absent queue result must not be turned into a second send.
    r.conflict(&tip, target);
    let reverse = r.queued(&tip, &tip, Value::Null, "");
    assert_eq!(reverse["kinds"], json!({"pack-notes":"adds"}));
    current.version = after.version;
    current.version.patch += 1;
    assert_eq!(reverse["stamp"]["caller_pins"][COPY], pin_line(&current));
}

fn refusals(r: &Repo, root: &str, base: &str, code: &str) {
    let staged = |file: &str, contents: &str| {
        r.write(file, contents);
        r.git(&["add", file]);
        r.git(&[
            "commit-tree",
            &r.git(&["write-tree"]),
            "-p",
            base,
            "-m",
            "Another edit",
        ])
    };
    let clash = staged("example", "overlap\nlater\n");
    let partial = staged("example", "before\nlater\n");
    let copy = staged("packs/pack-notes/tests/extra.rs", &r.show(base, COPY));
    let merge = r.git(&[
        "commit-tree",
        &r.git(&["write-tree"]),
        "-p",
        base,
        "-p",
        &clash,
        "-m",
        "Merge",
    ]);
    r.write(SOURCE, "not Rust\n");
    r.write("untracked", "private\n");
    r.conflict(base, root);
    r.conflict(base, &code[..10]);
    r.conflict(&merge, &merge);
    r.conflict(&merge, &clash);
    r.conflict(&clash, code);
    r.conflict(&partial, code);
    assert!(r.conflict(&copy, &copy).contains("pin"));
}

#[test]
fn restored_deletion_conflicts_at_either_edge() {
    let r = Repo::seed();
    r.write("example", "A\nB\nC\n");
    r.commit();
    r.write("example", "A\nC\n");
    let deletion = r.commit();
    r.write("example", "A\nB\nD\n");
    let right = r.commit();
    r.write("example", "D\nB\nC\n");
    let left = r.commit();
    r.write("example", "A\nB");
    let at_end = r.commit();
    r.write("example", "A\nD\n");
    let adjacent = r.commit();
    r.write("example", "A\nC\nB\n");
    let beyond_context = r.commit();
    r.write("multi", "A\nB1\nB2\nC\n");
    r.write("bridge", "A\nB\nB\nC\n");
    r.commit();
    r.write("multi", "A2\nC\n");
    let multi_deletion = r.commit();
    r.write("multi", "A2\nB1\nB2\nD\n");
    let multi_restored = r.commit();
    r.write("bridge", "A2\nB\nC\n");
    let bridge_deletion = r.commit();
    r.write("bridge", "A2\nB\nB\nD\n");
    let bridge_restored = r.commit();
    r.prepare_queue();
    r.conflict(&right, &deletion);
    r.conflict(&left, &deletion);
    r.conflict(&at_end, &deletion);
    r.conflict(&adjacent, &deletion);
    r.conflict(&multi_restored, &multi_deletion);
    r.conflict(&bridge_restored, &bridge_deletion);
    let call = r.queued(&beyond_context, &deletion, json!({"state":"wait"}), "");
    let hand = call["hand"].as_str().unwrap();
    assert_eq!(r.show(hand, "example"), "A\nB\nC\nB\n");
}

#[test]
fn restored_deletion_conflicts_beside_repeated_lines() {
    let lines = |text: &str| text.replace(' ', "\n") + "\n";
    // Each file before its landing, as landed, and today.
    let mut files = vec![(
        "block",
        BLOCK.to_owned(),
        BLOCK.replace(HELPER, ""),
        BLOCK.replace("X: i32 = 1", "X: i32 = 2"),
    )];
    for (path, before, landed, today) in [
        ("edit_after", "A B A C", "A C", "A B A D"),
        ("added_after", "A B A C", "A C", "A B A E C"),
        ("edit_before", "C A B A M", "C A M", "D A B A M"),
        ("repeats_below", "A B C A C", "A C A C", "A B D A C"),
        ("masked", "A B Z B C", "A2 Z B C", "A2 B B D"),
    ] {
        files.push((path, lines(before), lines(landed), lines(today)));
    }
    let r = Repo::seed();
    for (path, before, ..) in &files {
        r.write(path, before);
    }
    r.commit();
    let mut landings = Vec::new();
    for (path, _, landed, _) in &files {
        r.write(path, landed);
        landings.push(r.commit());
    }
    for (path, .., today) in &files {
        r.write(path, today);
    }
    let today = r.commit();
    r.prepare_queue();
    for ((path, ..), landing) in files.iter().zip(&landings) {
        let reason = r.conflict(&today, landing);
        assert_eq!(reason, format!("already restored lines: {path}"));
    }
}

#[test]
fn deletion_beside_repeated_lines_reverts_under_independent_edits() {
    let r = Repo::seed();
    r.write("block", BLOCK);
    r.commit();
    let landed = BLOCK.replace(HELPER, "");
    r.write("block", &landed);
    let deletion = r.commit();
    let edits = [("Y: i32 = 2", "Y: i32 = 3"), ("fn a()", "fn b()")];
    let later = edits.map(|(old, new)| {
        r.write("block", &landed.replace(old, new));
        r.commit()
    });
    r.prepare_queue();
    for ((old, new), base) in edits.into_iter().zip(&later) {
        let call = r.queued(base, &deletion, json!({"state":"wait"}), "");
        let hand = call["hand"].as_str().unwrap();
        assert_eq!(r.show(hand, "block"), BLOCK.replace(old, new));
    }
}

#[test]
fn content_inverse_keeps_later_executable_bit() {
    let r = Repo::seed();
    r.write("example", "landed\nother\n");
    let edit = r.commit();
    assert!(
        r.git(&["ls-tree", &edit, "--", "example"])
            .starts_with("100644 blob ")
    );
    run(Command::new("chmod")
        .arg("+x")
        .arg(r.local.path().join("example")));
    let executable = r.commit();
    r.write("example", "landed\nlater\n");
    let later = r.commit();
    r.write("example", "landed\nlanded\n");
    let repeated = r.commit();
    run(Command::new("chmod")
        .arg("-x")
        .arg(r.local.path().join("example")));
    let mode_undone = r.commit();
    r.prepare_queue();
    r.conflict(&mode_undone, &executable);
    for (base, expected) in [
        (&executable, "before\nother\n"),
        (&later, "before\nlater\n"),
        (&repeated, "before\nlanded\n"),
    ] {
        let call = r.queued(base, &edit, json!({"state":"wait"}), "");
        let hand = call["hand"].as_str().unwrap();
        assert_eq!(r.show(hand, "example"), expected);
        assert_eq!(
            call["stamp"]["tree"],
            r.git(&["rev-parse", &format!("{hand}^{{tree}}")])
        );
        assert!(
            r.git(&["ls-tree", hand, "--", "example"])
                .starts_with("100755 blob ")
        );
    }
}

#[test]
fn removing_repinned_caller_reaches_pin_check() {
    const EXTRA: &str = "packs/pack-notes/tests/extra.rs";
    let r = Repo::seed();
    r.write(EXTRA, &r.show("HEAD", COPY));
    let caller = r.commit();
    r.insert(SOURCE, "    d.kinds = declared_kinds();", ADD);
    let stamped = r.addition();
    assert_ne!(r.show(&caller, EXTRA), r.show(&stamped, EXTRA));
    assert_eq!(r.show(&stamped, EXTRA), r.show(&stamped, COPY));
    r.insert(EXTRA, "const PIN: &str =", MARK);
    let edited = r.commit();
    r.prepare_queue();
    let reason = r.conflict(&stamped, &caller);
    assert!(reason.contains("pin"), "{reason}");
    assert!(
        !reason.contains("file changed or already undone"),
        "{reason}"
    );
    let reason = r.conflict(&edited, &caller);
    assert!(!reason.contains("pin"), "{reason}");
}

#[test]
fn lane_piece() {
    let r = Repo::seed();
    let root = r.git(&["rev-parse", "HEAD"]);
    r.write("example", "landed\nother\n");
    r.write("added", "only this landing\n");
    fs::remove_file(r.local.path().join("removed")).unwrap();
    let code = r.commit();
    r.insert(SOURCE, "pub const VERSION:", MARK);
    r.insert(SOURCE, "    d.kinds = declared_kinds();", ADD);
    r.insert(OWN, "#[test]\nfn declaration_pin()", MARK);
    r.insert(COPY, "const PIN: &str =", MARK);
    let target = r.addition();
    r.git(&["branch", "published", &target]);
    r.write("example", "landed\nlater\n");
    r.insert(SOURCE, "    d.files = vec!", LATER);
    let base = r.addition();
    r.git(&["clone", "--bare", ".", r.remote.path().to_str().unwrap()]);
    refusals(&r, &root, &base, &code);
    code_only(&r, &base, &code);
    shape(&r, &base, &target);
}
