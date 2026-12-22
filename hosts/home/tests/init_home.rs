//! `oneiron host init` that names no engine, or names a vault: the whole setup in one foreground
//! run, with the real program, zsh and fish, each time in a private home.
//!
//! On macOS the command hands the vault's job to the launchd of whoever runs it, which no test may
//! do: these run elsewhere, on the job's bytes and on what the foreground run leaves.
#![cfg(not(target_os = "macos"))]

use host_node::{RECOVERY_KIT_HEAD, door};
use proofs_host::holds;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File, Permissions};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const EXE: &str = env!("CARGO_BIN_EXE_oneiron");
const PATH: &str = "/usr/local/bin:/usr/bin:/bin";
const PROGRAM: &str = ".oneiron/bin/oneiron";
const VAULT: &str = ".oneiron/default";
const JOBS: &str = "Library/LaunchAgents";
const JOB: &str = "Library/LaunchAgents/dev.oneiron.engine.default.plist";

/// A user with an empty home. One at a time: each home holds a copy of the linked program.
struct User {
    root: TempDir,
    _alone: MutexGuard<'static, ()>,
}

/// What a command said. Its text may hold a kit, so no assertion prints it.
struct Said {
    out: String,
    err: String,
}

impl User {
    fn new() -> Self {
        static ALONE: Mutex<()> = Mutex::new(());
        let alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        let root = tempfile::Builder::new()
            .prefix("init home ")
            .tempdir()
            .unwrap();
        fs::create_dir(root.path().join("user")).unwrap();
        Self {
            root,
            _alone: alone,
        }
    }

    /// The same, who has a fish config folder with nothing in it.
    fn of_fish() -> Self {
        let user = Self::new();
        fs::create_dir_all(user.at(".config/fish")).unwrap();
        user
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("user")
    }

    fn at(&self, path: &str) -> PathBuf {
        self.home().join(path)
    }

    fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .env("HOME", self.home())
            .env("PATH", PATH)
            .env("TERM", "xterm-256color")
            .env("TMPDIR", self.root.path())
            .current_dir(self.home())
            .stdin(Stdio::null());
        cmd
    }

    fn init(&self, args: &[&str]) -> Command {
        let mut cmd = self.command(EXE);
        cmd.args(["host", "init"]).args(args);
        cmd
    }

    /// The setup is refused with `code` and a reason, and nothing anywhere is changed.
    fn refuses(&self, args: &[&str], code: i32) {
        let before = tree(self.root.path());
        let out = self.init(args).output().unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty(), "{args:?}");
        no_kit(&String::from_utf8(out.stderr).unwrap());
        assert!(tree(self.root.path()) == before, "{args:?} left a change");
    }

    fn finds_the_program(&self, shell: &str, words: [&str; 2], program: &Path) {
        let said = done(self.command(shell).args(words));
        let (found, answer) = said.out.split_once('\n').unwrap();
        assert_eq!(Path::new(found), program, "{shell}");
        // `oneiron id` ran: its answer is a place.
        assert!(serde_json::from_str::<Value>(answer).unwrap().is_object());
    }
}

const ZSH: [&str; 2] = ["-dic", "whence -p oneiron && oneiron id"];
const FISH: [&str; 2] = ["-ic", "command -s oneiron; and oneiron id"];

fn done(cmd: &mut Command) -> Said {
    let out = cmd.output().unwrap();
    let said = Said {
        out: String::from_utf8(out.stdout).unwrap(),
        err: String::from_utf8(out.stderr).unwrap(),
    };
    assert!(out.status.success(), "{cmd:?}: {}", said.err);
    said
}

/// The seed of the one kit in `text`.
fn seed(text: &str) -> &str {
    let mut kits = text.split(RECOVERY_KIT_HEAD).skip(1);
    let kit = kits.next().expect("no kit");
    assert!(kits.next().is_none(), "more than one kit");
    let seed = kit.lines().nth(1).unwrap();
    assert!(is_seed(seed));
    seed
}

fn is_seed(line: &str) -> bool {
    line.len() == 64 && line.bytes().all(|c| c.is_ascii_hexdigit())
}

fn no_kit(text: &str) {
    assert!(!text.contains(RECOVERY_KIT_HEAD) && !text.lines().any(is_seed));
}

/// An entry's mode, inode, last change and, for a file that is no program, its bytes.
type Entry = (u32, u64, (i64, i64), Vec<u8>);

fn tree(folder: &Path) -> BTreeMap<PathBuf, Entry> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            found.extend(tree(&path));
        }
        let small = meta.is_file() && meta.len() < 1 << 24;
        let bytes = small.then(|| fs::read(&path).unwrap()).unwrap_or_default();
        let changed = (meta.ctime(), meta.ctime_nsec());
        found.insert(path, (meta.mode(), meta.ino(), changed, bytes));
    }
    found
}

fn names(folder: &Path) -> BTreeSet<String> {
    let entries = fs::read_dir(folder).unwrap();
    entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn mode(path: &Path) -> u32 {
    path.symlink_metadata().unwrap().mode() & 0o7777
}

fn same_bytes(one: &Path, other: &Path) -> bool {
    let (mut one, mut other) = (File::open(one).unwrap(), File::open(other).unwrap());
    if one.metadata().unwrap().len() != other.metadata().unwrap().len() {
        return false;
    }
    let (mut some, mut others) = (vec![0; 1 << 20], vec![0; 1 << 20]);
    loop {
        let read = one.read(&mut some).unwrap();
        other.read_exact(&mut others[..read]).unwrap();
        if read == 0 || some[..read] != others[..read] {
            return read == 0;
        }
    }
}

/// The whole job of the vault in `vault`, started by `program`.
fn job(program: &Path, vault: &Path) -> String {
    let (program, folder) = (program.display(), vault.display());
    let name = vault.file_name().unwrap().display();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN"
    "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key><string>dev.oneiron.engine.{name}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>run</string>
        <string>--unit</string>
        <string>{folder}/data</string>
        <string>{folder}/keys</string>
        <string>--seats</string>
        <string>{folder}/seats-door</string>
    </array>
    <key>Sockets</key>
    <dict>
        <key>OwnerDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>{folder}/keys/door</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
        <key>SeatsDoor</key><dict>
            <key>SockFamily</key><string>Unix</string>
            <key>SockType</key><string>stream</string>
            <key>SockPathName</key><string>{folder}/seats-door</string>
            <key>SockPathMode</key><integer>384</integer>
        </dict>
    </dict>
    <key>RunAtLoad</key><true/>
    <key>LimitLoadToSessionType</key><string>Aqua</string>
</dict>
</plist>
"#
    )
}

/// The command that launchd would run for the job in `file`.
fn started(user: &User, file: &Path) -> Command {
    let read = "import json, plistlib, sys
print(json.dumps(plistlib.load(open(sys.argv[1], 'rb'))['ProgramArguments']))";
    let said = done(user.command("python3").args(["-I", "-c", read]).arg(file));
    let words: Vec<String> = serde_json::from_str(&said.out).unwrap();
    let mut cmd = user.command(&words[0]);
    cmd.args(&words[1..]);
    cmd
}

/// A host that is reaped even when an assertion fails.
struct Serving(Child);

impl Drop for Serving {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Serving {
    fn of(cmd: &mut Command, vault: &Path) -> Self {
        let child = cmd.stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        let mut host = Self(child.unwrap());
        let start = Instant::now();
        while UnixStream::connect(vault.join("seats-door")).is_err() {
            assert!(host.0.try_wait().unwrap().is_none(), "the host ended");
            assert!(start.elapsed() < Duration::from_secs(60), "no door");
            std::thread::sleep(Duration::from_millis(20));
        }
        host
    }
}

fn ask(vault: &Path, question: &str) -> Value {
    let owner = door::door_in(&vault.join("keys"));
    let mut answer = door::ask(&owner, question, &json!({})).unwrap();
    answer["result"].take()
}

#[test]
fn new_shells_find_the_program_after_one_init_of_an_empty_home() {
    for fish in [true, false] {
        let user = if fish { User::of_fish() } else { User::new() };
        let program = user.at(PROGRAM);
        let said = done(&mut user.init(&[]));
        assert!(same_bytes(Path::new(EXE), &program));
        assert_eq!(mode(&program), 0o755);

        let mut lines = said.out.lines().map(Path::new);
        assert_eq!(lines.next(), Some(&*program));
        assert_eq!(lines.next(), Some(&*user.at(".zshrc")));
        if fish {
            let file = user.at(".config/fish/conf.d/oneiron.fish");
            assert_eq!(lines.next(), Some(&*file));
        } else {
            assert!(!user.at(".config").exists(), "a fish file with no fish");
        }
        assert!(
            lines
                .next()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("made vault ")
        );
        assert_eq!(lines.next(), Some(&*user.at(JOB)));
        assert_eq!(lines.next(), None);

        user.finds_the_program("zsh", ZSH, &program);
        if fish {
            user.finds_the_program("fish", FISH, &program);
        }
    }
}

#[test]
fn a_new_vault_tells_its_kit_once_and_a_run_again_changes_nothing() {
    let user = User::of_fish();
    // Folders with nothing in them are no vault.
    fs::create_dir_all(user.at(VAULT).join("data")).unwrap();
    let said = done(&mut user.init(&[]));
    let kit = seed(&said.err);
    no_kit(&said.out);
    assert_eq!(
        names(&user.at(VAULT)),
        ["data", "keys"].map(String::from).into()
    );
    assert_eq!(mode(&user.at(VAULT).join("keys")), 0o700);

    let made = tree(&user.home());
    let raw: Vec<u8> = (0..32)
        .map(|at| u8::from_str_radix(&kit[2 * at..2 * at + 2], 16).unwrap())
        .collect();
    for (path, (.., bytes)) in &made {
        let kept = holds(bytes, kit.as_bytes()) || holds(bytes, &raw);
        assert!(!kept, "{} holds the kit", path.display());
    }

    // The same release, then another one: what is installed stays, with everything beside it.
    let other = user.root.path().join("another release");
    fs::copy(EXE, &other).unwrap();
    let mut file = File::options().append(true).open(&other).unwrap();
    std::io::Write::write_all(&mut file, b"later").unwrap();
    drop(file);
    for release in [Path::new(EXE), &other] {
        let again = done(user.command(release).args(["host", "init"]));
        assert!(again.out.contains("kept the vault "));
        assert_eq!(again.err, "");
        assert!(tree(&user.home()) == made, "a run again left a change");
    }
}

#[test]
fn a_kit_is_never_told_to_a_file_or_to_nobody() {
    let user = User::new();
    let log = user.root.path().join("install.log");
    for sink in [Stdio::from(File::create(&log).unwrap()), Stdio::null()] {
        let status = user.init(&[]).stderr(sink).stdout(Stdio::null()).status();
        assert_eq!(status.unwrap().code(), Some(1));
        assert!(names(&user.home()).is_empty(), "something was made");
    }
    let said = fs::read_to_string(&log).unwrap();
    assert!(said.starts_with("host init: "));
    no_kit(&said);

    // A vault that is there has no kit to tell.
    done(&mut user.init(&[]));
    let log = File::create(&log).unwrap();
    assert!(
        user.init(&[])
            .stderr(log)
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn the_job_opens_the_vault_that_was_made_and_a_served_vault_is_kept() {
    let user = User::new();
    let vault = user.at(VAULT);
    let made = done(&mut user.init(&[])).out;
    let file = user.at(JOB);
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(text, job(&user.at(PROGRAM), &vault));
    assert_eq!(mode(&file), 0o600);

    let mut host = Serving::of(&mut started(&user, &file), &vault);
    let status = ask(&vault, "status");
    assert_eq!(status["rooted"], true);
    let id = status["vault"].as_str().unwrap();
    assert!(made.contains(&format!("made vault {id} on machine ")));

    let again = done(&mut user.init(&[]));
    assert!(again.out.contains(", a host serves it"));
    assert_eq!(again.err, "");
    assert!(host.0.try_wait().unwrap().is_none(), "the host was stopped");
    assert_eq!(ask(&vault, "status")["vault"], id);
    assert_eq!(ask(&vault, "stop")["stopping"], true);
    assert!(host.0.wait().unwrap().success());

    // The user's own changes to the job stay. A job of something else is refused, not replaced.
    let quiet = text.replace(
        "<key>RunAtLoad</key><true/>",
        "<key>RunAtLoad</key><false/>",
    );
    fs::write(&file, &quiet).unwrap();
    done(&mut user.init(&[]));
    assert_eq!(fs::read_to_string(&file).unwrap(), quiet);
    fs::write(&file, text.replace("--unit", "--other")).unwrap();
    user.refuses(&[], 1);
}

#[test]
fn vaults_share_one_program_and_explicit_places_win() {
    let user = User::new();
    let first = done(&mut user.init(&[]));
    let (program, vault) = (user.at(PROGRAM), user.at(VAULT));
    let before = (program.symlink_metadata().unwrap().ino(), tree(&vault));
    let startup = fs::read(user.at(".zshrc")).unwrap();

    let second = done(&mut user.init(&["--path", "my vaults/work"]));
    let work = user.at("my vaults/work");
    assert_ne!(seed(&first.err), seed(&second.err));
    let after = (program.symlink_metadata().unwrap().ino(), tree(&vault));
    assert!(before == after, "the second vault changed the first");
    assert_eq!(fs::read(user.at(".zshrc")).unwrap(), startup);
    assert_eq!(
        names(&user.at(".oneiron")),
        ["bin", "default"].map(String::from).into()
    );
    let jobs = ["default", "work"].map(|name| format!("dev.oneiron.engine.{name}.plist"));
    assert_eq!(names(&user.at(JOBS)), jobs.clone().into());
    let text = fs::read_to_string(user.at(JOBS).join(&jobs[1])).unwrap();
    assert_eq!(text, job(&program, &work));
    // Its job would take the file of the first `work`.
    user.refuses(&["--path", "elsewhere/work"], 1);
    drop(user);

    let user = User::new();
    done(&mut user.init(&["--to", "my engine", "--path", "vaults/work"]));
    let (program, work) = (user.at("my engine/bin/oneiron"), user.at("vaults/work"));
    assert!(program.is_file() && work.join("data").is_dir());
    assert!(!user.at(".oneiron").exists(), "a place nobody named");
    let text = fs::read_to_string(user.at(JOBS).join(&jobs[1])).unwrap();
    assert_eq!(text, job(&program, &work));
    user.finds_the_program("zsh", ZSH, &program);
}

#[test]
fn part_of_a_vault_is_refused_and_stays_as_it_is() {
    let user = User::new();
    let vault = user.at(VAULT);
    for part in [
        "data/journal",
        "keys/keystore.sealed",
        "seats-door",
        "notes",
    ] {
        fs::create_dir_all(vault.join(part).parent().unwrap()).unwrap();
        fs::write(vault.join(part), "part").unwrap();
        user.refuses(&[], 1);
        fs::remove_dir_all(&vault).unwrap();
    }

    let mut make = user.command(EXE);
    make.arg("make")
        .arg(vault.join("data"))
        .arg(vault.join("keys"));
    done(&mut make);
    let away = user.root.path().join("away");
    for part in [
        "data",
        "keys",
        "keys/machine.key",
        "keys/keystore.sealed",
        "data/secret.file_key_name",
    ] {
        fs::rename(vault.join(part), &away).unwrap();
        user.refuses(&[], 1);
        fs::rename(&away, vault.join(part)).unwrap();
    }
    let whole = tree(&vault);
    let said = done(&mut user.init(&[]));
    assert!(said.out.contains("kept the vault "));
    assert_eq!(said.err, "");
    assert!(tree(&vault) == whole, "the setup changed a whole vault");
}

#[test]
fn every_place_is_local_and_inside_home() {
    let user = User::new();
    let outside = user.root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let spelled = outside.join("vault");
    symlink(&outside, user.at("way out")).unwrap();
    for vault in [
        spelled.to_str().unwrap(),
        "way out/vault",
        "../outside/vault",
        user.home().to_str().unwrap(),
        "",
        "Library/Mobile Documents/com~apple~CloudDocs/vault",
        "Library/CloudStorage/Dropbox/vault",
        // launchd's label would hold a space.
        "my vault",
    ] {
        user.refuses(&["--path", vault], 1);
    }
    for engine in [
        spelled.to_str().unwrap(),
        "way out",
        "Library/CloudStorage/x",
    ] {
        user.refuses(&["--to", engine, "--path", "vault"], 1);
    }
    for place in [".oneiron", VAULT, ".oneiron/default/keys", "Library", JOBS] {
        let link = user.at(place);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        symlink(&outside, &link).unwrap();
        user.refuses(&[], 1);
        fs::remove_file(&link).unwrap();
    }
}

#[test]
fn refuses_icloud_synced_desktop_and_documents_folders() {
    let user = User::new();
    let drive = user.at("Library/Mobile Documents/com~apple~CloudDocs");
    fs::create_dir_all(&drive).unwrap();
    for name in ["Documents", "Desktop"] {
        fs::create_dir(user.at(name)).unwrap();
        symlink(user.at(name), drive.join(name)).unwrap();
    }
    for places in [
        &["--path", "Documents/work"][..],
        &["--path", "Desktop/work"],
        &["--to", "Documents/eng", "--path", "vault"],
        &["--path", "Documents"],
    ] {
        user.refuses(places, 1);
    }
    // The link leads to the folder also while that is not made.
    fs::remove_dir(user.at("Desktop")).unwrap();
    user.refuses(&["--path", "Desktop/work"], 1);
    // A link that may not be read is no leave to go on.
    let allow = |mode| fs::set_permissions(&drive, Permissions::from_mode(mode)).unwrap();
    allow(0);
    let out = user.init(&["--path", "Documents/work"]).output().unwrap();
    allow(0o700);
    assert_eq!(out.status.code(), Some(1));
    assert!(names(&user.at("Documents")).is_empty());
    // The places that nobody names are as good as before.
    done(&mut user.init(&[]));

    // With no such link, the Documents folder is one like any other.
    let entry = drive.join("Documents");
    let makes = |vault: &str| {
        done(&mut user.init(&["--path", vault]));
        assert!(user.at(vault).join("keys").is_dir());
    };
    fs::remove_file(&entry).unwrap();
    makes("Documents/no-entry");
    symlink(user.at("other"), &entry).unwrap();
    makes("Documents/broken-link");
    fs::create_dir(user.at("other")).unwrap();
    makes("Documents/link-elsewhere");
    fs::remove_file(&entry).unwrap();
    fs::create_dir(&entry).unwrap();
    makes("Documents/folder-of-the-drive");
}

#[test]
fn a_preview_changes_no_startup_file_and_installs_all_the_rest() {
    let user = User::of_fish();
    let rc = user.at(".zshrc");
    fs::write(&rc, "export MINE=1\n").unwrap();
    fs::set_permissions(&rc, Permissions::from_mode(0o640)).unwrap();
    let startup = |user: &User| {
        (
            tree(&user.at(".config")),
            fs::read(user.at(".zshrc")).unwrap(),
        )
    };
    let before = startup(&user);
    let lines = |shell| done(&mut user.init(&[shell, "--no-shell-changes"])).out;
    let (zsh, fish) = (lines("zsh"), lines("fish"));

    let said = done(&mut user.init(&["--no-shell-changes"]));
    assert_eq!(said.out, format!("{zsh}{fish}"));
    assert!(startup(&user) == before, "a preview changed a startup file");
    seed(&said.err);
    let program = user.at(PROGRAM);
    let text = fs::read_to_string(user.at(JOB)).unwrap();
    assert_eq!(text, job(&program, &user.at(VAULT)));

    // What it printed is what makes a shell find the program.
    let sourced = format!("{zsh}{}", ZSH[1]);
    user.finds_the_program("zsh", ["-dfc", &sourced], &program);
    let sourced = format!("{fish}{}", FISH[1]);
    user.finds_the_program("fish", ["-Nc", &sourced], &program);
}

#[test]
fn other_words_are_a_usage_error() {
    let user = User::new();
    for words in [
        &["--path"][..],
        &["--path", "--no-shell-changes"],
        &["--path", "a", "--path", "b"],
        &["--path", "a", "--from", EXE],
        &["--path", "a", "--shells"],
        &["--to", "a", "--no-shell-changes"],
        &["--no-shell-changes", "--no-shell-changes"],
        &["a"],
    ] {
        user.refuses(words, 2);
    }
}
