//! `code-weave` on a real vault's own folders: acts while it is closed, reads also beside the host that serves it, and
//! stock Git on both sides.

use core_base::fingerprint::{Id, Purpose};
use proofs_host::output_of;
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::SystemTime;

const LIB: &str = concat!(
    "//! A library.\n",
    "\n",
    "/// Adds.\n",
    "pub fn add(a: u32, b: u32) -> u32 {\n",
    "    a + b\n",
    "}\n",
    "\n",
    "pub fn twice(a: u32) -> u32 {\n",
    "    add(a, a)\n",
    "}\n",
);
const USES: &str = "use crate::lib::twice;\n\npub fn four() -> u32 {\n    twice(2)\n}\n";

fn id(label: &str) -> String {
    Id::of(Purpose::new("code.weave.proof"), &[label.as_bytes()]).to_hex()
}

/// Stock git as a peer runs it, its own configuration closed off.
fn git(at: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    command
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap());
    command.envs([
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
        ("GIT_TERMINAL_PROMPT", "0"),
        ("HOME", "/nonexistent"),
    ]);
    command.args([
        "-c",
        "user.name=Peer",
        "-c",
        "user.email=peer@example.com",
        "-c",
        "commit.gpgsign=false",
    ]);
    let out = output_of(command.args(args).current_dir(at));
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The command line on one vault's folders and one repository in it.
struct Weave {
    data: String,
    keys: String,
    repository: String,
    place: String,
}

impl Weave {
    fn run(&self, verb: &str, words: &[&str], stdin: &[u8]) -> (i32, String, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_host-node"));
        command
            .args([
                "code-weave",
                verb,
                &self.data,
                &self.keys,
                "--repository",
                &self.repository,
            ])
            .args(words);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        // A verb that takes no input may be gone before it is given any.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        let out = child.wait_with_output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (
            out.status.code().unwrap(),
            text(out.stdout),
            text(out.stderr),
        )
    }

    fn answer(&self, verb: &str, words: &[&str], stdin: &[u8]) -> Value {
        let (code, out, err) = self.run(verb, words, stdin);
        assert_eq!(
            (code, out.lines().count()),
            (0, 1),
            "{verb} {words:?}: {out}{err}"
        );
        serde_json::from_str(&out).unwrap()
    }

    fn act(&self, verb: &str, words: &[&str], stdin: &[u8]) -> Value {
        let who = [
            "--place",
            &self.place,
            "--actor",
            "ada",
            "--intent",
            "the proof",
            "--class",
            "agent",
            "--model",
            "opus",
            "--effort",
            "high",
            "--session",
            "s-1",
        ];
        self.answer(verb, &[words, &who].concat(), stdin)
    }

    fn read(&self, verb: &str, words: &[&str]) -> Value {
        self.answer(verb, words, b"")
    }

    fn refused(&self, verb: &str, words: &[&str]) -> String {
        let (code, out, err) = self.run(verb, words, b"");
        assert_eq!((code, out.as_str()), (1, ""), "{verb}: {err}");
        err
    }

    /// A call whose words do not read: nothing is opened for it.
    fn no_call(&self, verb: &str, words: &[&str]) -> String {
        let (code, out, err) = self.run(verb, words, b"");
        assert_eq!((code, out.as_str()), (2, ""), "{verb} {words:?}: {err}");
        err
    }
}

/// Every file of a folder: its bytes, and when it was written.
fn files_of(folder: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_of(&path));
        } else {
            let written = fs::metadata(&path).unwrap().modified().unwrap();
            found.insert(path.clone(), (fs::read(&path).unwrap(), written));
        }
    }
    found
}

fn each<'v>(list: &'v Value, field: &str) -> Vec<&'v str> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|one| one[field].as_str().unwrap())
        .collect()
}

#[test]
fn a_repository_lives_in_a_vault_by_the_command_line_and_goes_to_stock_git_and_back() {
    let mut vault = Served::opening_bare(|_| ());
    let desk = tempfile::tempdir().unwrap();
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let weave = Weave {
        data: text(&vault.machine.data()),
        keys: text(&vault.machine.keys()),
        repository: id("repository"),
        place: vault.place.to_string(),
    };
    vault.close();

    // A folder comes in as it stands, its own `.git` left out.
    let tree = desk.path().join("tree");
    fs::create_dir_all(tree.join("src")).unwrap();
    fs::create_dir(tree.join(".git")).unwrap();
    fs::write(tree.join(".git/config"), "no part of the tree").unwrap();
    fs::write(tree.join("src/lib.rs"), LIB.replace("a + b", "b + a")).unwrap();
    fs::write(tree.join("src/uses.rs"), USES).unwrap();
    fs::write(tree.join("logo.bin"), b"\x00\xff\x00").unwrap();
    fs::write(tree.join("run.sh"), "#!/bin/sh\n").unwrap();
    fs::set_permissions(tree.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    symlink("src/lib.rs", tree.join("link")).unwrap();
    assert_eq!(weave.act("bring-in", &[&text(&tree)], b"")["brought_in"], 5);
    assert_eq!(
        weave
            .read("ls", &[])
            .as_array()
            .unwrap()
            .iter()
            .map(|one| format!(
                "{} {}",
                one["mode"].as_str().unwrap(),
                one["path"].as_str().unwrap()
            ))
            .collect::<Vec<_>>(),
        [
            "120000 link",
            "100644 logo.bin",
            "100755 run.sh",
            "100644 src/lib.rs",
            "100644 src/uses.rs",
        ]
    );
    assert_eq!(weave.read("read", &["logo.bin"])["bytes"], "00ff00");
    let first = weave.act("commit", &["The first tree"], b"");

    // An edit, a rename, a mode and a deletion, each an operation of a named writer.
    weave.act("write", &["src/lib.rs"], LIB.as_bytes());
    weave.act("write", &["notes.txt"], b"one\ntwo\n");
    weave.act("rename", &["notes.txt", "docs/notes.txt"], b"");
    assert_eq!(
        weave.act("set-mode", &["docs/notes.txt", "100755"], b"")["mode"],
        "100755"
    );
    weave.act("delete", &["logo.bin"], b"");
    let second = weave.act(
        "commit",
        &["The second tree", "--tested", &id("green")],
        b"",
    );
    let (one, two) = (
        first["frontier"].as_str().unwrap(),
        second["frontier"].as_str().unwrap(),
    );
    assert_eq!(
        (&second["parents"], &second["tested"]),
        (&json!([one]), &json!(id("green")))
    );
    assert_eq!(weave.read("head", &[])["frontier"], two);
    assert_eq!(
        each(&weave.read("history", &["src/lib.rs"]), "message"),
        ["The second tree", "The first tree"]
    );
    let blame = weave.read("blame", &["src/lib.rs"]);
    assert_eq!(
        blame
            .as_array()
            .unwrap()
            .iter()
            .map(|run| run["text"].as_str().unwrap())
            .collect::<String>(),
        LIB
    );
    assert!(
        blame
            .as_array()
            .unwrap()
            .iter()
            .all(|run| run["by"]["actor"] == "ada")
    );
    assert_eq!(
        weave.read("meta", &["docs/notes.txt"])["operations"]
            .as_array()
            .unwrap()
            .len(),
        3,
        "opened, renamed, its mode"
    );
    assert!(
        !weave
            .read("provenance", &["src/lib.rs"])
            .as_array()
            .unwrap()
            .is_empty()
    );

    // The reads, closed and beside the host that serves the vault, are the same.
    let reads: &[(&str, &[&str])] = &[
        ("read-range", &["src/lib.rs", "4", "6"]),
        ("grep", &["add", "--whole-word"]),
        ("tree", &[]),
        ("diff", &[one, two]),
        ("search", &["twice"]),
        ("pattern", &["pub fn $NAME($$$ARGS) -> $RET"]),
        ("chunks", &["src/lib.rs"]),
        ("symbols", &["src/lib.rs"]),
        ("edges", &[]),
        ("impact", &["src/lib.rs", "add"]),
        ("read", &["src/lib.rs"]),
        ("head", &[]),
        ("blame", &["src/lib.rs"]),
    ];
    let closed: Vec<Value> = reads
        .iter()
        .map(|(verb, words)| weave.read(verb, words))
        .collect();
    vault.open();
    vault.passes(2);
    assert!(weave.refused("head", &[]).contains("store.writer_locked"));
    for ((verb, words), closed) in reads.iter().zip(&closed) {
        assert_eq!(
            &weave.read(verb, &[words, &["--read-only"][..]].concat()),
            closed,
            "{verb}"
        );
    }
    let who = [
        "--place",
        &weave.place,
        "--actor",
        "ada",
        "--intent",
        "the proof",
    ];
    assert!(
        weave
            .refused("commit", &[&["beside"], &who[..]].concat())
            .contains("store.writer_locked")
    );
    for (verb, words) in [
        ("commit", &["beside"][..]),
        ("delete", &["run.sh"]),
        ("export", &["/nowhere.git"]),
        ("set-mode", &["run.sh", "100755"]),
    ] {
        assert!(
            weave
                .no_call(verb, &[words, &who, &["--read-only"]].concat())
                .contains("for reading alone"),
            "{verb}"
        );
    }
    assert!(!Path::new("/nowhere.git").exists());

    let of = |name: &str| &closed[reads.iter().position(|(verb, _)| *verb == name).unwrap()];
    assert_eq!(
        of("read-range")["text"],
        "pub fn add(a: u32, b: u32) -> u32 {\n    a + b\n}\n"
    );
    assert_eq!(of("grep")["hits"].as_array().unwrap().len(), 2);
    assert_eq!(
        each(&of("tree")["entries"], "path"),
        [
            "docs",
            "docs/notes.txt",
            "link",
            "run.sh",
            "src",
            "src/lib.rs",
            "src/uses.rs"
        ]
    );
    assert_eq!(
        each(of("diff"), "path"),
        ["docs/notes.txt", "logo.bin", "src/lib.rs"]
    );
    assert_eq!(of("search")[0]["qualified"], "twice");
    assert_eq!(
        of("pattern")
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["captures"]["NAME"]["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["add", "twice", "four"]
    );
    assert!(each(of("chunks"), "name").contains(&"add"));
    assert_eq!(each(of("symbols"), "name").len(), 2);
    assert!(
        of("edges")
            .as_array()
            .unwrap()
            .iter()
            .any(|edge| edge["kind"] == "Calls"
                && edge["from"]["qualified"] == "twice"
                && edge["to"]["qualified"] == "add")
    );
    assert!(each(&of("impact")["symbols"], "name").contains(&"twice"));
    vault.close();

    // Out to stock git, which checks it, clones it and pushes an edit, a rename and a new file.
    let bare = desk.path().join("out.git");
    let exported = weave.act("export", &[&text(&bare), "--tested"], b"");
    git(&bare, &["fsck", "--strict", "--full", "--no-dangling"]);
    git(
        desk.path(),
        &["clone", "-q", "--no-local", &text(&bare), "work"],
    );
    let work = desk.path().join("work");
    let old = git(&work, &["rev-parse", "HEAD"]);
    assert_eq!(exported["commit"], old);
    assert_eq!(fs::read_to_string(work.join("src/lib.rs")).unwrap(), LIB);
    assert_eq!(
        fs::read_link(work.join("link")).unwrap(),
        Path::new("src/lib.rs")
    );
    git(&work, &["mv", "src/lib.rs", "src/core.rs"]);
    fs::write(work.join("src/core.rs"), LIB.replace("Adds.", "Adds two.")).unwrap();
    fs::write(work.join("new.txt"), "new\n").unwrap();
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "A peer's commit"]);
    git(&work, &["push", "-q", "origin", "HEAD:main"]);
    let new = git(&work, &["rev-parse", "HEAD"]);
    let document = weave.read("meta", &["src/lib.rs"])["stands"]["document"].clone();
    let landed = weave.act("import-push", &[&text(&bare), &new, "--old", &old], b"");
    assert_eq!(
        landed["renamed"],
        json!([{"document": document, "from": "src/lib.rs", "to": "src/core.rs"}])
    );
    assert_eq!(
        weave.read("meta", &["src/core.rs"])["stands"]["document"],
        document,
        "the same document, moved"
    );
    assert_eq!(
        weave.read("read", &["src/core.rs"])["text"],
        LIB.replace("Adds.", "Adds two.")
    );
    assert_eq!(
        weave.read("frontier-of", &[&new])["frontier"],
        landed["frontiers"][0]
    );
    assert_eq!(
        weave.read("git-of", &[landed["frontiers"][0].as_str().unwrap()])["commit"],
        new
    );
    // And out again: the very commit the peer made.
    let again = desk.path().join("again.git");
    assert_eq!(weave.act("export", &[&text(&again)], b"")["commit"], new);
    git(&again, &["fsck", "--strict", "--full", "--no-dangling"]);

    // Back to the tested tree, and a later one marked tested.
    let back = weave.act("revert", &[two], b"");
    assert_eq!(weave.read("read", &["src/lib.rs"])["text"], LIB);
    assert_eq!(
        weave.act("mark-tested", &[one, &id("later")], b"")["tested"],
        id("later")
    );

    // The vault opens as before with the repository in it, and its image carries the repository to another folder.
    vault.open();
    assert!(vault.ask("status", json!({}))["result"].is_object());
    vault.close();
    let (image, restored) = (
        text(&desk.path().join("image")),
        text(&desk.path().join("restored")),
    );
    for words in [
        ["host", "backup", &weave.data, &weave.keys, &image],
        ["host", "restore", &restored, &weave.keys, &image],
    ] {
        let out = output_of(Command::new(env!("CARGO_BIN_EXE_host-node")).args(words));
        assert!(
            out.status.success(),
            "{words:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let restored = Weave {
        data: restored,
        ..weave
    };
    assert_eq!(restored.read("head", &[])["frontier"], back["frontier"]);
    assert_eq!(restored.read("read", &["src/lib.rs"])["text"], LIB);
}

#[test]
fn a_call_that_does_not_read_or_only_reads_writes_no_byte_of_the_vault() {
    let mut vault = Served::opening_bare(|_| ());
    let data = vault.machine.data();
    let text = |path: &Path| path.to_str().unwrap().to_owned();
    let weave = Weave {
        data: text(&data),
        keys: text(&vault.machine.keys()),
        repository: id("repository"),
        place: vault.place.to_string(),
    };
    vault.close();
    weave.act("write", &["a.txt"], b"one\n");
    let first = weave.act("commit", &["The first tree"], b"")["frontier"]
        .as_str()
        .unwrap()
        .to_owned();

    // What a writer that died left behind: its number in the lock file, a torn frame, and a file of no use. A writer's
    // open would take all three away.
    fs::write(data.join("oneiron.writer.lock"), "4194305\n").unwrap();
    let journal = fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_str().unwrap().ends_with("journal"))
        .expect("the store's journal");
    fs::OpenOptions::new()
        .append(true)
        .open(journal)
        .unwrap()
        .write_all(&[0; 5])
        .unwrap();
    let before = files_of(&data);

    let who = [
        "--place",
        &weave.place,
        "--actor",
        "ada",
        "--intent",
        "the proof",
    ];
    let agent = [&who[..], &["--class", "agent"]].concat();
    let but = |flag: &str| {
        who.chunks(2)
            .filter(|pair| pair[0] != flag)
            .flatten()
            .copied()
            .collect::<Vec<_>>()
    };
    for (verb, words) in [
        (
            "delete",
            [&["a.txt"], &but("--actor")[..], &["--actor", "--read-only"]].concat(),
        ),
        (
            "delete",
            [
                &["a.txt"],
                &but("--intent")[..],
                &["--intent", "--read-only"],
            ]
            .concat(),
        ),
        (
            "delete",
            [&["a.txt"], &who[..], &["--session", "--read-only"]].concat(),
        ),
        ("delete", [&["a.txt"], &who[..], &["--read-only"]].concat()),
        (
            "delete",
            [&["a.txt"], &but("--actor")[..], &["--actor", " "]].concat(),
        ),
        ("delete", [&["a.txt"], &agent[..]].concat()),
        (
            "delete",
            [&["a.txt"], &agent[..], &["--model", "m", "--session", "s"]].concat(),
        ),
        (
            "delete",
            [
                &["a.txt"],
                &agent[..],
                &["--model", "m", "--effort", "high", "--session", ""],
            ]
            .concat(),
        ),
        ("set-mode", [&["a.txt", "rwx"], &who[..]].concat()),
        (
            "commit",
            [&["again"], &who[..], &["--tested", "green"]].concat(),
        ),
        ("revert", [&["01"], &who[..]].concat()),
        (
            "export",
            [&["/nowhere.git", "--at", "zz"], &who[..]].concat(),
        ),
        ("export", [&["/nowhere.git"], &agent[..]].concat()),
        (
            "import-push",
            [&["/nowhere.git", "HEAD"], &who[..]].concat(),
        ),
        ("read-range", vec!["a.txt", "one", "2"]),
        ("grep", vec!["one", "--most", "all"]),
        ("git-of", vec!["zz"]),
        ("frontier-of", vec!["zz"]),
        ("pattern", vec!["x", "--language", "cobol"]),
    ] {
        weave.no_call(verb, &words);
        assert!(
            files_of(&data) == before,
            "{verb} {words:?} wrote in the vault"
        );
    }
    for (verb, words) in [("head", &[][..]), ("read", &["a.txt"]), ("ls", &[])] {
        let read = weave.read(verb, &[words, &["--read-only"]].concat());
        assert!(files_of(&data) == before, "{verb} wrote in the vault");
        assert!(verb != "head" || read["frontier"] == *first);
    }

    // The host that serves the vault goes while it is read, again and again: no read takes its place. A lock file that
    // is gone is not made again.
    vault.open();
    let (stop, reads) = (
        std::sync::atomic::AtomicBool::new(false),
        std::sync::atomic::AtomicUsize::new(0),
    );
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !stop.load(std::sync::atomic::Ordering::SeqCst) {
                assert_eq!(weave.read("head", &["--read-only"])["frontier"], *first);
                reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
        });
        for _ in 0..3 {
            let seen = reads.load(std::sync::atomic::Ordering::SeqCst);
            vault.close();
            let holder = fs::read(data.join("oneiron.writer.lock")).unwrap();
            while reads.load(std::sync::atomic::Ordering::SeqCst) < seen + 3 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert_eq!(
                fs::read(data.join("oneiron.writer.lock")).unwrap(),
                holder,
                "a read wrote its own number in the lock"
            );
            vault.open();
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
    });
    vault.close();
    fs::remove_file(data.join("oneiron.writer.lock")).unwrap();
    let before = files_of(&data);
    assert_eq!(weave.read("head", &["--read-only"])["frontier"], *first);
    assert!(files_of(&data) == before);
}

#[test]
fn the_overlap_advice_reads_a_checkout_and_lets_a_ledger_go_once_it_printed_it() {
    let desk = tempfile::tempdir().unwrap();
    let advice = |verb: &str, at: &Path| -> Value {
        let out = output_of(
            Command::new(env!("CARGO_BIN_EXE_host-node"))
                .args(["code-weave", verb])
                .arg(at),
        );
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    git(desk.path(), &["init", "-q", "-b", "main"]);
    fs::write(desk.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(desk.path(), &["add", "-A"]);
    git(desk.path(), &["commit", "-q", "-m", "x"]);
    fs::write(desk.path().join("a.txt"), "one\n2\nthree\n").unwrap();
    let seen = advice("observer", desk.path());
    assert_eq!(
        (&seen["ref"], &seen["files"]),
        (
            &json!("refs/heads/main"),
            &json!({"a.txt": [{"from": 1, "to": 2}]})
        )
    );

    use host_node::code_weave::overlap_wake::queue::{Kind, Ledger, Signal};
    let file = desk.path().join("ledger.json");
    let signal = Signal {
        position: 1,
        report: "r".into(),
        key: "add".into(),
        lines: None,
        kind: Kind::Changed,
        from: "bo".into(),
        text: "changed it".into(),
        repeat: false,
        waiting: false,
    };
    Ledger::open(&file).unwrap().take_in([signal]).unwrap();
    let waits = advice("ledger-waiting", &file);
    assert_eq!(
        (&waits["shown"], &waits["signals"][0]["key"]),
        (&json!(1), &json!("add"))
    );
    assert_eq!(
        advice("ledger-received", &file),
        waits,
        "looking let nothing go"
    );
    assert_eq!(
        advice("ledger-received", &file),
        Value::Null,
        "it was printed once"
    );
    assert_eq!(advice("ledger-waiting", &file)["signals"], json!([]));
}
