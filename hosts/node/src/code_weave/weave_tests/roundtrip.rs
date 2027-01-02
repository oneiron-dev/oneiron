//! The Phase B gate: a tested frontier clones with stock Git byte for byte, and a stock push of the clone lands as
//! operations on the same documents and comes out again as the very commit that was pushed.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use core_rows::memory::EntityId;

use super::*;
use crate::code_weave::git_object::{self, GitOid, MODE_EXEC, MODE_FILE, MODE_LINK};
use crate::code_weave::roundtrip::Landed;
use crate::code_weave::weave::*;
use crate::git_organ::{GitCaller, GitOrganConfig, GitOrganServer, RefFilter, RepoRegistration};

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
const MAIN: &str = "refs/heads/main";

/// Stock git as a peer runs it, its own configuration closed off, whether it succeeds or not.
fn peer_tries(at: &Path, args: &[&str]) -> Output {
    Command::new("git")
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .envs([
            ("GIT_CONFIG_NOSYSTEM", "1"),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_TERMINAL_PROMPT", "0"),
            ("HOME", "/nonexistent"),
        ])
        .args([
            "-c",
            "user.name=Peer",
            "-c",
            "user.email=peer@example.com",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(at)
        .output()
        .unwrap()
}

/// What stock git answers a peer; it succeeds.
pub(super) fn peer(at: &Path, args: &[&str]) -> String {
    let out = peer_tries(at, args);
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// Every file of a worktree as it stands on the disk: its kind, its executable bit, its bytes.
fn on_disk(root: &Path) -> BTreeMap<String, (u32, Vec<u8>)> {
    fn walk(root: &Path, at: &Path, found: &mut BTreeMap<String, (u32, Vec<u8>)>) {
        for entry in fs::read_dir(at).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            if name == ".git" {
                continue;
            } else if meta.is_symlink() {
                found.insert(
                    name,
                    (
                        MODE_LINK,
                        fs::read_link(&path).unwrap().to_str().unwrap().into(),
                    ),
                );
            } else if meta.is_dir() {
                walk(root, &path, found);
            } else {
                let mode = if meta.permissions().mode() & 0o100 != 0 {
                    MODE_EXEC
                } else {
                    MODE_FILE
                };
                found.insert(name, (mode, fs::read(&path).unwrap()));
            }
        }
    }
    let mut found = BTreeMap::new();
    walk(root, root, &mut found);
    found
}

fn tree_of(weave: &CodeWeave, at: FrontierId) -> BTreeMap<String, (u32, Vec<u8>)> {
    let entries = weave.frontier(at).unwrap().entries;
    entries
        .iter()
        .map(|(path, entry)| (path.clone(), (entry.mode(), weave.bytes_of(entry).unwrap())))
        .collect()
}

/// Exports `at` into a new bare repository, checks it with stock git's strictest check, clones it and answers the clone.
fn exported(
    weave: &mut CodeWeave,
    at: FrontierId,
    root: &Path,
    name: &str,
) -> (PathBuf, PathBuf, GitOid) {
    let (bare, clone) = (root.join(format!("{name}.git")), root.join(name));
    let out = weave
        .export_tested(at, &bare, MAIN, &person("olga", "publish", 50))
        .unwrap();
    peer(&bare, &["fsck", "--strict", "--full", "--no-dangling"]);
    peer(
        root,
        &["clone", "-q", "--no-local", bare.to_str().unwrap(), name],
    );
    assert_eq!(peer(&clone, &["rev-parse", "HEAD"]), out.commit.to_string());
    assert_eq!(peer(&clone, &["status", "--porcelain"]), "");
    (bare, clone, out.commit)
}

/// A vault with a tree of every sort of file, edited twice and tested.
fn seeded() -> (CodeWeave, FrontierId) {
    let mut weave = vault();
    let long: Vec<u8> = (0..150_000u32).map(|n| (n * 31 % 256) as u8).collect();
    let files: [(&str, u32, &[u8]); 9] = [
        ("README.md", MODE_FILE, "# Un café\r\n".as_bytes()),
        ("a.b", MODE_FILE, b"before the folder a\n"),
        ("a/deep/er.txt", MODE_FILE, b"no newline at the end"),
        ("a0", MODE_FILE, b""),
        ("assets/logo.bin", MODE_FILE, &long),
        ("bom.txt", MODE_FILE, b"\xef\xbb\xbfmark\n"),
        ("latin.txt", MODE_FILE, b"caf\xe9\n"),
        ("current", MODE_LINK, b"a/deep"),
        ("run.sh", MODE_EXEC, b"#!/bin/sh\necho hi\n"),
    ];
    weave.bring_in(files, &person("olga", "import", 1)).unwrap();
    weave
        .write_file(
            "src/lib.rs",
            MODE_FILE,
            LIB.replace("a + b", "b + a").as_bytes(),
            &agent("ada", "the library", 2),
        )
        .unwrap();
    weave
        .write_file(
            "src/extra.rs",
            MODE_FILE,
            b"pub fn extra() {}\n",
            &agent("ada", "extra", 2),
        )
        .unwrap();
    weave
        .commit(
            "The first tree\n\nWith a body.",
            None,
            &agent("ada", "commit", 3),
        )
        .unwrap();
    weave
        .write_file(
            "src/lib.rs",
            MODE_FILE,
            LIB.as_bytes(),
            &agent("bo", "the usual order", 4),
        )
        .unwrap();
    let tip = weave
        .commit(
            "The usual order",
            Some(id("green")),
            &agent("bo", "commit", 5),
        )
        .unwrap();
    (weave, tip)
}

#[test]
fn code_weave_direction_one_a_tested_frontier_clones_with_stock_git_byte_for_byte() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, tip) = seeded();
    let (_, clone, commit) = exported(&mut weave, tip, tmp.path(), "one");
    assert_eq!(on_disk(&clone), tree_of(&weave, tip));
    assert_eq!(
        peer(&clone, &["rev-list", "--count", "HEAD"]),
        "2",
        "the history is exported too"
    );
    assert_eq!(
        peer(&clone, &["log", "-1", "--format=%s|%at"]),
        "The usual order|5"
    );
    assert!(
        !peer(&clone, &["log", "--format=%an %ae"]).contains("ada"),
        "the actor's name stays in the vault"
    );

    let (_, _, again) = exported(&mut weave, tip, tmp.path(), "two");
    assert_eq!(
        again, commit,
        "one frontier is one commit, however often it is written"
    );
    assert_eq!(
        (weave.frontier_of(commit), weave.git_of(tip).unwrap().commit),
        (Some(tip), commit),
        "the map reads both ways"
    );
    let untested = weave
        .commit("not tested", None, &agent("bo", "commit", 6))
        .unwrap();
    assert!(matches!(
        weave.export_tested(
            untested,
            &tmp.path().join("no.git"),
            MAIN,
            &person("olga", "publish", 7)
        ),
        Err(WeaveError::NotTested(_))
    ));
}

fn writer(principal: &str) -> GitCaller {
    GitCaller {
        principal: principal.into(),
        can_read: true,
        can_push: true,
        can_force_push: false,
        allowed_refs: RefFilter::All,
    }
}

#[test]
fn code_weave_direction_two_a_stock_push_through_the_vaults_door_lands_on_the_same_documents_and_comes_out_the_same_commit()
 {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, tip) = seeded();
    let (bare, _, old) = exported(&mut weave, tip, tmp.path(), "out");
    let lib = weave.file_at("src/lib.rs").unwrap();
    let extra = weave.file_at("src/extra.rs").unwrap();
    let read = weave.read(lib, None).unwrap();
    let at_twice = read.cursor(LIB.find("pub fn twice").unwrap());

    // The vault's own Smart-HTTP door serves the exported repository; the peer is stock git over the wire.
    let mut config = GitOrganConfig::default();
    config
        .register_repo("code", RepoRegistration::writable(&bare))
        .unwrap();
    config
        .policy
        .add_grant("code", "token-of-pat", writer("pat"))
        .unwrap();
    let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
    let url = server.repo_url("code").unwrap();
    let auth = ["-c", "http.extraHeader=Authorization: Bearer token-of-pat"];
    peer(
        tmp.path(),
        &[&auth[..], &["clone", "-q", &url, "work"]].concat(),
    );
    let work = tmp.path().join("work");

    // Commit one: rename and edit one document, add a text file, flip a mode, edit a file that was bytes.
    fs::create_dir(work.join("core")).unwrap();
    peer(&work, &["mv", "src/lib.rs", "core/lib.rs"]);
    let edited = LIB.replace("    add(a, a)\n", "    add(a, a) // doubled\n");
    fs::write(work.join("core/lib.rs"), &edited).unwrap();
    fs::write(work.join("added.py"), "def f():\n    return 1\n").unwrap();
    fs::set_permissions(work.join("run.sh"), fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(work.join("README.md"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(work.join("a/deep/er.txt"), "a newline at the end\n").unwrap();
    peer(&work, &["add", "-A"]);
    peer(&work, &["commit", "-qm", "Move the library"]);
    // Commit two: delete a document, add a binary blob and a link, and a file with a name only git's own order places.
    peer(&work, &["rm", "-q", "src/extra.rs", "bom.txt"]);
    fs::write(work.join("blob.bin"), b"\x00\x01\xfe\xff").unwrap();
    symlink("core/lib.rs", work.join("lib")).unwrap();
    fs::write(work.join("core.rs"), "mod core;\n").unwrap();
    peer(&work, &["add", "-A"]);
    peer(&work, &["commit", "-qm", "Clean up", "-m", "With a body."]);
    peer(
        &work,
        &[&auth[..], &["push", "-q", "origin", "HEAD:main"]].concat(),
    );

    // The door says who pushed what; that, and no word of the peer's commit, is the actor.
    let audit = server
        .push_audit_log()
        .pop()
        .expect("the door recorded the push");
    let update = audit
        .updates
        .iter()
        .find(|update| update.ref_name == MAIN)
        .unwrap();
    assert_eq!(
        (audit.principal.as_str(), GitOid::parse(&update.old_oid)),
        ("pat", Some(old))
    );
    let new = GitOid::parse(&update.new_oid).unwrap();
    let landed = weave
        .import_push(&bare, Some(old), new, &person(&audit.principal, "push", 60))
        .unwrap();

    assert_eq!(landed.frontiers.len(), 2);
    assert_eq!(
        weave.file_at("core/lib.rs"),
        Some(lib),
        "the moved file is the same document"
    );
    assert_eq!(
        landed.renamed,
        [(lib, "src/lib.rs".to_owned(), "core/lib.rs".to_owned())]
    );
    assert_eq!(weave.file_at("src/extra.rs"), None);
    assert!(
        weave.meta(extra).unwrap().unwrap().deleted && weave.read(extra, None).is_some(),
        "deleted from the tree, kept in the vault"
    );
    assert_eq!(
        weave.cursor_offset(lib, None, &at_twice),
        edited.find("pub fn twice"),
        "a cursor follows through a push and a rename"
    );
    let blame = weave.blame(lib, None).unwrap();
    let pats: Vec<&BlameRun> = blame
        .iter()
        .filter(|run| run.op.by.actor == "pat")
        .collect();
    let wrote: usize = pats.iter().map(|run| run.to - run.from).sum();
    assert_eq!(
        wrote,
        " // doubled".len(),
        "only what was typed is the pusher's: {pats:?}"
    );
    assert_eq!(pats[0].op.by.intent, "Move the library");
    let head = weave.head().unwrap();
    assert_eq!(tree_of(&weave, head), on_disk(&work));

    // Out again, into a repository that never saw the push.
    weave
        .mark_tested(head, id("green again"), &person("olga", "tested", 61))
        .unwrap();
    let (_, clone, commit) = exported(&mut weave, head, tmp.path(), "again");
    assert_eq!(
        commit, new,
        "the same commit, so every byte of every object under it"
    );
    assert_eq!(on_disk(&clone), on_disk(&work));
    assert_eq!(
        peer(&clone, &["log", "--format=%H %an %s"]),
        peer(&work, &["log", "--format=%H %an %s"])
    );

    // And back to the tree before the push, byte for byte.
    let back = weave
        .revert(tip, &person("olga", "the push broke a user", 70))
        .unwrap();
    let (_, clone, _) = exported(&mut weave, back, tmp.path(), "back");
    assert_eq!(on_disk(&clone), tree_of(&weave, tip));
    assert_eq!(
        peer(&clone, &["rev-parse", "HEAD^{tree}"]),
        peer(&clone, &["rev-parse", &format!("{old}^{{tree}}")])
    );
    assert_eq!(
        weave.cursor_offset(lib, None, &at_twice),
        LIB.find("pub fn twice")
    );
}

/// A vault of two text files, exported, and a clone of it on the disk to push from.
fn cloned(root: &Path) -> (CodeWeave, PathBuf, PathBuf, GitOid) {
    let mut weave = vault();
    weave
        .write_file(
            "x.txt",
            MODE_FILE,
            b"one\ntwo\nthree\nfour\nfive\n",
            &agent("ada", "x", 1),
        )
        .unwrap();
    weave
        .write_file("y.txt", MODE_FILE, b"why\n", &agent("ada", "y", 1))
        .unwrap();
    let tip = weave
        .commit("start", Some(id("green")), &agent("ada", "commit", 2))
        .unwrap();
    let (bare, clone, old) = exported(&mut weave, tip, root, "w");
    (weave, bare, clone, old)
}

fn push(weave: &mut CodeWeave, bare: &Path, work: &Path, old: GitOid) -> Woven<Landed> {
    peer(work, &["push", "-q", "-f", "origin", "HEAD:main"]);
    let new = git_object::ref_oid(bare, MAIN).unwrap().unwrap();
    weave.import_push(bare, Some(old), new, &person("pat", "push", 9))
}

#[test]
fn code_weave_a_pushed_merge_joins_both_lines_of_a_document_and_comes_out_the_same_commit() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = cloned(tmp.path());
    let x = weave.file_at("x.txt").unwrap();
    peer(&work, &["checkout", "-qb", "side"]);
    fs::write(work.join("x.txt"), "ONE\ntwo\nthree\nfour\nfive\n").unwrap();
    peer(&work, &["mv", "y.txt", "z.txt"]);
    peer(&work, &["commit", "-qam", "side"]);
    peer(&work, &["checkout", "-q", "main"]);
    fs::write(work.join("x.txt"), "one\ntwo\nthree\nfour\nFIVE\n").unwrap();
    peer(&work, &["commit", "-qam", "main"]);
    peer(&work, &["merge", "-q", "--no-ff", "-m", "both", "side"]);
    let landed = push(&mut weave, &bare, &work, old).unwrap();
    assert_eq!(landed.frontiers.len(), 3);
    let head = weave.head().unwrap();
    assert_eq!(weave.frontier(head).unwrap().parents.len(), 2);
    assert_eq!(weave.file_at("x.txt"), Some(x));
    assert_eq!(
        weave.read(x, None).unwrap().text,
        "ONE\ntwo\nthree\nfour\nFIVE\n",
        "the live document is the merge"
    );
    assert_eq!(tree_of(&weave, head), on_disk(&work));
    for frontier in landed.frontiers {
        weave
            .mark_tested(frontier, id("green"), &person("olga", "tested", 10))
            .unwrap();
    }
    let (_, clone, commit) = exported(&mut weave, head, tmp.path(), "merged");
    assert_eq!(commit.to_string(), peer(&work, &["rev-parse", "HEAD"]));
    assert_eq!(on_disk(&clone), on_disk(&work));
}

#[test]
fn code_weave_a_push_keeps_what_a_writer_of_the_vault_typed_meanwhile() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = cloned(tmp.path());
    weave
        .write_file(
            "x.txt",
            MODE_FILE,
            b"one\ntwo\nthree\nfour\nfive\nsix\n",
            &agent("ada", "six", 5),
        )
        .unwrap();
    fs::write(work.join("x.txt"), "zero\none\ntwo\nthree\nfour\nfive\n").unwrap();
    peer(&work, &["commit", "-qam", "zero"]);
    push(&mut weave, &bare, &work, old).unwrap();
    let x = weave.file_at("x.txt").unwrap();
    assert_eq!(
        weave.read(x, None).unwrap().text,
        "zero\none\ntwo\nthree\nfour\nfive\nsix\n",
        "both are live"
    );
    assert_eq!(
        tree_of(&weave, weave.head().unwrap()),
        on_disk(&work),
        "the commit is what was pushed, and no more"
    );
}

/// A vault of one text file brought in and committed as bytes, exported, and a clone of it to push from. A writer of
/// the vault has edited the file since and has not committed.
fn brought_in_and_edited(root: &Path) -> (CodeWeave, PathBuf, PathBuf, GitOid) {
    let mut weave = vault();
    let file = ("p.txt", MODE_FILE, b"one\ntwo\nthree\n".as_slice());
    weave
        .bring_in([file], &person("olga", "import", 1))
        .unwrap();
    let tip = weave
        .commit("start", Some(id("green")), &person("olga", "commit", 2))
        .unwrap();
    let (bare, clone, old) = exported(&mut weave, tip, root, "w");
    weave
        .write_file(
            "p.txt",
            MODE_FILE,
            b"one\ntwo of the vault\nthree\n",
            &agent("ada", "two", 5),
        )
        .unwrap();
    (weave, bare, clone, old)
}

/// The same vault opened again: what stands is read from its rows alone.
fn reopened(weave: CodeWeave) -> CodeWeave {
    let (store, write) = weave.close();
    let place = Place::whole_world(id("world"));
    CodeWeave::open(
        store,
        write.unwrap(),
        place,
        id("machine"),
        id("repository"),
    )
    .unwrap()
}

#[test]
fn code_weave_a_push_joins_the_document_a_writer_opened_for_a_brought_in_file_and_has_not_committed()
 {
    // Where the peer leaves the file, its text there, and the words of it that are the peer's.
    for (to, pushed, theirs) in [
        ("p.txt", "one\ntwo of the peer\nthree\n", "of the peer"),
        ("q.txt", "zero\none\ntwo\nthree\n", "zero\n"),
        ("q.txt", "one\ntwo\nthree\n", "three\n"),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut weave, bare, work, old) = brought_in_and_edited(tmp.path());
        let p = weave.file_at("p.txt").unwrap();
        if to != "p.txt" {
            peer(&work, &["mv", "p.txt", to]);
        }
        fs::write(work.join(to), pushed).unwrap();
        peer(&work, &["commit", "-qam", "theirs"]);
        let landed = push(&mut weave, &bare, &work, old).unwrap();
        assert!(
            landed.opened.is_empty() && landed.edited.iter().all(|file| *file == p),
            "no second document: {landed:?}"
        );
        let weave = reopened(weave);
        assert_eq!(
            (weave.live().len(), weave.file_at(to)),
            (1, Some(p)),
            "{to}"
        );
        let text = weave.read(p, None).unwrap().text;
        assert!(
            text.contains("of the vault") && text.contains(theirs),
            "both are live: {text:?}"
        );
        assert_eq!(
            tree_of(&weave, weave.head().unwrap()),
            on_disk(&work),
            "the commit is what was pushed, and no more"
        );
    }
}

#[test]
fn code_weave_a_push_that_cannot_join_an_uncommitted_document_is_refused_and_hides_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = brought_in_and_edited(tmp.path());
    let (live, head) = (weave.live().clone(), weave.head());
    fs::write(work.join("p.txt"), b"\x00\x01").unwrap();
    peer(&work, &["commit", "-qam", "no text"]);
    assert!(matches!(
        push(&mut weave, &bare, &work, old),
        Err(WeaveError::PathTaken(path)) if path == "p.txt"
    ));
    let weave = reopened(weave);
    assert_eq!((weave.live(), weave.head()), (&live, head));
}

/// One commit of the peer: each path written, or taken away.
fn commit_of(work: &Path, files: &[(&str, Option<&[u8]>)]) {
    for (path, bytes) in files {
        match bytes {
            Some(bytes) => fs::write(work.join(path), bytes).unwrap(),
            None => fs::remove_file(work.join(path)).unwrap(),
        }
    }
    peer(work, &["add", "-A"]);
    peer(work, &["commit", "-qm", "theirs"]);
}

/// The push of `work` is refused for `path`, and the vault opened again stands as it stood.
fn refused(mut weave: CodeWeave, bare: &Path, work: &Path, old: GitOid, path: &str) -> CodeWeave {
    let (live, head) = (weave.live().clone(), weave.head());
    let answer = push(&mut weave, bare, work, old);
    assert!(
        matches!(&answer, Err(WeaveError::PathTaken(taken)) if taken == path),
        "{answer:?}"
    );
    let weave = reopened(weave);
    assert_eq!((weave.live(), weave.head()), (&live, head));
    weave
}

/// The bytes the vault holds at a path that is no document.
fn live_bytes(weave: &CodeWeave, path: &str) -> Vec<u8> {
    match weave.live()[path] {
        Live::Bytes { hash, .. } => weave.blob(&hash).unwrap(),
        document => panic!("bytes stand at {path}: {document:?}"),
    }
}

#[test]
fn code_weave_a_push_to_a_path_where_the_vault_put_other_bytes_over_bytes_is_refused_and_one_elsewhere_lands()
 {
    let mine = b"\x00of the vault".as_slice();
    let start = |root: &Path| {
        let mut weave = vault();
        let file = ("p.bin", MODE_FILE, b"\x00first".as_slice());
        weave
            .bring_in([file], &person("olga", "import", 1))
            .unwrap();
        let tip = weave
            .commit("start", Some(id("green")), &person("olga", "commit", 2))
            .unwrap();
        let (bare, clone, old) = exported(&mut weave, tip, root, "w");
        weave
            .write_file("p.bin", MODE_FILE, mine, &agent("ada", "mine", 5))
            .unwrap();
        (weave, bare, clone, old)
    };
    for theirs in [Some(b"\x00of the peer".as_slice()), Some(b"text\n"), None] {
        let tmp = tempfile::tempdir().unwrap();
        let (weave, bare, work, old) = start(tmp.path());
        // The last commit says nothing of the path: the one before it does.
        commit_of(&work, &[("p.bin", theirs), ("other.txt", Some(b"more\n"))]);
        commit_of(&work, &[("other.txt", Some(b"and more\n"))]);
        let weave = refused(weave, &bare, &work, old, "p.bin");
        assert_eq!(live_bytes(&weave, "p.bin"), mine);
    }
    let tmp = tempfile::tempdir().unwrap();
    let (weave, bare, work, old) = start(tmp.path());
    fs::set_permissions(work.join("p.bin"), fs::Permissions::from_mode(0o755)).unwrap();
    peer(&work, &["commit", "-qam", "a mode alone"]);
    refused(weave, &bare, &work, old, "p.bin");

    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = start(tmp.path());
    commit_of(&work, &[("other.txt", Some(b"more\n"))]);
    push(&mut weave, &bare, &work, old).unwrap();
    assert_eq!(live_bytes(&reopened(weave), "p.bin"), mine);
}

#[test]
fn code_weave_a_push_to_a_path_where_the_vault_put_bytes_in_place_of_a_document_is_refused() {
    let mine = b"\x00of the vault".as_slice();
    for theirs in [Some(b"\x00of the peer".as_slice()), Some(b"text\n"), None] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut weave, bare, work, old) = cloned(tmp.path());
        weave
            .write_file("x.txt", MODE_FILE, mine, &agent("ada", "mine", 5))
            .unwrap();
        commit_of(&work, &[("x.txt", theirs)]);
        let weave = refused(weave, &bare, &work, old, "x.txt");
        assert_eq!(live_bytes(&weave, "x.txt"), mine);
    }
}

#[test]
fn code_weave_a_push_that_adds_a_path_and_takes_it_away_again_is_refused_where_the_vault_has_a_new_file()
 {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = cloned(tmp.path());
    let mine = b"\x00of the vault".as_slice();
    weave
        .write_file("new.bin", MODE_FILE, mine, &agent("ada", "mine", 5))
        .unwrap();
    commit_of(&work, &[("new.bin", Some(b"\x00of the peer"))]);
    commit_of(&work, &[("new.bin", None)]);
    let weave = refused(weave, &bare, &work, old, "new.bin");
    assert_eq!(live_bytes(&weave, "new.bin"), mine);
}

/// A vault of two commits, exported, and a clone of it to push from: what `path` holds in the first and in the second,
/// the head. `brought_in`: as bytes, text or not.
fn of_two_commits(
    root: &Path,
    path: &str,
    holds: [Option<&[u8]>; 2],
    brought_in: bool,
) -> (CodeWeave, PathBuf, PathBuf, GitOid) {
    let mut weave = vault();
    weave
        .write_file(
            "other.txt",
            MODE_FILE,
            b"other\n",
            &agent("ada", "other", 1),
        )
        .unwrap();
    let mut tip = None;
    for (bytes, at) in holds.into_iter().zip(2..) {
        let act = person("olga", "a commit", at);
        if weave.live().contains_key(path) {
            weave.delete(path, &act).unwrap();
        }
        match bytes {
            Some(bytes) if brought_in => weave.bring_in([(path, MODE_FILE, bytes)], &act).unwrap(),
            Some(bytes) => weave.write_file(path, MODE_FILE, bytes, &act).unwrap(),
            None => {}
        }
        tip = Some(weave.commit("a commit", Some(id("green")), &act).unwrap());
    }
    let (bare, clone, old) = exported(&mut weave, tip.unwrap(), root, "w");
    (weave, bare, clone, old)
}

/// The peer merges the head into the commit before it, with no fast-forward: one commit whose first parent is the older
/// one, whose second is the head, and whose tree is the head's.
fn merge_the_head_into_its_parent(work: &Path) {
    peer(work, &["checkout", "-q", "--detach", "main~1"]);
    peer(work, &["merge", "-q", "--no-ff", "-m", "both", "main"]);
    assert_eq!(
        peer(work, &["rev-parse", "HEAD^@", "HEAD^{tree}"]),
        peer(work, &["rev-parse", "main~1", "main", "main^{tree}"])
    );
}

#[test]
fn code_weave_a_merge_of_the_head_into_an_older_commit_is_refused_where_the_vault_put_other_bytes()
{
    let tmp = tempfile::tempdir().unwrap();
    let holds = [Some(b"\x00first".as_slice()), Some(b"\x00second")];
    let (mut weave, bare, work, old) = of_two_commits(tmp.path(), "p.bin", holds, true);
    let mine = b"\x00of the vault".as_slice();
    weave
        .write_file("p.bin", MODE_FILE, mine, &agent("ada", "mine", 5))
        .unwrap();
    merge_the_head_into_its_parent(&work);
    let weave = refused(weave, &bare, &work, old, "p.bin");
    assert_eq!(live_bytes(&weave, "p.bin"), mine);
}

#[test]
fn code_weave_a_merge_of_the_head_into_an_older_commit_is_refused_where_the_vault_has_a_new_file_the_head_deleted()
 {
    let tmp = tempfile::tempdir().unwrap();
    let holds = [Some(b"\x00first".as_slice()), None];
    let (mut weave, bare, work, old) = of_two_commits(tmp.path(), "p.bin", holds, true);
    let mine = b"\x00of the vault".as_slice();
    weave
        .write_file("p.bin", MODE_FILE, mine, &agent("ada", "mine", 5))
        .unwrap();
    merge_the_head_into_its_parent(&work);
    let weave = refused(weave, &bare, &work, old, "p.bin");
    assert_eq!(live_bytes(&weave, "p.bin"), mine);
}

#[test]
fn code_weave_a_merge_of_the_head_into_an_older_commit_is_refused_where_the_vault_has_another_document()
 {
    // The head holds the path as bytes the document never read as, or as a document that is another file.
    for brought_in in [true, false] {
        let tmp = tempfile::tempdir().unwrap();
        let holds = [Some(b"first\n".as_slice()), Some(b"second\n")];
        let (mut weave, bare, work, old) = of_two_commits(tmp.path(), "p.txt", holds, brought_in);
        let (mine, act) = ("of the vault\n", agent("ada", "mine", 5));
        weave.delete("p.txt", &act).unwrap();
        weave
            .write_file("p.txt", MODE_FILE, mine.as_bytes(), &act)
            .unwrap();
        let p = weave.file_at("p.txt").unwrap();
        merge_the_head_into_its_parent(&work);
        let weave = refused(weave, &bare, &work, old, "p.txt");
        assert_eq!(weave.file_at("p.txt"), Some(p), "{brought_in}");
        assert_eq!(weave.read(p, None).unwrap().text, mine, "{brought_in}");
    }
}

#[test]
fn code_weave_a_merge_that_drops_bytes_only_its_second_parent_holds_takes_them_from_the_live_tree()
{
    let tmp = tempfile::tempdir().unwrap();
    let holds = [None, Some(b"\x00second".as_slice())];
    let (mut weave, bare, work, old) = of_two_commits(tmp.path(), "p.bin", holds, true);
    merge_the_head_into_its_parent(&work);
    peer(&work, &["rm", "-q", "p.bin"]);
    peer(
        &work,
        &["commit", "-q", "--amend", "-m", "both, without it"],
    );
    push(&mut weave, &bare, &work, old).unwrap();
    let live = reopened(weave).live().clone();
    assert_eq!(live.keys().collect::<Vec<_>>(), ["other.txt"]);
}

/// The document that was at `p.txt` is deleted, `other.txt` alone is live, and the vault's next commit does not put
/// `p.txt` back.
fn p_txt_is_gone_for_good(weave: CodeWeave, document: EntityId) {
    let mut weave = reopened(weave);
    assert_eq!(weave.file_at("p.txt"), None);
    assert_eq!(weave.live().keys().collect::<Vec<_>>(), ["other.txt"]);
    assert!(weave.meta(document).unwrap().unwrap().deleted);
    let next = weave
        .commit("next", None, &agent("ada", "commit", 11))
        .unwrap();
    let entries = weave.frontier(next).unwrap().entries;
    assert_eq!(entries.keys().collect::<Vec<_>>(), ["other.txt"]);
}

#[test]
fn code_weave_a_merge_that_drops_a_document_only_its_second_parent_holds_takes_it_from_the_live_tree()
 {
    let tmp = tempfile::tempdir().unwrap();
    let holds = [None, Some(b"second\n".as_slice())];
    let (mut weave, bare, work, old) = of_two_commits(tmp.path(), "p.txt", holds, false);
    let p = weave.file_at("p.txt").expect("the head has a document");
    merge_the_head_into_its_parent(&work);
    peer(&work, &["rm", "-q", "p.txt"]);
    peer(
        &work,
        &["commit", "-q", "--amend", "-m", "both, without it"],
    );
    push(&mut weave, &bare, &work, old).unwrap();
    p_txt_is_gone_for_good(weave, p);
}

#[test]
fn code_weave_a_merge_that_settles_a_deletion_against_the_vaults_committed_edit_as_deleted_deletes_the_document()
 {
    let tmp = tempfile::tempdir().unwrap();
    let mut weave = vault();
    let act = agent("ada", "start", 1);
    weave
        .write_file("other.txt", MODE_FILE, b"other\n", &act)
        .unwrap();
    let brought_in = ("p.txt", MODE_FILE, b"one\ntwo\n".as_slice());
    weave.bring_in([brought_in], &act).unwrap();
    assert_eq!(live_bytes(&weave, "p.txt"), b"one\ntwo\n");
    weave.commit("start", None, &act).unwrap();
    let act = agent("ada", "an edit", 2);
    weave
        .write_file("p.txt", MODE_FILE, b"one\ntwo of the vault\n", &act)
        .unwrap();
    let p = weave.file_at("p.txt").expect("the edit opens a document");
    let head = weave.commit("an edit", Some(id("green")), &act).unwrap();
    let (bare, work, old) = exported(&mut weave, head, tmp.path(), "w");

    peer(&work, &["checkout", "-q", "--detach", "main~1"]);
    commit_of(&work, &[("p.txt", None)]);
    let merge = peer_tries(&work, &["merge", "-q", "--no-ff", "main"]);
    assert!(!merge.status.success(), "deleted here, edited there");
    assert_eq!(peer(&work, &["status", "--porcelain"]), "DU p.txt");
    peer(&work, &["rm", "-q", "p.txt"]);
    peer(&work, &["commit", "-qm", "both, without it"]);
    push(&mut weave, &bare, &work, old).unwrap();
    p_txt_is_gone_for_good(weave, p);
}

#[test]
fn code_weave_an_uncommitted_document_moves_with_its_file_and_a_later_file_at_the_old_path_is_another()
 {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = brought_in_and_edited(tmp.path());
    let p = weave.file_at("p.txt").unwrap();
    peer(&work, &["mv", "p.txt", "q.txt"]);
    peer(&work, &["commit", "-qm", "move"]);
    let (edited, other) = ("one\ntwo\nthree\nfour\n", "a file of its own\n");
    commit_of(
        &work,
        &[
            ("q.txt", Some(edited.as_bytes())),
            ("p.txt", Some(other.as_bytes())),
        ],
    );
    push(&mut weave, &bare, &work, old).unwrap();

    let weave = reopened(weave);
    let text = |file| weave.read(file, None).unwrap().text;
    assert_eq!(weave.file_at("q.txt"), Some(p), "the file that moved");
    assert_eq!(text(p), "one\ntwo of the vault\nthree\nfour\n");
    let new = weave.file_at("p.txt").expect("the new file is live");
    assert_ne!(new, p);
    assert_eq!(text(new), other, "nothing of the vault's edit is in it");
    assert_eq!(tree_of(&weave, weave.head().unwrap()), on_disk(&work));
}

#[test]
fn code_weave_a_push_that_leaves_an_uncommitted_document_no_path_is_refused_before_it_writes() {
    let (edited, other) = (
        b"one\ntwo\nthree\nfour\n".as_slice(),
        b"a file of its own\n".as_slice(),
    );
    // The file is taken away and another is made at its path; the same, merged with a line that still has the file,
    // whichever of the two comes first; and the file is edited, which joins the document, and then taken away.
    for (first, second, merged_into) in [
        (None, Some(other), None),
        (None, Some(other), Some("main")),
        (None, Some(other), Some("side")),
        (Some(edited), None, None),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let (weave, bare, work, old) = brought_in_and_edited(tmp.path());
        let p = weave.file_at("p.txt").unwrap();
        peer(&work, &["branch", "side"]);
        commit_of(&work, &[("p.txt", first)]);
        commit_of(&work, &[("p.txt", second)]);
        if let Some(into) = merged_into {
            peer(&work, &["checkout", "-q", "side"]);
            commit_of(&work, &[("side.txt", Some(b"side\n"))]);
            peer(&work, &["checkout", "-q", into]);
            let from = if into == "main" { "side" } else { "main" };
            peer(&work, &["merge", "-q", "--no-ff", "-m", "both", from]);
        }
        let weave = refused(weave, &bare, &work, old, "p.txt");
        assert_eq!(
            weave.read(p, None).unwrap().text,
            "one\ntwo of the vault\nthree\n"
        );
    }
    // Taken away and nothing in its place: the document has the path to itself.
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = brought_in_and_edited(tmp.path());
    let p = weave.file_at("p.txt").unwrap();
    commit_of(&work, &[("p.txt", None), ("other.txt", Some(other))]);
    push(&mut weave, &bare, &work, old).unwrap();
    assert_eq!(reopened(weave).file_at("p.txt"), Some(p));
}

#[test]
fn code_weave_a_pushed_merge_leaves_an_uncommitted_document_where_the_side_that_moved_its_file_has_it()
 {
    // The merge drops the old path, or keeps the file there too.
    for keeps in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut weave, bare, work, old) = brought_in_and_edited(tmp.path());
        let p = weave.file_at("p.txt").unwrap();
        peer(&work, &["checkout", "-qb", "side"]);
        peer(&work, &["mv", "p.txt", "q.txt"]);
        commit_of(&work, &[("q.txt", Some(b"one\ntwo\nthree\nfour\n"))]);
        peer(&work, &["checkout", "-q", "main"]);
        commit_of(&work, &[("other.txt", Some(b"more\n"))]);
        peer(&work, &["merge", "-q", "--no-ff", "--no-commit", "side"]);
        if keeps {
            peer(&work, &["checkout", "HEAD", "--", "p.txt"]);
        }
        peer(&work, &["commit", "-qm", "both"]);
        push(&mut weave, &bare, &work, old).unwrap();

        let weave = reopened(weave);
        assert_eq!(weave.file_at("q.txt"), Some(p), "{keeps}");
        assert_eq!(
            weave.read(p, None).unwrap().text,
            "one\ntwo of the vault\nthree\nfour\n"
        );
        if keeps {
            assert_eq!(live_bytes(&weave, "p.txt"), b"one\ntwo\nthree\n");
        }
        assert_eq!(tree_of(&weave, weave.head().unwrap()), on_disk(&work));
    }
}

#[test]
fn code_weave_a_pushed_merge_that_keeps_one_file_at_two_paths_makes_it_two_documents() {
    let (ours, theirs) = (
        "one\ntwo\nthree\nfour\nFIVE\n",
        "ONE\ntwo\nthree\nfour\nfive\n",
    );
    // Where the main line has the file, and where the side has it: neither depends on the order of the names.
    for (main, side) in [("x.txt", "z.txt"), ("x.txt", "a.txt"), ("a.txt", "z.txt")] {
        let tmp = tempfile::tempdir().unwrap();
        let (mut weave, bare, work, old) = cloned(tmp.path());
        let x = weave.file_at("x.txt").unwrap();
        peer(&work, &["checkout", "-qb", "side"]);
        peer(&work, &["mv", "x.txt", side]);
        fs::write(work.join(side), theirs).unwrap();
        peer(&work, &["commit", "-qam", "side"]);
        peer(&work, &["checkout", "-q", "main"]);
        if main != "x.txt" {
            peer(&work, &["mv", "x.txt", main]);
        }
        fs::write(work.join(main), ours).unwrap();
        peer(&work, &["commit", "-qam", "main"]);
        peer(&work, &["merge", "-q", "--no-commit", "-s", "ours", "side"]);
        peer(&work, &["checkout", "side", "--", side]);
        peer(&work, &["commit", "-qm", "both"]);
        push(&mut weave, &bare, &work, old).unwrap();

        let mut weave = reopened(weave);
        let (kept, other) = (
            weave.file_at(main).expect("the main line's path is live"),
            weave.file_at(side).expect("the side's path is live"),
        );
        assert_eq!(kept, x, "the first parent's path keeps the document");
        assert_ne!(other, x, "the other path is a document of its own");
        let text = |weave: &CodeWeave, file| weave.read(file, None).unwrap().text;
        assert_eq!(
            (text(&weave, kept), text(&weave, other)),
            (ours.to_owned(), theirs.to_owned())
        );
        assert_eq!(tree_of(&weave, weave.head().unwrap()), on_disk(&work));
        // The vault's next commit, with an edit of one, holds both.
        weave
            .write_file(main, MODE_FILE, b"mine\n", &agent("ada", "mine", 10))
            .unwrap();
        let next = weave
            .commit("next", None, &agent("ada", "commit", 11))
            .unwrap();
        fs::write(work.join(main), "mine\n").unwrap();
        assert_eq!(tree_of(&weave, next), on_disk(&work));
    }
}

#[test]
fn code_weave_a_push_the_tree_cannot_hold_is_refused_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = cloned(tmp.path());
    let (live, head) = (weave.live().clone(), weave.head());
    let base = peer(&work, &["rev-parse", "HEAD"]);
    fs::write(work.join("fine.txt"), "fine\n").unwrap();
    peer(&work, &["add", "-A"]);
    peer(&work, &["commit", "-qm", "fine"]);
    peer(
        &work,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{base},sub"),
        ],
    );
    peer(&work, &["commit", "-qm", "a submodule"]);
    assert!(matches!(
        push(&mut weave, &bare, &work, old),
        Err(WeaveError::Unsupported { .. })
    ));
    assert_eq!(
        (weave.live(), weave.head()),
        (&live, head),
        "the good commit before it wrote nothing either"
    );

    peer(&work, &["reset", "-q", "--hard", &base]);
    peer(&work, &["commit", "-q", "--amend", "-m", "rewritten"]);
    assert!(matches!(
        push(&mut weave, &bare, &work, old),
        Err(WeaveError::NotFastForward)
    ));
    let other = GitOid::parse(&"1".repeat(40)).unwrap();
    assert!(matches!(
        push(&mut weave, &bare, &work, other),
        Err(WeaveError::Stale { .. })
    ));
}

#[test]
fn code_weave_two_files_that_could_each_be_the_moved_one_are_neither() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, bare, work, old) = cloned(tmp.path());
    let y = weave.file_at("y.txt").unwrap();
    fs::copy(work.join("y.txt"), work.join("y1.txt")).unwrap();
    fs::rename(work.join("y.txt"), work.join("y2.txt")).unwrap();
    peer(&work, &["add", "-A"]);
    peer(&work, &["commit", "-qm", "which one moved?"]);
    let landed = push(&mut weave, &bare, &work, old).unwrap();
    assert!(landed.renamed.is_empty() && landed.opened.len() == 2);
    assert!(weave.meta(y).unwrap().unwrap().deleted);
    assert_eq!(tree_of(&weave, weave.head().unwrap()), on_disk(&work));
}

#[test]
fn code_weave_neither_way_of_the_round_trip_takes_an_act_that_leaves_out_who_made_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut weave, tip) = seeded();
    let (bare, clone, old) = exported(&mut weave, tip, tmp.path(), "out");
    fs::write(clone.join("more.txt"), "more\n").unwrap();
    peer(&clone, &["add", "-A"]);
    peer(&clone, &["commit", "-q", "-m", "More"]);
    peer(&clone, &["push", "-q", "origin", "HEAD:main"]);
    let new = GitOid::parse(&peer(&clone, &["rev-parse", "HEAD"])).unwrap();

    let moves = weave.head_moves().unwrap();
    let no = tmp.path().join("no.git");
    let whole = agent("ada", "push", 9);
    let without = |change: fn(&mut Provenance)| {
        let mut act = whole.clone();
        change(&mut act.by);
        act
    };
    for act in [
        without(|by| by.actor = " ".into()),
        without(|by| by.intent = String::new()),
        without(|by| by.model = None),
        without(|by| by.effort = Some(String::new())),
        without(|by| by.session_id = String::new()),
    ] {
        assert!(
            matches!(
                weave.export(tip, &no, MAIN, &act),
                Err(WeaveError::Provenance(_))
            ),
            "{act:?}"
        );
        assert!(
            matches!(
                weave.export_tested(tip, &no, MAIN, &act),
                Err(WeaveError::Provenance(_))
            ),
            "{act:?}"
        );
        assert!(
            matches!(
                weave.import_push(&bare, Some(old), new, &act),
                Err(WeaveError::Provenance(_))
            ),
            "{act:?}"
        );
    }
    assert!(
        !no.exists()
            && weave.head() == Some(tip)
            && weave.head_moves().unwrap() == moves
            && weave.frontier_of(new).is_none()
    );
    weave.import_push(&bare, Some(old), new, &whole).unwrap();
}
