//! PND-001: the Git door is held to stock Git's own behaviour.
//!
//! Every case runs the SAME stock `git` client commands against two copies of one repository: the ORACLE, a plain
//! bare repository served by stock Git itself (`file://`, so a real `upload-pack` / `receive-pack` exchange and no
//! shortcut through the disk), and the TARGET, a live [`GitOrganServer`]. Commit dates are fixed, so both sides
//! make the same object names and the two end states compare byte for byte.
//!
//! [`Pair::parity`] is the rule: same exit class, same refs, same objects. Where the door is stricter on purpose
//! the case says so with [`Pair::diverges`] and an [`ExpectedDivergence`]: stock accepts, the door refuses, and the
//! door's repository is exactly as it was. A divergence that goes away fails its case as loudly as a new one.

use super::tests::{commit, git_stdout};
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use tempfile::TempDir;

const MAIN: &str = "refs/heads/main";
/// Stands for the side's own remote in the arguments of a command.
const REMOTE: &str = "@remote@";
/// The date of every commit and tag made here.
const DATE: &str = "1700000000 +0000";

/// The ten places where the door is stricter than stock Git on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedDivergence {
    /// A caller with no grant is answered 401; stock Git asks nobody.
    AuthenticationRequired,
    /// `refs/replace/*` is never advertised and never written, whoever asks.
    ReplaceRefsBanned,
    /// A hook that lies in the bare repository never runs; the door's own `pre-receive` does.
    BareHooksNeverRun,
    /// A push that carries a credential, or more than the scan can read, is refused.
    SecretScan,
    /// Objects are always checked (`receive.fsckObjects`), with the dot-entries as errors.
    PinnedFsck,
    /// `uploadpack.allow*SHA1InWant` is off, whatever the repository's own config says.
    NoWantsByObjectName,
    /// A rewrite and a delete need `can_force_push`, and a ref policy may ask it of a fast-forward.
    PerCallerForceGate,
    /// Protocol v2 is not spoken and plain files are not served.
    SmartHttpV0Only,
    /// The bodies and the headers of a request have ceilings.
    RequestCeilings,
    /// A read-only repository does not even advertise `receive-pack`.
    ReadOnlyAdvertisesNoReceivePack,
}

/// One of the two served copies, and the client's folder beside it.
struct Side {
    bare: PathBuf,
    remote: String,
    /// True for the door: its client sends the caller's token.
    door: bool,
    home: PathBuf,
}

/// Everything of a repository a client can change.
#[derive(Debug, Clone, PartialEq, Eq)]
struct State {
    refs: BTreeMap<String, String>,
    objects: Vec<String>,
}

impl Side {
    /// Stock Git in `dir` of this side as `who`: no config but the fixture's, protocol v0, the caller's token.
    fn command(&self, who: &str, dir: &str) -> Command {
        let mut cmd = clean_git(&self.home.join(dir));
        if self.door && !who.is_empty() {
            let token = STANDARD.encode(format!("{who}:{who}"));
            cmd.args([
                "-c",
                &format!("http.extraHeader=Authorization: Basic {token}"),
            ]);
        }
        cmd
    }

    fn run(&self, who: &str, dir: &str, args: &[&str]) -> Output {
        let args = args.iter().map(|arg| arg.replace(REMOTE, &self.remote));
        self.command(who, dir)
            .args(args)
            .output()
            .expect("spawn git")
    }

    fn state(&self) -> State {
        // `show-ref` ends with 1 where there is no ref at all.
        let listing = clean_git(&self.bare)
            .arg("show-ref")
            .output()
            .expect("spawn git");
        let refs = String::from_utf8(listing.stdout).expect("ref names");
        let refs = refs
            .lines()
            .map(|line| line.split_once(' ').expect("a ref"));
        let all = ["cat-file", "--batch-all-objects", "--batch-check"];
        State {
            refs: refs.map(|(oid, name)| (name.into(), oid.into())).collect(),
            objects: git_stdout(&self.bare, &all)
                .lines()
                .map(str::to_owned)
                .collect(),
        }
    }
}

/// A `git` that reads no config of the machine, makes the same commit twice from the same content, and speaks v0.
fn clean_git(cwd: &Path) -> Command {
    let mut cmd = Command::new("git");
    for key in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    ] {
        cmd.env_remove(key);
    }
    cmd.envs([
        ("GIT_TERMINAL_PROMPT", "0"),
        ("GIT_CONFIG_NOSYSTEM", "1"),
        ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ]);
    cmd.envs([("GIT_AUTHOR_DATE", DATE), ("GIT_COMMITTER_DATE", DATE)]);
    for setting in [
        "credential.helper=",
        "user.name=Test User",
        "user.email=test@example.com",
        "commit.gpgsign=false",
        "tag.gpgsign=false",
        "protocol.version=0",
        "gc.auto=0",
    ] {
        cmd.args(["-c", setting]);
    }
    cmd.current_dir(cwd);
    if let Some(parent) = cwd.parent() {
        cmd.env("GIT_CEILING_DIRECTORIES", parent);
    }
    cmd
}

fn said(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// The oracle and the door over two equal copies of one repository.
struct Pair {
    root: TempDir,
    oracle: Side,
    door: Side,
    server: GitOrganServer,
}

impl Pair {
    /// One commit on `main`, served twice.
    fn seeded() -> Pair {
        Pair::with(|_| {}, |registration| registration, |_| {})
    }

    /// As [`Pair::seeded`]: `prepare` works on the seed's own folder before it is copied, `register` and `configure`
    /// say how the door serves it.
    fn with(
        prepare: impl FnOnce(&Path),
        register: impl FnOnce(RepoRegistration) -> RepoRegistration,
        configure: impl FnOnce(&mut GitOrganConfig),
    ) -> Pair {
        let root = TempDir::new().unwrap();
        let seed = root.path().join("seed");
        git_stdout(root.path(), &["init", "-q", "-b", "main", "seed"]);
        commit(&seed, "README.md", "initial vault content\n");
        prepare(&seed);
        Pair::over(root, register, configure)
    }

    /// Serves two bare copies of `<root>/seed`, or two new bare repositories where there is no seed.
    fn over(
        root: TempDir,
        register: impl FnOnce(RepoRegistration) -> RepoRegistration,
        configure: impl FnOnce(&mut GitOrganConfig),
    ) -> Pair {
        let bare = |name: &str| {
            let home = root.path().join(name);
            fs::create_dir(&home).unwrap();
            if root.path().join("seed").is_dir() {
                git_stdout(&home, &["clone", "-q", "--mirror", "../seed", "served.git"]);
                git_stdout(&home.join("served.git"), &["remote", "remove", "origin"]);
            } else {
                git_stdout(&home, &["init", "-q", "--bare", "-b", "main", "served.git"]);
            }
            (home.join("served.git"), home)
        };
        let (oracle_bare, oracle_home) = bare("oracle");
        let (door_bare, door_home) = bare("door");
        let mut config = GitOrganConfig::default();
        config
            .register_repo("served", register(RepoRegistration::writable(&door_bare)))
            .unwrap();
        for (who, can_push, can_force_push) in [
            ("reader", false, false),
            ("writer", true, false),
            ("admin", true, true),
        ] {
            grant(
                &mut config,
                who,
                GitCaller {
                    principal: who.into(),
                    can_read: true,
                    can_push,
                    can_force_push,
                    allowed_refs: RefFilter::All,
                },
            );
        }
        configure(&mut config);
        let server = GitOrganServer::bind("127.0.0.1:0", config).unwrap();
        let oracle = Side {
            remote: format!("file://{}", oracle_bare.display()),
            bare: oracle_bare,
            door: false,
            home: oracle_home,
        };
        let door = Side {
            remote: server.repo_url("served").unwrap(),
            bare: door_bare,
            door: true,
            home: door_home,
        };
        let pair = Pair {
            root,
            oracle,
            door,
            server,
        };
        pair.assert_same_state("the two copies");
        pair
    }

    fn sides(&self) -> [&Side; 2] {
        [&self.oracle, &self.door]
    }

    /// The same work of a client on both sides, with no server in it. It must come out the same.
    fn local<T: PartialEq + std::fmt::Debug>(&self, dir: &str, work: impl Fn(&Path) -> T) -> T {
        let [oracle, door] = self.sides().map(|side| work(&side.home.join(dir)));
        assert_eq!(
            oracle, door,
            "the client's own work is the same on both sides"
        );
        door
    }

    /// A commit of `body` at `name` on both sides, with the fixture's date.
    fn commit(&self, dir: &str, name: &str, body: impl AsRef<[u8]>) -> String {
        self.local(dir, |work| {
            fs::write(work.join(name), body.as_ref()).unwrap();
            git(work, &["add", name]);
            git(work, &["commit", "-qm", name]);
            git(work, &["rev-parse", "HEAD"])
        })
    }

    fn assert_same_state(&self, after: &str) {
        let [oracle, door] = self.sides().map(Side::state);
        assert_eq!(oracle.refs, door.refs, "refs after {after}");
        assert_eq!(oracle.objects, door.objects, "objects after {after}");
    }

    /// THE PARITY RULE: both end in the same exit class (`ok`), with the same refs and the same objects.
    fn parity(&self, ok: bool, who: &str, dir: &str, args: &[&str]) -> [Output; 2] {
        let outs = self.sides().map(|side| side.run(who, dir, args));
        for (side, out) in ["stock Git", "the door"].into_iter().zip(&outs) {
            assert_eq!(
                out.status.success(),
                ok,
                "{side}, {args:?} as {who}: {}",
                said(out)
            );
        }
        self.assert_same_state(&format!("{args:?} as {who}"));
        outs
    }

    /// THE CODIFIED DIFFERENCE: stock Git does it, the door refuses it and keeps its repository as it was. Answers
    /// what the door's client was told.
    fn diverges(&self, why: ExpectedDivergence, who: &str, dir: &str, args: &[&str]) -> String {
        let before = self.door.state();
        let stock = self.oracle.run(who, dir, args);
        assert!(
            stock.status.success(),
            "{why:?}: stock Git accepts {args:?}: {}",
            said(&stock)
        );
        let door = self.door.run(who, dir, args);
        assert!(
            !door.status.success(),
            "{why:?}: the door refuses {args:?} as {who}"
        );
        assert_eq!(
            self.door.state(),
            before,
            "{why:?}: nothing of {args:?} stays"
        );
        said(&door)
    }

    /// A clone on both sides, of equal content. Answers its files.
    fn clone_as(&self, who: &str, name: &str) -> BTreeMap<String, (u32, String)> {
        self.parity(true, who, "", &["clone", "-q", REMOTE, name]);
        self.local(name, |work| git(work, &["rev-parse", "--all"]));
        self.local(name, worktree)
    }

    /// The door alone takes it, where the two no longer hold the same.
    fn door_takes(&self, who: &str, args: &[&str]) {
        let out = self.door.run(who, "work", args);
        assert!(out.status.success(), "{args:?} as {who}: {}", said(&out));
    }

    fn door_ref(&self, name: &str) -> Option<String> {
        self.door.state().refs.get(name).cloned()
    }
}

fn grant(config: &mut GitOrganConfig, token: &str, caller: GitCaller) {
    config.policy.add_grant("served", token, caller).unwrap();
}

/// A client's own command, which must succeed.
fn git(cwd: &Path, args: &[&str]) -> String {
    let out = clean_git(cwd).args(args).output().expect("spawn git");
    assert!(out.status.success(), "{args:?}: {}", said(&out));
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

/// An object written past Git's own checks: what a hostile client sends.
fn literal_object(work: &Path, kind: &str, body: &[u8]) -> String {
    let mut cmd = clean_git(work);
    cmd.args(["hash-object", "-t", kind, "--literally", "-w", "--stdin"]);
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(body).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "write a literal {kind}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// One line of a tree object.
fn entry(mode: &str, name: &str, oid: &str) -> Vec<u8> {
    let raw = (0..oid.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&oid[at..at + 2], 16).unwrap());
    [format!("{mode} {name}\0").into_bytes(), raw.collect()].concat()
}

/// Every file of a checkout: its mode and the SHA-256 of its bytes.
fn worktree(root: &Path) -> BTreeMap<String, (u32, String)> {
    let (mut files, mut folders) = (BTreeMap::new(), vec![root.to_path_buf()]);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let meta = fs::symlink_metadata(&path).unwrap();
            if path == root.join(".git") {
                continue;
            }
            if meta.is_dir() {
                folders.push(path);
                continue;
            }
            let bytes = if meta.is_symlink() {
                fs::read_link(&path)
                    .unwrap()
                    .into_os_string()
                    .into_encoded_bytes()
            } else {
                fs::read(&path).unwrap()
            };
            let name = path
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .unwrap()
                .to_owned();
            files.insert(name, (meta.permissions().mode(), sha256(&bytes)));
        }
    }
    files
}

fn sha256(bytes: &[u8]) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, bytes);
    digest
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// One raw request to the door as `who`; the whole answer.
fn raw(pair: &Pair, who: &str, request: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let token = STANDARD.encode(format!("{who}:{who}"));
    let head = format!(
        "{request} HTTP/1.1\r\nHost: localhost\r\nAuthorization: Basic {token}\r\n{headers}Content-Length: {}\r\n\r\n",
        body.len()
    );
    let mut stream = TcpStream::connect(pair.server.local_addr()).unwrap();
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    answer
}

fn assert_status(answer: &[u8], status: &str) {
    let text = String::from_utf8_lossy(answer);
    assert!(
        text.starts_with(&format!("HTTP/1.1 {status}")),
        "{status}: {text}"
    );
}

fn names(listing: &Output) -> Vec<String> {
    String::from_utf8_lossy(&listing.stdout)
        .lines()
        .map(|line| line.split('\t').nth(1).unwrap().to_owned())
        .collect()
}

#[test]
fn pnd001_clone_fetch_ff_push_parity() {
    let pair = Pair::with(
        |seed| {
            fs::create_dir(seed.join("bin")).unwrap();
            commit(seed, "bin/run.sh", "#!/bin/sh\necho run\n");
            fs::set_permissions(seed.join("bin/run.sh"), fs::Permissions::from_mode(0o755))
                .unwrap();
            std::os::unix::fs::symlink("README.md", seed.join("link")).unwrap();
            git_stdout(seed, &["add", "-A"]);
            git_stdout(seed, &["commit", "-qm", "an executable and a link"]);
        },
        |registration| registration,
        |_| {},
    );
    let files = pair.clone_as("writer", "work");
    assert_eq!(
        files.keys().collect::<Vec<_>>(),
        ["README.md", "bin/run.sh", "link"]
    );
    assert_eq!(
        files["bin/run.sh"].0 & 0o111,
        0o111,
        "the executable bit travels"
    );

    let first = pair.commit("work", "one.txt", "one\n".repeat(5000));
    pair.parity(true, "writer", "work", &["push", "-q", "origin", "main"]);
    assert_eq!(pair.door_ref(MAIN), Some(first));
    // Several commits in one push, and a push with nothing in it.
    pair.commit("work", "two.txt", "two\n");
    let tip = pair.commit("work", "three.txt", "three\n");
    pair.parity(true, "writer", "work", &["push", "-q", "origin", "main"]);
    pair.parity(true, "writer", "work", &["push", "-q", "origin", "main"]);
    assert_eq!(pair.door_ref(MAIN), Some(tip.clone()));

    // A second client fetches what the first pushed, pushes on top, and the first one fetches that.
    pair.clone_as("writer", "other");
    pair.local("other", |work| {
        git(work, &["checkout", "-q", "-b", "topic"])
    });
    let topic = pair.commit("other", "topic.txt", "topic\n");
    pair.parity(true, "writer", "other", &["push", "-q", "origin", "topic"]);
    pair.parity(true, "reader", "work", &["fetch", "-q", "origin"]);
    assert_eq!(
        pair.local("work", |work| git(work, &["rev-parse", "origin/topic"])),
        topic
    );
    pair.parity(
        true,
        "reader",
        "",
        &[
            "clone",
            "-q",
            "--depth=1",
            "--branch",
            "topic",
            REMOTE,
            "shallow",
        ],
    );
    assert_eq!(
        pair.local("shallow", |work| git(
            work,
            &["rev-list", "--count", "HEAD"]
        )),
        "1"
    );
    pair.local("shallow", worktree);

    // A client with no grant: stock Git serves it, the door does not.
    use ExpectedDivergence::AuthenticationRequired;
    pair.diverges(
        AuthenticationRequired,
        "",
        "",
        &["clone", "-q", REMOTE, "nobody"],
    );
    pair.diverges(
        AuthenticationRequired,
        "stranger",
        "",
        &["ls-remote", REMOTE],
    );
}

#[test]
fn pnd001_non_ff_reject_and_force_gate_parity_vs_divergence() {
    for (who, forced) in [("writer", false), ("admin", true)] {
        let pair = Pair::seeded();
        pair.clone_as(who, "work");
        pair.clone_as(who, "late");
        let theirs = pair.commit("work", "first.txt", "first\n");
        pair.parity(true, who, "work", &["push", "-q", "origin", "main"]);
        let ours = pair.commit("late", "late.txt", "late\n");
        // Without force both refuse, with the other's commit unknown to the client and with it fetched.
        pair.parity(false, who, "late", &["push", "-q", "origin", "main"]);
        pair.parity(true, who, "late", &["fetch", "-q", "origin"]);
        pair.parity(false, who, "late", &["push", "-q", "origin", "main"]);
        assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&theirs));
        for force in ["--force", "+main"] {
            let args = if force == "+main" {
                ["push", "-q", "origin", "+main"]
            } else {
                ["push", force, "origin", "main"]
            };
            if forced {
                pair.parity(true, who, "late", &args);
                assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&ours));
            } else {
                let told =
                    pair.diverges(ExpectedDivergence::PerCallerForceGate, who, "late", &args);
                assert!(told.contains("requires force-push permission"), "{told}");
                assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&theirs));
            }
        }
    }
}

/// The lease is judged by the CLIENT against the advertisement and by `receive-pack`'s compare of the old value: no
/// word of it reaches the door, which is handed (old, new, ref). So a stale lease is refused on both sides, a valid
/// lease over a fast-forward is a plain push on both, and a valid lease over a REWRITE is, for the door, a rewrite
/// like any other: it needs `can_force_push`, where stock Git takes the lease for the permission.
#[test]
fn pnd001_force_with_lease_valid_and_stale_behavior() {
    for (who, may_rewrite) in [("writer", false), ("admin", true)] {
        let pair = Pair::seeded();
        pair.clone_as(who, "work");
        let base = pair.commit("work", "base.txt", "base\n");
        pair.parity(true, who, "work", &["push", "-q", "origin", "main"]);

        // A lease on a value the ref does not have: refused for a fast-forward and for a rewrite alike.
        let ahead = pair.commit("work", "ahead.txt", "ahead\n");
        let wrong = format!("--force-with-lease=main:{ahead}");
        pair.parity(
            false,
            who,
            "work",
            &["push", "-q", &wrong, "origin", "main"],
        );
        let right = format!("--force-with-lease=main:{base}");
        pair.parity(true, who, "work", &["push", "-q", &right, "origin", "main"]);
        assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&ahead));

        // The lease is stale because another client moved the ref after this one last fetched.
        pair.clone_as(who, "other");
        let moved = pair.commit("other", "other.txt", "other\n");
        pair.parity(true, who, "other", &["push", "-q", "origin", "main"]);
        pair.local("work", |work| {
            git(work, &["commit", "-q", "--amend", "-m", "rewritten"])
        });
        let rewritten = pair.local("work", |work| git(work, &["rev-parse", "HEAD"]));
        pair.parity(
            false,
            who,
            "work",
            &["push", "-q", "--force-with-lease", "origin", "main"],
        );
        assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&moved));

        // Fetched: the lease is valid, and the update is a rewrite.
        pair.parity(true, who, "work", &["fetch", "-q", "origin"]);
        let args = ["push", "-q", "--force-with-lease", "origin", "main"];
        if may_rewrite {
            pair.parity(true, who, "work", &args);
            assert_eq!(pair.door_ref(MAIN), Some(rewritten));
        } else {
            let told = pair.diverges(ExpectedDivergence::PerCallerForceGate, who, "work", &args);
            assert!(
                told.contains("Rewrite on refs/heads/main requires force-push permission"),
                "{told}"
            );
            assert_eq!(pair.door_ref(MAIN), Some(moved));
        }
    }
}

#[test]
fn pnd001_ref_create_delete_and_multi_ref_atomic_batch() {
    let pair = Pair::seeded();
    pair.clone_as("admin", "work");
    let base = pair.local("work", |work| git(work, &["rev-parse", "HEAD"]));
    let tip = pair.commit("work", "tip.txt", "tip\n");
    pair.parity(
        true,
        "writer",
        "work",
        &["push", "-q", "origin", "HEAD:refs/heads/one"],
    );
    pair.parity(
        true,
        "writer",
        "work",
        &[
            "push",
            "-q",
            "origin",
            "main",
            "HEAD~1:refs/heads/two",
            "HEAD:refs/notes/three",
        ],
    );
    assert_eq!(pair.door_ref("refs/heads/two"), Some(base.clone()));
    pair.parity(
        true,
        "admin",
        "work",
        &["push", "-q", "origin", "--delete", "one"],
    );
    pair.parity(
        true,
        "admin",
        "work",
        &[
            "push",
            "-q",
            "origin",
            ":refs/heads/two",
            "HEAD:refs/heads/four",
        ],
    );
    assert_eq!(
        (
            pair.door_ref("refs/heads/two"),
            pair.door_ref("refs/heads/four")
        ),
        (None, Some(tip))
    );
    // A ref that is not there is deleted on neither side, and a ref name Git forbids is made on neither.
    pair.parity(
        false,
        "admin",
        "work",
        &["push", "-q", "origin", "--delete", "absent"],
    );
    pair.parity(
        false,
        "admin",
        "work",
        &["push", "-q", "origin", "HEAD:refs/heads/bad..name"],
    );

    // `--atomic`: one update the client knows to be no fast-forward takes the whole batch with it.
    pair.local("work", |work| {
        git(work, &["checkout", "-q", "--detach", &base])
    });
    pair.commit("work", "aside.txt", "aside\n");
    let atomic = [
        "push",
        "-q",
        "--atomic",
        "origin",
        "HEAD:refs/heads/main",
        "HEAD:refs/heads/five",
    ];
    pair.parity(false, "admin", "work", &atomic);
    assert_eq!(pair.door_ref("refs/heads/five"), None);
    // Without it the client leaves that one out and sends the rest: partly landed, and failed, on both.
    let partly = [
        "push",
        "-q",
        "origin",
        "HEAD:refs/heads/main",
        "HEAD:refs/heads/five",
    ];
    pair.parity(false, "admin", "work", &partly);
    assert!(pair.door_ref("refs/heads/five").is_some());

    // One update the SERVER refuses. Stock Git judges each ref by itself: the delete is refused, the create lands.
    // The door admits a batch whole or not at all, with or without `--atomic`.
    git_stdout(
        &pair.oracle.bare,
        &["config", "receive.denyDeletes", "true"],
    );
    let before = pair.door.state();
    let mixed = [
        "push",
        "-q",
        "origin",
        "HEAD:refs/heads/six",
        ":refs/heads/four",
    ];
    let [stock, door] = pair.sides().map(|side| side.run("writer", "work", &mixed));
    assert!(!stock.status.success() && !door.status.success());
    let stock = pair.oracle.state().refs;
    assert!(
        stock.contains_key("refs/heads/six") && stock.contains_key("refs/heads/four"),
        "stock Git lands the good half"
    );
    assert_eq!(
        pair.door.state(),
        before,
        "{:?}: the door lands nothing of it",
        ExpectedDivergence::PerCallerForceGate
    );
    assert_eq!(
        pair.server
            .push_audit_log()
            .last()
            .map(|record| record.updates.len()),
        Some(1),
        "no record of the refused batch"
    );
}

#[test]
fn pnd001_protected_and_create_only_ref_policies() {
    use ExpectedDivergence::{BareHooksNeverRun, PerCallerForceGate};
    let protected = || RefPolicy::Protected {
        protected: RefFilter::allow_list([MAIN], ["refs/heads/release/"]),
    };
    // (the policy, whether a writer's fast-forward of `main` lands, and of `topic`)
    for (policy, main_moves, topic_moves) in [
        (RefPolicy::Standard, true, true),
        (protected(), false, true),
        (RefPolicy::CreateOnly, false, false),
    ] {
        for who in ["writer", "admin"] {
            let admin = who == "admin";
            let fresh = || {
                let pair = Pair::with(
                    |seed| drop(git_stdout(seed, &["branch", "topic"])),
                    |registration| registration.with_ref_policy(policy.clone()),
                    |_| {},
                );
                pair.clone_as(who, "work");
                pair.commit("work", "next.txt", "next\n");
                pair
            };
            let pair = fresh();
            let judged = |allowed: bool, args: &[&str]| {
                if allowed {
                    pair.parity(true, who, "work", args);
                } else {
                    let told = pair.diverges(PerCallerForceGate, who, "work", args);
                    assert!(told.contains("requires force-push permission"), "{told}");
                }
            };
            // A create is nobody's rewrite: every policy lets a writer make a ref, a protected name too.
            judged(true, &["push", "-q", "origin", "HEAD:refs/heads/release/1"]);
            judged(
                admin || main_moves,
                &["push", "-q", "origin", "HEAD:refs/heads/main"],
            );
            let pair = fresh();
            let judged = |allowed: bool, args: &[&str]| {
                if allowed {
                    pair.parity(true, who, "work", args);
                } else {
                    pair.diverges(PerCallerForceGate, who, "work", args);
                }
            };
            judged(
                admin || topic_moves,
                &["push", "-q", "origin", "HEAD:refs/heads/topic"],
            );
            let pair = fresh();
            for name in ["topic", "main"] {
                // Stock Git keeps the branch HEAD names unless it is told otherwise; the door serves with that default.
                git_stdout(
                    &pair.oracle.bare,
                    &["config", "receive.denyDeleteCurrent", "ignore"],
                );
                git_stdout(
                    &pair.door.bare,
                    &["config", "receive.denyDeleteCurrent", "ignore"],
                );
                let args = ["push", "-q", "origin", "--delete", name];
                if admin {
                    pair.parity(true, who, "work", &args);
                } else {
                    pair.diverges(PerCallerForceGate, who, "work", &args);
                }
            }
        }
    }

    // A hook in the bare repository decides for stock Git and is not even started by the door.
    let pair = Pair::seeded();
    for side in pair.sides() {
        let hooks = side.bare.join("hooks");
        fs::create_dir_all(&hooks).unwrap();
        fs::write(hooks.join("pre-receive"), "#!/bin/sh\ntouch ran\nexit 1\n").unwrap();
        fs::set_permissions(hooks.join("pre-receive"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    pair.clone_as("writer", "work");
    let tip = pair.commit("work", "hooked.txt", "hooked\n");
    let [stock, door] = pair
        .sides()
        .map(|side| side.run("writer", "work", &["push", "-q", "origin", "main"]));
    assert!(
        !stock.status.success() && door.status.success(),
        "{BareHooksNeverRun:?}: {}",
        said(&door)
    );
    assert!(pair.oracle.bare.join("ran").exists() && !pair.door.bare.join("ran").exists());
    assert_eq!(pair.door_ref(MAIN), Some(tip));
}

#[test]
fn pnd001_hide_refs_per_caller_and_replace_ref_ban() {
    use ExpectedDivergence::{NoWantsByObjectName, ReplaceRefsBanned};
    let prepare = |seed: &Path| {
        for name in ["team/a", "team/b", "secret"] {
            git_stdout(seed, &["checkout", "-q", "-b", name, "main"]);
            commit(seed, &name.replace('/', "-"), format!("{name}\n"));
        }
        git_stdout(seed, &["checkout", "-q", "main"]);
    };
    // Each caller's filter, and the same rule written as stock Git's own `transfer.hideRefs`.
    let filters = [
        (
            "exact",
            RefFilter::exact([MAIN]),
            vec!["refs/", "!refs/heads/main"],
        ),
        (
            "prefixes",
            RefFilter::prefixes(["refs/heads/team/"]),
            vec!["refs/", "!refs/heads/team/"],
        ),
        (
            "both",
            RefFilter::allow_list([MAIN], ["refs/heads/team/"]),
            vec!["refs/", "!refs/heads/main", "!refs/heads/team/"],
        ),
    ];
    let pair = Pair::with(
        prepare,
        |registration| registration,
        |config| {
            for (who, filter, _) in &filters {
                grant(
                    config,
                    who,
                    GitCaller {
                        principal: (*who).into(),
                        can_read: true,
                        can_push: true,
                        can_force_push: true,
                        allowed_refs: filter.clone(),
                    },
                );
            }
        },
    );
    let secret = pair.door_ref("refs/heads/secret").unwrap();
    for (who, _, hidden) in &filters {
        for rule in hidden {
            git_stdout(
                &pair.oracle.bare,
                &["config", "--add", "transfer.hideRefs", rule],
            );
        }
        let [stock, door] = pair.parity(true, who, "", &["ls-remote", REMOTE]);
        let (stock, door) = (names(&stock), names(&door));
        // Stock Git hides a branch and still says where HEAD points; the door says HEAD only with its branch.
        let main_is_shown = door.iter().any(|name| name == MAIN);
        assert_eq!(door.iter().any(|name| name == "HEAD"), main_is_shown);
        let refs = |listing: &[String]| {
            listing
                .iter()
                .filter(|name| *name != "HEAD")
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(refs(&stock), refs(&door), "{who}");
        assert!(!door.iter().any(|name| name.contains("secret")));
        git_stdout(
            &pair.oracle.bare,
            &["config", "--unset-all", "transfer.hideRefs"],
        );

        // A ref out of reach is not written either, in no update of a batch.
        let clone = format!("clone-{who}");
        pair.door.run(who, "", &["clone", "-q", REMOTE, &clone]);
        let before = pair.door.state();
        let from = format!(
            "{}:refs/heads/secret",
            if main_is_shown {
                "origin/main"
            } else {
                "origin/team/a"
            }
        );
        let refused = pair
            .door
            .run(who, &clone, &["push", "--force", "origin", &from]);
        assert!(
            !refused.status.success() && said(&refused).contains("not permitted to push ref"),
            "{}",
            said(&refused)
        );
        assert_eq!(pair.door.state(), before);
    }

    // A want of a hidden branch's commit ends before any Git process starts for it.
    let want = format!("want {secret}\n");
    let body = format!("{:04x}{want}00000009done\n", want.len() + 4);
    let started = pair.server.spawn_count();
    let answer = raw(
        &pair,
        "exact",
        "POST /served.git/git-upload-pack",
        "Content-Type: application/x-git-upload-pack-request\r\n",
        body.as_bytes(),
    );
    assert_status(&answer, "403");
    assert_eq!(pair.server.spawn_count(), started);

    // The repository's own config opens wants by object name for stock Git, and opens nothing at the door.
    for side in pair.sides() {
        git_stdout(&side.bare, &["update-ref", "refs/heads/gone", &secret]);
        git_stdout(&side.bare, &["update-ref", "-d", "refs/heads/secret"]);
        git_stdout(&side.bare, &["update-ref", "-d", "refs/heads/gone"]);
        git_stdout(
            &side.bare,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        git_stdout(&side.home, &["init", "-q", "wants"]);
    }
    pair.diverges(
        NoWantsByObjectName,
        "admin",
        "wants",
        &["fetch", "-q", REMOTE, &secret],
    );

    // `refs/replace/*`: written by nobody, and shown to nobody where one stands.
    pair.clone_as("admin", "work");
    for who in ["writer", "admin"] {
        let told = pair.diverges(
            ReplaceRefsBanned,
            who,
            "work",
            &[
                "push",
                "-q",
                "--force",
                "origin",
                &format!("HEAD:refs/replace/{secret}"),
                &format!("HEAD:refs/heads/with-{who}"),
            ],
        );
        assert!(
            told.contains("refs/replace/ is unconditionally forbidden"),
            "{told}"
        );
    }
    let main = pair.door_ref(MAIN).unwrap();
    git_stdout(
        &pair.door.bare,
        &["update-ref", &format!("refs/replace/{main}"), &secret],
    );
    let [stock, door] = pair
        .sides()
        .map(|side| names(&side.run("admin", "", &["ls-remote", REMOTE])));
    assert!(
        stock.iter().any(|name| name.starts_with("refs/replace/")),
        "{ReplaceRefsBanned:?}"
    );
    assert!(
        !door.iter().any(|name| name.starts_with("refs/replace/")),
        "{ReplaceRefsBanned:?}"
    );
}

#[test]
fn pnd001_empty_bare_repo_clone_ls_remote_and_first_push() {
    for who in ["writer", "admin"] {
        let pair = Pair::over(TempDir::new().unwrap(), |registration| registration, |_| {});
        assert_eq!(
            pair.door.state(),
            State {
                refs: BTreeMap::new(),
                objects: Vec::new()
            }
        );
        for out in pair.parity(true, who, "", &["ls-remote", REMOTE]) {
            assert!(out.stdout.is_empty());
        }
        assert!(pair.clone_as(who, "work").is_empty());
        pair.parity(true, who, "work", &["fetch", "-q", "origin"]);
        // Nothing to push yet.
        pair.parity(false, who, "work", &["push", "-q", "origin", "main"]);
        pair.local("work", |work| git(work, &["checkout", "-q", "-B", "main"]));
        let first = pair.commit("work", "first.txt", "the first content\n");
        pair.parity(true, who, "work", &["push", "-q", "origin", "main"]);
        assert_eq!(pair.door_ref(MAIN).as_ref(), Some(&first));
        let files = pair.clone_as(who, "after");
        assert_eq!(files.keys().collect::<Vec<_>>(), ["first.txt"]);
        let [_, listing] = pair.parity(true, who, "", &["ls-remote", REMOTE]);
        assert_eq!(
            names(&listing),
            ["HEAD", MAIN],
            "HEAD names the branch now that it is born"
        );
    }

    // The same repository asked in protocol v2, and as plain files: stock Git speaks both.
    use ExpectedDivergence::SmartHttpV0Only;
    let pair = Pair::seeded();
    let mut stock = clean_git(&pair.oracle.home);
    stock
        .env("GIT_PROTOCOL", "version=2")
        .args(["upload-pack", "--advertise-refs", "served.git"]);
    let stock = stock.output().unwrap();
    assert!(
        String::from_utf8_lossy(&stock.stdout).contains("version 2"),
        "{SmartHttpV0Only:?}"
    );
    let advertised = raw(
        &pair,
        "reader",
        "GET /served.git/info/refs?service=git-upload-pack",
        "Git-Protocol: version=2\r\n",
        b"",
    );
    assert_status(&advertised, "200");
    let advertised = String::from_utf8_lossy(&advertised).into_owned();
    assert!(
        !advertised.contains("version 2") && advertised.contains(MAIN),
        "{SmartHttpV0Only:?}: {advertised}"
    );
    for plain in ["/info/refs", "/HEAD", "/objects/info/packs"] {
        let answer = raw(&pair, "reader", &format!("GET /served.git{plain}"), "", b"");
        assert!(
            !answer.starts_with(b"HTTP/1.1 200"),
            "{SmartHttpV0Only:?}: {plain}"
        );
    }
    // A client that asks for v2 is answered in v0 and is served all the same.
    let v2 = ["-c", "protocol.version=2", "clone", "-q", REMOTE, "v2"];
    pair.parity(true, "reader", "", &v2);
    pair.local("v2", worktree);
}

#[test]
fn pnd001_http_tags_lightweight_annotated_and_delete() {
    let pair = Pair::seeded();
    pair.clone_as("admin", "work");
    pair.local("work", |work| {
        git(work, &["tag", "light"]);
        git(work, &["tag", "-a", "noted", "-m", "an annotated tag"]);
        git(
            work,
            &["tag", "-a", "of-a-tag", "-m", "a tag of a tag", "noted"],
        )
    });
    pair.parity(
        true,
        "writer",
        "work",
        &["push", "-q", "origin", "light", "noted"],
    );
    pair.parity(true, "writer", "work", &["push", "-q", "origin", "--tags"]);
    let [stock, door] = pair.parity(true, "reader", "", &["ls-remote", "--tags", REMOTE]);
    assert_eq!(
        String::from_utf8_lossy(&stock.stdout),
        String::from_utf8_lossy(&door.stdout),
        "tags and their peeled commits"
    );
    assert!(names(&door).contains(&"refs/tags/noted^{}".to_owned()));

    pair.clone_as("reader", "tagged");
    let kinds = pair.local("tagged", |work| {
        git(
            work,
            &[
                "for-each-ref",
                "--format=%(refname) %(objecttype) %(contents)",
                "refs/tags",
            ],
        )
    });
    assert!(
        kinds.contains("refs/tags/light commit")
            && kinds.contains("refs/tags/noted tag an annotated tag"),
        "{kinds}"
    );
    // A tag that comes with new commits is followed by a plain fetch.
    pair.commit("work", "next.txt", "next\n");
    pair.local("work", |work| {
        git(work, &["tag", "-a", "v2", "-m", "the next one"])
    });
    pair.parity(
        true,
        "writer",
        "work",
        &["push", "-q", "--follow-tags", "origin", "main"],
    );
    pair.parity(true, "reader", "tagged", &["fetch", "-q", "origin"]);
    assert!(
        pair.local("tagged", |work| git(work, &["tag"]))
            .contains("v2")
    );

    // A standing tag moves on neither side without force; with force it is a rewrite, or here a fast-forward of a
    // lightweight tag's commit, and the door judges it by what it is.
    pair.local("work", |work| git(work, &["tag", "-f", "light"]));
    pair.parity(false, "writer", "work", &["push", "-q", "origin", "light"]);
    pair.parity(
        true,
        "writer",
        "work",
        &["push", "-q", "--force", "origin", "light"],
    );
    pair.local("work", |work| git(work, &["tag", "-f", "light", "HEAD~1"]));
    use ExpectedDivergence::PerCallerForceGate;
    let pushed = ["push", "-q", "--force", "origin", "light"];
    pair.diverges(PerCallerForceGate, "writer", "work", &pushed);
    pair.parity(true, "admin", "work", &pushed);

    for tag in ["light", "noted"] {
        pair.parity(
            true,
            "admin",
            "work",
            &["push", "-q", "origin", "--delete", tag],
        );
        assert_eq!(pair.door_ref(&format!("refs/tags/{tag}")), None);
    }
    pair.diverges(
        PerCallerForceGate,
        "writer",
        "work",
        &["push", "-q", "origin", "--delete", "v2"],
    );

    // A tag of a blob has no commit to walk from: the scan cannot read it, so the door refuses what stock Git keeps.
    let pair = Pair::seeded();
    pair.clone_as("admin", "work");
    pair.local("work", |work| {
        git(work, &["tag", "of-a-blob", "HEAD:README.md"])
    });
    let told = pair.diverges(
        ExpectedDivergence::SecretScan,
        "admin",
        "work",
        &["push", "-q", "origin", "of-a-blob"],
    );
    assert!(told.contains("secret scan"), "{told}");
}

#[test]
fn pnd001_binary_blobs_nul_high_bytes_and_late_nul_parity() {
    use ExpectedDivergence::{RequestCeilings, SecretScan};
    // A fixed stream of bytes that no compression makes smaller.
    let noise = |mut seed: u64, len: usize| -> Vec<u8> {
        let next = |_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as u8
        };
        (0..len).map(next).collect()
    };
    let late_nul = [vec![b'a'; 9000], vec![0], vec![b'b'; 9000]].concat();
    let files: [(&str, Vec<u8>); 7] = [
        ("nul.bin", vec![0; 300]),
        ("high.bin", vec![0xff; 300]),
        ("every-byte.bin", (0..=255).cycle().take(5000).collect()),
        ("late-nul.bin", late_nul),
        ("crlf.txt", b"one\r\ntwo\rthree\n\r\n".to_vec()),
        ("noise.bin", noise(0x2a, 300_000)),
        ("empty", Vec::new()),
    ];
    let pair = Pair::seeded();
    pair.clone_as("writer", "work");
    for (name, bytes) in &files {
        pair.commit("work", name, bytes);
    }
    pair.local("work", |work| {
        fs::write(work.join("tool.bin"), b"\x7fELF\0\xff").unwrap();
        fs::set_permissions(work.join("tool.bin"), fs::Permissions::from_mode(0o755)).unwrap();
        git(work, &["add", "tool.bin"]);
        git(work, &["commit", "-qm", "an executable binary"])
    });
    pair.parity(true, "writer", "work", &["push", "-q", "origin", "main"]);
    // Chunked, as a client sends a pack over its buffer.
    pair.commit("work", "more.bin", noise(0x2b, 200_000));
    pair.parity(
        true,
        "writer",
        "work",
        &["-c", "http.postBuffer=4096", "push", "-q", "origin", "main"],
    );
    let cloned = pair.clone_as("reader", "again");
    for (name, bytes) in &files {
        assert_eq!(cloned[*name].1, sha256(bytes), "{name}");
    }
    assert_eq!(cloned["tool.bin"].0 & 0o111, 0o111);
    assert_eq!(cloned["README.md"].0 & 0o111, 0);

    // A blob over what the scan reads, binary or not.
    pair.commit("work", "large.bin", noise(0x2c, 2 * 1024 * 1024 + 1));
    let told = pair.diverges(
        SecretScan,
        "writer",
        "work",
        &["push", "-q", "origin", "main"],
    );
    assert!(told.contains("blob exceeds 2 MiB"), "{told}");

    // The ceilings of one request: the body's (set low here) and the headers'.
    let pair = Pair::with(
        |_| {},
        |registration| registration,
        |config| config.max_body_bytes = 64 * 1024,
    );
    pair.clone_as("writer", "work");
    pair.commit("work", "over.bin", noise(0x2d, 100_000));
    pair.diverges(
        RequestCeilings,
        "writer",
        "work",
        &["push", "-q", "origin", "main"],
    );
    let padded = format!("X-Pad: {}\r\n", "a".repeat(HTTP_HEADER_MAX_BYTES));
    let answer = raw(
        &pair,
        "reader",
        "GET /served.git/info/refs?service=git-upload-pack",
        &padded,
        b"",
    );
    assert_status(&answer, "400");
}

/// Objects made past Git's own checks. Stock `receive-pack` checks nothing unless it is told to; the door always does.
#[test]
fn pnd001_http_fsck_rejects_malformed_objects_and_dotgit() {
    /// A commit whose root tree is `tree`.
    fn commit_of(work: &Path, tree: &str) -> String {
        git(work, &["commit-tree", tree, "-p", "HEAD", "-m", "hostile"])
    }
    type Make = fn(&Path) -> String;
    let cases: [(&str, &str, Make); 7] = [
        ("a .git folder", "hasDotgit", |work| {
            let (blob, _) = (git(work, &["rev-parse", "HEAD:README.md"]), ());
            let inner = literal_object(work, "tree", &entry("100644", "config", &blob));
            commit_of(
                work,
                &literal_object(work, "tree", &entry("40000", ".git", &inner)),
            )
        }),
        ("a .GIT folder", "hasDotgit", |work| {
            let blob = git(work, &["rev-parse", "HEAD:README.md"]);
            let inner = literal_object(work, "tree", &entry("100644", "config", &blob));
            commit_of(
                work,
                &literal_object(work, "tree", &entry("40000", ".GIT", &inner)),
            )
        }),
        ("a .. entry", "hasDotdot", |work| {
            let tree = git(work, &["rev-parse", "HEAD^{tree}"]);
            commit_of(
                work,
                &literal_object(work, "tree", &entry("40000", "..", &tree)),
            )
        }),
        ("a . entry", "hasDot", |work| {
            let tree = git(work, &["rev-parse", "HEAD^{tree}"]);
            commit_of(
                work,
                &literal_object(work, "tree", &entry("40000", ".", &tree)),
            )
        }),
        (
            "a .gitmodules that does not read",
            "gitmodulesParse",
            |work| {
                let blob = literal_object(
                    work,
                    "blob",
                    b"[submodule \"x\"\n\turl = nothing closes this\n",
                );
                commit_of(
                    work,
                    &literal_object(work, "tree", &entry("100644", ".gitmodules", &blob)),
                )
            },
        ),
        (
            "a .gitmodules whose url is an option",
            "gitmodulesUrl",
            |work| {
                let blob = literal_object(
                    work,
                    "blob",
                    b"[submodule \"x\"]\n\tpath = x\n\turl = -u./payload\n",
                );
                commit_of(
                    work,
                    &literal_object(work, "tree", &entry("100644", ".gitmodules", &blob)),
                )
            },
        ),
        ("a commit with no author", "missingAuthor", |work| {
            let tree = git(work, &["rev-parse", "HEAD^{tree}"]);
            let body = format!("tree {tree}\ncommitter A <a@example.com> {DATE}\n\nno author\n");
            literal_object(work, "commit", body.as_bytes())
        }),
    ];
    for (what, rule, make) in cases {
        for who in ["writer", "admin"] {
            let pair = Pair::seeded();
            pair.clone_as(who, "work");
            let oid = pair.local("work", make);
            let told = pair.diverges(
                ExpectedDivergence::PinnedFsck,
                who,
                "work",
                &["push", "-q", "origin", &format!("{oid}:refs/heads/hostile")],
            );
            assert!(told.contains(rule), "{what}: {told}");
            // The same objects beside a good update: the good one does not land either.
            let batch = [
                "push",
                "-q",
                "origin",
                &format!("{oid}:refs/heads/hostile"),
                "HEAD:refs/heads/good",
            ];
            let before = pair.door.state();
            assert!(!pair.door.run(who, "work", &batch).status.success());
            assert_eq!(pair.door.state(), before, "{what}");
            assert!(pair.server.push_audit_log().is_empty(), "{what}");
        }
    }
}

/// One credential of each family, put together here so that none stands in this file.
fn credentials() -> [(&'static str, String); 7] {
    [
        (
            "PEM private key headers",
            ["-----", "BEGIN ", "PRIVATE KEY", "-----"].concat(),
        ),
        (
            "GitHub personal/OAuth/fine-grained tokens",
            format!("{}{}", "ghp_", "mB8".repeat(12)),
        ),
        (
            "AWS access key IDs",
            format!("{}{}", "AKIA", "Q3".repeat(8)),
        ),
        (
            "Anthropic / OpenAI API keys",
            format!("{}{}", "sk-proj-", "Z9-_".repeat(6)),
        ),
        ("Slack tokens", format!("{}{}", "xoxb-", "Y9-".repeat(9))),
        (
            "Google API keys",
            format!("{}{}", "AIza", "Ay5-_".repeat(7)),
        ),
        (
            "Stripe live keys",
            format!("{}{}", "sk_live_", "r5".repeat(12)),
        ),
    ]
}

#[test]
fn pnd001_secret_scan_blocks_push_and_mirror_of_files_and_commit_messages() {
    use ExpectedDivergence::SecretScan;
    let push = ["push", "-q", "origin", "main"];
    for (family, secret) in credentials() {
        let pair = Pair::seeded();
        pair.clone_as("admin", "work");
        let clean = pair.local("work", |work| git(work, &["rev-parse", "HEAD"]));
        pair.commit("work", "config", format!("first line\n{secret}\n"));
        let told = pair.diverges(SecretScan, "admin", "work", &push);
        assert!(
            told.contains(family) && told.contains("line 2") && !told.contains(&secret),
            "{told}"
        );
        // Taken out again in a later commit, it is still in the history that is pushed.
        pair.local("work", |work| git(work, &["rm", "-q", "config"]));
        pair.local("work", |work| git(work, &["commit", "-qm", "take it out"]));
        let refused = pair.door.run("admin", "work", &push);
        assert!(!refused.status.success() && said(&refused).contains(family));
        // In a commit's message.
        pair.local("work", |work| git(work, &["reset", "-q", "--hard", &clean]));
        pair.local("work", |work| {
            git(
                work,
                &[
                    "commit",
                    "-q",
                    "--allow-empty",
                    "-m",
                    &format!("notes\n\n{secret}"),
                ],
            )
        });
        let refused = pair.door.run("admin", "work", &push);
        assert!(
            !refused.status.success()
                && said(&refused).contains(family)
                && !said(&refused).contains(&secret)
        );
        assert_eq!(pair.door_ref(MAIN), Some(clean));

        // The mirror, out of a vault that holds one: stock Git sends it, the door's mirror contacts nobody.
        let source = pair.root.path().join("leaky.git");
        git_stdout(
            pair.root.path(),
            &[
                "clone",
                "-q",
                "--mirror",
                pair.door.home.join("work").to_str().unwrap(),
                "leaky.git",
            ],
        );
        let started = pair.server.spawn_count();
        let admin = MirrorCredentials::new("admin", "admin");
        for refs in [Vec::new(), vec![MAIN.to_owned()]] {
            let error = mirror_refs(&source, &pair.door.remote, &refs, Some(&admin))
                .expect_err("the mirror refuses");
            let error = format!("{error} {error:?}");
            assert!(
                error.contains(family) && !error.contains(&secret),
                "{error}"
            );
        }
        assert_eq!(pair.server.spawn_count(), started);
        let stock = clean_git(&source)
            .args(["push", "-q", &pair.oracle.remote, "+main"])
            .output()
            .unwrap();
        assert!(stock.status.success(), "{SecretScan:?}: {}", said(&stock));
    }
}

/// The refusal names the family and the place, and repeats no piece of the credential: no run of six characters.
fn assert_told_without_secret(told: &str, family: &str, place: &str, secret: &str) {
    assert!(
        told.contains(family),
        "the family is named: {family}, {place}"
    );
    assert!(
        told.contains(place),
        "the place is named: {family}, {place}"
    );
    for at in 0..=secret.len() - 6 {
        assert!(
            !told.contains(&secret[at..at + 6]),
            "a piece of the credential is repeated: {family}, {place}"
        );
    }
}

/// The mirror out of the client's own repository, which holds `name`: refused before the remote is contacted,
/// whether it mirrors everything or that ref alone.
fn assert_mirror_refuses(pair: &Pair, name: &str, family: &str, place: &str, secret: &str) {
    let folder = TempDir::new_in(pair.root.path()).unwrap();
    let (work, source) = (pair.door.home.join("work"), folder.path().join("leaky.git"));
    git_stdout(folder.path(), &["init", "-q", "--bare", "leaky.git"]);
    let spec = format!("{name}:{name}");
    git_stdout(
        &source,
        &["fetch", "-q", "--no-tags", work.to_str().unwrap(), &spec],
    );
    let started = pair.server.spawn_count();
    let admin = MirrorCredentials::new("admin", "admin");
    for refs in [Vec::new(), vec![name.to_owned()]] {
        let error =
            mirror_refs(&source, &pair.door.remote, &refs, Some(&admin)).expect_err("the mirror");
        assert_told_without_secret(&format!("{error} {error:?}"), family, place, secret);
    }
    assert_eq!(pair.server.spawn_count(), started);
}

#[test]
fn pnd001_secret_scan_blocks_push_and_mirror_of_annotated_and_nested_tag_messages() {
    use ExpectedDivergence::SecretScan;
    let pair = Pair::seeded();
    pair.clone_as("writer", "work");
    for (i, (family, secret)) in credentials().into_iter().enumerate() {
        let (inner, outer, outermost) = (
            format!("inner-{i}"),
            format!("outer-{i}"),
            format!("top-{i}"),
        );
        let oid = pair.local("work", |work| {
            let message = format!("notes\n\n{secret}");
            git(work, &["tag", "-a", &inner, "-m", &message]);
            git(work, &["tag", "-a", &outer, "-m", "clean", &inner]);
            git(work, &["tag", "-a", &outermost, "-m", "clean", &outer]);
            git(work, &["rev-parse", &inner])
        });
        // The tag itself, and a clean tag of a clean tag of it. Four lines of header and an empty one come first.
        for tag in [&inner, &outermost] {
            let name = format!("refs/tags/{tag}");
            let place = format!("line 8, {} on {name}", &oid[..12]);
            let told = pair.diverges(
                SecretScan,
                "writer",
                "work",
                &["push", "-q", "origin", &name],
            );
            assert_told_without_secret(&told, family, &place, &secret);
            assert_mirror_refuses(&pair, &name, family, &place, &secret);
        }
    }

    // A NUL makes no tag unread, and a chain the scan does not follow to its end is refused.
    let (family, secret) = credentials().into_iter().nth(1).unwrap();
    let oid = pair.local("work", |work| {
        let head = git(work, &["rev-parse", "HEAD"]);
        let body = format!(
            "object {head}\ntype commit\ntag nul\ntagger A <a@example.com> {DATE}\n\n\0\n{secret}\n"
        );
        let oid = literal_object(work, "tag", body.as_bytes());
        git(work, &["update-ref", "refs/tags/nul", &oid]);
        oid
    });
    let place = format!("line 7, {} on refs/tags/nul", &oid[..12]);
    let told = pair.diverges(
        SecretScan,
        "writer",
        "work",
        &["push", "-q", "origin", "nul"],
    );
    assert_told_without_secret(&told, family, &place, &secret);
    assert_mirror_refuses(&pair, "refs/tags/nul", family, &place, &secret);

    pair.local("work", |work| {
        git(work, &["tag", "-a", "deep-1", "-m", "clean"]);
        for i in 2..=17 {
            let (tag, of) = (format!("deep-{i}"), format!("deep-{}", i - 1));
            git(work, &["tag", "-a", &tag, "-m", "clean", &of]);
        }
    });
    pair.door_takes("writer", &["push", "-q", "origin", "deep-16"]);
    let told = pair.diverges(
        SecretScan,
        "writer",
        "work",
        &["push", "-q", "origin", "deep-17"],
    );
    assert!(told.contains("too many nested tags"), "{told}");
}

#[test]
fn pnd001_secret_scan_blocks_push_and_mirror_of_file_and_folder_names() {
    use ExpectedDivergence::SecretScan;
    const HIDDEN: &str = ":<path containing secret>";
    let pair = Pair::seeded();
    pair.clone_as("writer", "work");
    let clean = pair.local("work", |work| git(work, &["rev-parse", "HEAD"]));
    for (i, (family, secret)) in credentials().into_iter().enumerate() {
        // A file (of content the vault already holds), a submodule, a folder with a file, and a folder with nothing.
        for kind in ["file", "submodule", "folder", "empty"] {
            let name = format!("refs/heads/{kind}-{i}");
            let oid = pair.local("work", |work| {
                let readme = git(work, &["rev-parse", "HEAD:README.md"]);
                let empty = git(work, &["hash-object", "-w", "-t", "tree", "/dev/null"]);
                let file = literal_object(work, "tree", &entry("100644", "a.txt", &readme));
                let (mode, leaf, oid) = match kind {
                    "file" => ("100644", format!("{secret}.txt"), &readme),
                    "submodule" => ("160000", secret.clone(), &clean),
                    "folder" => ("40000", secret.clone(), &file),
                    _ => ("40000", secret.clone(), &empty),
                };
                let notes = literal_object(work, "tree", &entry(mode, &leaf, oid));
                let tree = literal_object(work, "tree", &entry("40000", "notes", &notes));
                let commit = git(work, &["commit-tree", "-p", &clean, "-m", "a name", &tree]);
                git(work, &["update-ref", &name, &commit]);
                commit
            });
            let place = format!("line 1, {} on {name}{HIDDEN}", &oid[..12]);
            let told = pair.diverges(
                SecretScan,
                "writer",
                "work",
                &["push", "-q", "origin", &name],
            );
            assert_told_without_secret(&told, family, &place, &secret);
            assert_mirror_refuses(&pair, &name, family, &place, &secret);
        }
    }

    // A name the vault already holds: a push that renames or deletes it touches it, and is refused too.
    let (family, secret) = credentials().into_iter().nth(1).unwrap();
    let leaky = format!("{secret}.txt");
    for args in [vec!["rm", "-q", &leaky], vec!["mv", &leaky, "clean.txt"]] {
        let pair = Pair::with(
            |seed| {
                commit(seed, &leaky, "the name says it\n");
            },
            |registration| registration,
            |_| {},
        );
        pair.clone_as("writer", "work");
        let oid = pair.local("work", |work| {
            git(work, &args);
            git(work, &["commit", "-qm", "take the name out"]);
            git(work, &["rev-parse", "HEAD"])
        });
        let told = pair.diverges(
            SecretScan,
            "writer",
            "work",
            &["push", "-q", "origin", "main"],
        );
        let place = format!("line 1, {} on {MAIN}{HIDDEN}", &oid[..12]);
        assert_told_without_secret(&told, family, &place, &secret);
    }
}

#[test]
fn pnd001_mirror_sync_and_read_only_block_parity() {
    let pair = Pair::seeded();
    let source = pair.root.path().join("source.git");
    let work = pair.root.path().join("seed");
    commit(&work, "mirrored.bin", b"\0\xffmirrored");
    git_stdout(&work, &["branch", "topic", "HEAD~1"]);
    git_stdout(&work, &["tag", "-a", "v1", "-m", "the first"]);
    git_stdout(
        pair.root.path(),
        &["clone", "-q", "--mirror", "seed", "source.git"],
    );
    let admin = MirrorCredentials::new("admin", "admin");
    // The same push by stock Git to the oracle and by the door's own mirror to the door. An empty list mirrors all.
    let sync = |refs: &[&str]| {
        let specs: Vec<String> = refs
            .iter()
            .map(|name| {
                if name.contains(':') {
                    (*name).to_owned()
                } else {
                    format!("{name}:{name}")
                }
            })
            .collect();
        let mut stock = clean_git(&source);
        stock
            .args(["push", "-q"])
            .args(refs.is_empty().then_some("--mirror"))
            .arg(&pair.oracle.remote)
            .args(&specs);
        let stock = stock.output().unwrap();
        let refs: Vec<String> = refs.iter().map(|name| (*name).to_owned()).collect();
        let door = mirror_refs(&source, &pair.door.remote, &refs, Some(&admin));
        assert_eq!(
            stock.status.success(),
            door.is_ok(),
            "{refs:?}: {} {door:?}",
            said(&stock)
        );
        pair.assert_same_state(&format!("the mirror of {refs:?}"));
        door.map(|report| (report.mirror_all, report.pushed_refs))
    };
    // Named refs alone move, and a source under another name.
    assert_eq!(
        sync(&[MAIN]).unwrap(),
        (false, vec![format!("{MAIN}:{MAIN}")])
    );
    assert_eq!(pair.door.state().refs.len(), 1);
    sync(&["refs/heads/topic:refs/heads/renamed", "refs/tags/v1"]).unwrap();
    assert_eq!(pair.door_ref("refs/heads/topic"), None);
    // The whole mirror makes the other side equal: what the source has not, goes.
    assert_eq!(sync(&[]).unwrap(), (true, Vec::new()));
    assert_eq!(
        (
            pair.door_ref("refs/heads/renamed"),
            pair.door_ref("refs/heads/topic").is_some()
        ),
        (None, true)
    );
    let listing = |dir: &Path| git_stdout(dir, &["show-ref"]);
    assert_eq!(listing(&source), listing(&pair.door.bare));
    // A rewritten branch: refused as a plain refspec, taken with `+`, and taken by a whole mirror.
    for named in [true, false] {
        git_stdout(
            &work,
            &[
                "commit",
                "-q",
                "--amend",
                "-m",
                if named {
                    "rewritten"
                } else {
                    "rewritten again"
                },
            ],
        );
        git_stdout(
            &work,
            &["push", "-q", "--force", source.to_str().unwrap(), "main"],
        );
        if named {
            assert!(sync(&[MAIN]).is_err());
            sync(&[&format!("+{MAIN}:{MAIN}")]).unwrap();
        } else {
            sync(&[]).unwrap();
        }
    }
    sync(&["refs/heads/absent"]).unwrap_err();
    pair.clone_as("reader", "mirrored");

    // Read-only: reads are the same, and a push ends at the advertisement, an admin's too.
    use ExpectedDivergence::ReadOnlyAdvertisesNoReceivePack;
    let pair = Pair::with(
        |_| {},
        |registration| RepoRegistration::read_only(registration.bare_dir),
        |_| {},
    );
    pair.clone_as("admin", "work");
    pair.parity(true, "admin", "work", &["fetch", "-q", "origin"]);
    pair.commit("work", "never.txt", "never\n");
    let started = pair.server.spawn_count();
    pair.diverges(
        ReadOnlyAdvertisesNoReceivePack,
        "admin",
        "work",
        &["push", "-q", "origin", "main"],
    );
    let answer = raw(
        &pair,
        "admin",
        "GET /served.git/info/refs?service=git-receive-pack",
        "",
        b"",
    );
    assert_status(&answer, "403");
    let error = mirror_refs(&source_of(&pair), &pair.door.remote, &[], Some(&admin))
        .expect_err("a mirror is a push");
    assert!(matches!(error, GitOrganError::MirrorFailed(_)));
    assert_eq!(
        pair.server.spawn_count(),
        started,
        "no Git process is started for any of it"
    );
}

fn source_of(pair: &Pair) -> PathBuf {
    pair.oracle.bare.clone()
}
