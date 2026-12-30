//! A vault served by the program itself: [`Home`] makes one in a temporary folder with `oneiron make`, runs it with
//! `oneiron run` behind its two doors, and calls it as the Owner at his door or as a seat with a key of its own at
//! the seats' door. A test of the linked program names this for its set-up and writes none of it again:
//!
//! ```text
//! let home = Home::with(&["notes", "talk"]);
//! let lead = home.seat("lead");
//! home.member(&lead);
//! let note = home.owner("notes.create", json!({..}));
//! let read = home.by(&lead, "notes.read", json!({"note": note["note"]}));
//! ```
//!
//! Values are the door's JSON. Every step is a verb of the vault's, called as the program's users call it.

use crate::{Machine, Service, output_of};
use core_checkin::{Author, Mode, Subject, Whom, classes, mode_row_id};
use core_grant::Reach;
use core_pack_api::ContentHash;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use host_built_from::Sources;
use host_node::door::{self, OwnKey};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How long a test waits for something the program does by itself.
pub const PATIENCE: Duration = Duration::from_secs(120);

/// What the program says on its standard error since it last started, the door's own log among it: a file of the home.
const SAID: &str = "host.log";

/// One call that the door answered with a receipt, as the door's own log has it.
#[derive(Debug)]
pub struct Called {
    /// When its line was answered, in milliseconds since 1970: one moment for all the calls of a line.
    pub at: u64,
    /// Who called: `person <id>`, `machine <id>` or `pack <id>`.
    pub by: String,
    pub verb: String,
    /// It was a line of its own, and not one of a line of several, as a clock's look at its wake is.
    pub alone: bool,
}

impl Called {
    pub fn is_by(&self, person: &Value) -> bool {
        self.by == format!("person {}", text(person))
    }
}

static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// The tests of this process are of the program at `path`: for a crate whose tests are of a program of its own.
pub fn program_is(path: &str) {
    let _ = PROGRAM.set(path.into());
}

/// The word of a proof that starts no program: the one beside it is not built from the tree under test.
pub const PROGRAM_OF_ANOTHER_TREE: Name = Name::new("proofs.program_of_another_tree");

/// The program under test. One that is named ([`program_is`]'s, or a nonempty `M1_PROGRAM`) is its caller's choice:
/// the run says once, on its standard error, which it is and the stamp it tells. Else it is the one cargo built beside
/// this test, and only while it tells the stamp of the tree under test: a program that tells another, or none, is
/// refused ([`PROGRAM_OF_ANOTHER_TREE`]) and never started.
pub fn program() -> PathBuf {
    static TOLD: Mutex<Option<PathBuf>> = Mutex::new(None);
    static BESIDE: OnceLock<Result<PathBuf, Refusal>> = OnceLock::new();
    let named = PROGRAM.get().map(|path| ("program_is", path.clone()));
    let named = named.or_else(|| {
        let path = std::env::var_os("M1_PROGRAM").filter(|path| !path.is_empty());
        Some(("M1_PROGRAM", path?.into()))
    });
    if let Some((by, path)) = named {
        let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
        if told.as_ref() != Some(&path) {
            let of = built_from(&path).unwrap_or_else(|| NO_STAMP.into());
            let line = format!(
                "proofs.named_program: {by} names {}, which tells {of}\n",
                path.display()
            );
            // Past the lines that a test's runner keeps to itself.
            let _ = std::io::stderr().write_all(line.as_bytes());
            *told = Some(path.clone());
        }
        return path;
    }
    let beside = BESIDE.get_or_init(|| {
        let test = std::env::current_exe().expect("a test knows its program");
        let folder = test.ancestors().nth(2).expect("target/debug/deps/test");
        of_the_tree(folder.join("oneiron"))
    });
    beside.clone().unwrap_or_else(|refusal| panic!("{refusal}"))
}

/// `program`, while it tells the stamp of the tree under test.
fn of_the_tree(program: PathBuf) -> Result<PathBuf, Refusal> {
    let own = tree_under_test().and_then(|tree| stamp_of(&tree));
    let of = built_from(&program);
    if matches!((&own, &of), (Ok(own), Some(of)) if own == of) {
        return Ok(program);
    }
    let why = format!(
        "{} tells {}, the tree under test has {}: `cargo build -p host-home --bin oneiron` builds its program",
        program.display(),
        of.as_deref().unwrap_or(NO_STAMP),
        own.unwrap_or_else(|why| format!("{NO_STAMP} ({why})")),
    );
    Err(Refusal::new(PROGRAM_OF_ANOTHER_TREE, why))
}

/// Said in the place of a stamp.
const NO_STAMP: &str = "no stamp";

/// The stamp that a program tells of its sources (`oneiron built-from`): `None` when it tells none, or is not there.
fn built_from(program: &Path) -> Option<String> {
    let told = crate::while_none_opens(|| Command::new(program).arg("built-from").output()).ok()?;
    let stamp = String::from_utf8(told.stdout).ok()?;
    let stamp = stamp.trim_end();
    (told.status.success() && stamp.len() == 64).then(|| stamp.to_string())
}

/// The stamp of the sources of the program of the tree at `tree`, as they stand now ([`host_built_from`]).
pub fn stamp_of(tree: &Path) -> Result<String, String> {
    Sources::of(tree, std::env::consts::OS).map(|sources| sources.stamp())
}

/// The tree under test: the one this test's package lies in. Cargo tells a test the package's folder and starts it
/// there; the test program itself knows no tree, as one build folder serves several.
pub fn tree_under_test() -> Result<PathBuf, String> {
    let above = |folder: PathBuf| {
        let mut above = folder.ancestors();
        let tree = above.find(|folder| folder.join("hosts/home/Cargo.toml").is_file());
        tree.map(Path::to_path_buf)
    };
    let package = std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from);
    let tree = package.and_then(above);
    let tree = tree.or_else(|| std::env::current_dir().ok().and_then(above));
    tree.ok_or_else(|| "cargo names no package of a tree, and the test runs in none".into())
}

/// A tree that differs from the one at `tree` in one byte of `file`, its last; everything beside it is a link.
pub fn one_byte_apart(tree: &Path, file: &str) -> tempfile::TempDir {
    let apart = crate::a_folder();
    let (mut from, mut to) = (tree.to_path_buf(), apart.path().to_path_buf());
    for part in Path::new(file) {
        for entry in std::fs::read_dir(&from).expect("a folder of the tree") {
            let name = entry.expect("an entry").file_name();
            if name != part {
                symlink(from.join(&name), to.join(&name)).expect("a link");
            }
        }
        from.push(part);
        to.push(part);
        if from.is_dir() {
            std::fs::create_dir(&to).expect("a folder");
        }
    }
    let mut bytes = std::fs::read(&from).expect("the file is read");
    assert_eq!(bytes.pop(), Some(b'\n'), "{file} ends with a line");
    bytes.push(b' ');
    std::fs::write(&to, bytes).expect("the file is written");
    apart
}

/// Runs this very test once more in a process of its own, whose home folder is a new empty one, and only there does
/// what `test` says; for code that reads the environment of its process. `module` is the caller's `module_path!()`.
pub fn in_a_home_of_its_own(module: &str, name: &str, test: impl FnOnce(&Path)) {
    log_in_a_home_of_its_own(module, name, test);
}

/// [`in_a_home_of_its_own`], and what that process wrote on its standard error: the run log of a host the test serves
/// there, which goes past the lines a test's runner keeps to itself. `None` in the process of its own.
pub fn log_in_a_home_of_its_own(
    module: &str,
    name: &str,
    test: impl FnOnce(&Path),
) -> Option<String> {
    const HOME: &str = "PROOFS_HOME_OF_ITS_OWN";
    if let Some(home) = std::env::var_os(HOME) {
        test(Path::new(&home));
        return None;
    }
    let folder = crate::a_folder();
    let inside = module.split_once("::").map(|(_, inside)| inside);
    let name = inside.map_or(name.to_string(), |inside| format!("{inside}::{name}"));
    let ran = output_of(
        Command::new(std::env::current_exe().expect("a test knows its program"))
            .args(["--exact", &name])
            .env("HOME", folder.path())
            .env(HOME, folder.path()),
    );
    let log = String::from_utf8_lossy(&ran.stderr).into_owned();
    let own = said(ran);
    assert!(own.contains(&format!("test {name} ... ok")), "{own}");
    Some(log)
}

/// Where a build with coverage counters writes them, handed on to the program a test starts: else what only the
/// program reaches counts as reached by no test.
pub(crate) fn counters() -> Option<(&'static str, std::ffi::OsString)> {
    const FILE: &str = "LLVM_PROFILE_FILE";
    std::env::var_os(FILE).map(|file| (FILE, file))
}

/// Waits until `there` gives a value, at most [`PATIENCE`].
pub fn wait_for<T>(what: &str, there: impl FnMut() -> Option<T>) -> T {
    wait_within(PATIENCE, what, there)
}

/// The same, at most `longest`: for work that the program itself ends by then.
pub fn wait_within<T>(longest: Duration, what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = there() {
            return value;
        }
        assert!(start.elapsed() < longest, "waited for {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Runs a command to its end with `input` on its standard input.
pub fn fed(command: &mut Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the program starts");
    child
        .stdin
        .take()
        .expect("its input")
        .write_all(input)
        .expect("it reads its input");
    child.wait_with_output().expect("the program ends")
}

/// A command of the program that stays and speaks JSON lines: it is told a line at a time and heard as it speaks,
/// until its standard input ends or it ends by itself.
pub struct Staying {
    child: Child,
    to: Option<ChildStdin>,
    from: mpsc::Receiver<String>,
    said: String,
}

impl Drop for Staying {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Staying {
    pub fn started(command: &mut Command) -> Staying {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the program starts");
        let mut lines = BufReader::new(child.stdout.take().expect("its output"));
        let (says, from) = mpsc::channel();
        std::thread::spawn(move || {
            loop {
                let mut line = String::new();
                let read = lines.read_line(&mut line);
                if !matches!(read, Ok(1..)) || says.send(line).is_err() {
                    return;
                }
            }
        });
        Staying {
            to: child.stdin.take(),
            child,
            from,
            said: String::new(),
        }
    }

    /// One line to its standard input.
    pub fn tell(&mut self, line: &str) {
        let to = self.to.as_mut().expect("its input is open");
        to.write_all(format!("{line}\n").as_bytes())
            .expect("the program takes the line");
    }

    /// The next line it says, whole: one JSON value.
    #[track_caller]
    pub fn hear(&mut self) -> Value {
        let line = self.from.recv_timeout(PATIENCE);
        let line = line.expect("the program says a line");
        self.said += &line;
        assert!(line.ends_with('\n'), "a whole line: {line}");
        serde_json::from_str(&line).unwrap_or_else(|why| panic!("{why}: {line}"))
    }

    /// Its standard input ends.
    pub fn let_go(&mut self) {
        self.to = None;
    }

    /// Its end, to which it comes by itself, and all it said since its start.
    #[track_caller]
    pub fn ended(mut self) -> Output {
        loop {
            match self.from.recv_timeout(PATIENCE) {
                Ok(line) => self.said += &line,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => panic!("waited for the program's end"),
            }
        }
        let mut stderr = Vec::new();
        let mut errors = self.child.stderr.take().expect("its standard error");
        errors
            .read_to_end(&mut stderr)
            .expect("its standard error is read");
        Output {
            status: self.child.wait().expect("the program ends"),
            stdout: std::mem::take(&mut self.said).into_bytes(),
            stderr,
        }
    }
}

/// The standard output of a command that must succeed.
pub fn said(output: Output) -> String {
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).expect("the program writes text")
}

/// A program of a few lines in `folder`: a stand-in for another one.
pub fn script(folder: &Path, name: &str, text: &str) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, text).expect("the script is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the script may run");
    path
}

pub fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("a text: {value}"))
}

/// An object with other fields put over its own.
pub fn with(base: &Value, more: Value) -> Value {
    let mut fields = base.as_object().expect("an object").clone();
    fields.extend(more.as_object().expect("an object").clone());
    Value::Object(fields)
}

/// A place of its own: a new world.
pub fn world() -> Value {
    serde_json::from_str(&door::new_world_place()).expect("a place")
}

/// A Setting's value as plain JSON: maps as objects, and each number, text or switch as itself.
pub fn plain(value: &Value) -> Value {
    let Some((kind, inner)) = value
        .as_object()
        .filter(|fields| fields.len() == 1)
        .and_then(|fields| fields.iter().next())
    else {
        return value.clone();
    };
    match (kind.as_str(), inner) {
        ("Map", Value::Object(fields)) => fields
            .iter()
            .map(|(key, field)| (key.clone(), plain(field)))
            .collect(),
        ("List", Value::Array(items)) => items.iter().map(plain).collect(),
        _ => inner.clone(),
    }
}

/// The other way: plain JSON as a Setting's value, each text as `Text`.
pub fn tagged(value: &Value) -> Value {
    match value {
        Value::Bool(switch) => json!({ "Bool": switch }),
        Value::Number(number) => json!({ "Int": number }),
        Value::String(text) => json!({ "Text": text }),
        Value::Array(items) => json!({"List": items.iter().map(tagged).collect::<Vec<_>>()}),
        Value::Object(fields) => {
            let fields = fields
                .iter()
                .map(|(key, field)| (key.clone(), tagged(field)));
            json!({"Map": fields.collect::<serde_json::Map<_, _>>()})
        }
        Value::Null => panic!("a Setting holds no null"),
    }
}

/// A value of the door's as the type a test names.
pub fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|why| panic!("{why}: {value}"))
}

/// An answer for a test's panic: a refusal's own words, without the form the door would have taken.
pub fn shown(answer: &Value) -> String {
    let data = &answer["error"]["data"];
    if data["why"].is_string() {
        return format!("{}: {}", data["word"], data["why"]);
    }
    answer.to_string().chars().take(2000).collect()
}

/// The output of an answer that must be done.
#[track_caller]
pub fn output(mut answer: Value) -> Value {
    assert_eq!(answer["result"]["answer"], "done", "{}", shown(&answer));
    answer["result"]["output"].take()
}

/// The word of an answer that must be a refusal.
pub fn word(answer: &Value) -> &str {
    answer["error"]["data"]["word"]
        .as_str()
        .unwrap_or_else(|| panic!("a refusal: {answer}"))
}

/// The id of the Grant a call of the Owner's gave, from its receipt.
pub(crate) fn given(done: &Value) -> String {
    let row = done["receipt"]["changed"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["table"] == "grant.grant"))
        .unwrap_or_else(|| panic!("a Grant is given: {done}"));
    let key: Vec<u8> = read(&row["key"]);
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// An agent or a person of the vault with a key folder of their own.
#[derive(Clone, Debug)]
pub struct Seat {
    pub id: Value,
    pub folder: PathBuf,
}

impl Seat {
    pub fn key(&self) -> OwnKey {
        OwnKey::open(&self.folder).expect("the seat's key")
    }

    pub fn holder(&self) -> Value {
        json!({"kind": "Person", "id": self.id})
    }
}

/// The files of a closed vault: path in the home's folder, mode, bytes.
pub(crate) type Made = Vec<(String, u32, Vec<u8>)>;

/// Where the vault made with these packs is kept while this process runs, made by the first who asks.
fn made_with(packs: &[&str]) -> Arc<OnceLock<Made>> {
    static MADE: Mutex<BTreeMap<String, Arc<OnceLock<Made>>>> = Mutex::new(BTreeMap::new());
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    made.entry(packs.join(" ")).or_default().clone()
}

pub(crate) fn files_of(folder: &Path, base: &Path) -> Made {
    let mut files = Made::new();
    for entry in std::fs::read_dir(folder).expect("the folder is read") {
        let entry = entry.expect("an entry");
        let path = entry.path();
        let about = entry.metadata().expect("the entry's kind");
        if about.is_dir() {
            files.extend(files_of(&path, base));
        } else if about.is_file() {
            let name = path.strip_prefix(base).expect("a file of the home");
            files.push((
                name.to_str().expect("a plain name").to_string(),
                about.permissions().mode(),
                std::fs::read(&path).expect("the file is read"),
            ));
        }
    }
    files
}

/// A vault made and served by the program, and the Owner at its door.
pub struct Home {
    pub machine: Machine,
    /// The Owner's door and the seats'.
    pub door: PathBuf,
    pub seats: PathBuf,
    /// The world the Owner's calls are made in when none is named.
    pub place: Value,
    /// What the vault says of itself: its id, its machine, its first person.
    pub status: Value,
    pub(crate) env: Vec<(String, String)>,
    pub(crate) flags: Vec<String>,
    host: Option<Child>,
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(mut host) = self.host.take() {
            // Counters are written where a program ends by itself, and never by one that is killed.
            let stops = counters().is_some() && door::ask(&self.door, "stop", &json!({})).is_ok();
            if !stops {
                let _ = host.kill();
            }
            let _ = host.wait();
        }
    }
}

impl Home {
    /// A new vault with these packs installed, served.
    pub fn with(packs: &[&str]) -> Home {
        Home::with_env(packs, &[])
    }

    /// The same, the program run with these variables beside its own few.
    ///
    /// A vault is made once in this process for each list of packs and copied for every home with that list: two
    /// such homes are one vault, each in folders of its own. A test of two vaults takes [`Home::of_its_own`].
    pub fn with_env(packs: &[&str], env: &[(&str, &str)]) -> Home {
        Home::unmade(env).of_packs(packs).serve()
    }

    /// The same, `oneiron run` told these flags (`--reach <name>=<host:port>`, `--code-fence none`).
    pub fn with_flags(packs: &[&str], flags: &[&str]) -> Home {
        let mut home = Home::unmade(&[]);
        home.flags = flags.iter().map(|flag| flag.to_string()).collect();
        home.of_packs(packs).serve()
    }

    /// The same, not yet served.
    pub(crate) fn copied(packs: &[&str], env: &[(&str, &str)]) -> Home {
        Home::unmade(env).of_packs(packs)
    }

    fn of_packs(self, packs: &[&str]) -> Home {
        let made = made_with(packs);
        self.put(made.get_or_init(|| {
            let mut first = Home::unmade(&[]);
            first.make(&[]);
            first.open();
            packs.iter().for_each(|pack| first.install(pack));
            // As the in-process vault's install: a home with talk wakes at a room's first turn (no settle debounce);
            // a test of the debounce sets it again.
            if packs.contains(&"talk") {
                first.set("talk.wake.debounce_ms", serde_json::json!({"Int": 0}));
            }
            first.stop();
            [first.machine.data(), first.machine.keys()]
                .iter()
                .flat_map(|folder| files_of(folder, first.machine.folder()))
                .collect()
        }));
        self
    }

    /// Files of another home put at the same places of this one, in private folders.
    pub(crate) fn put(&self, made: &Made) {
        for (path, mode, bytes) in made {
            let path = self.file(path);
            let folder = path.parent().expect("its folder");
            std::fs::create_dir_all(folder).expect("a folder");
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
                .expect("the folder is private");
            std::fs::write(&path, bytes).expect("the file is copied");
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(*mode))
                .expect("its mode is copied");
        }
    }

    /// A vault no other home of this process shares: its own id, keys and people.
    pub fn of_its_own(packs: &[&str]) -> Home {
        let (home, _) = Home::of_a_making(&[]);
        packs.iter().for_each(|pack| home.install(pack));
        home
    }

    /// A vault of its own whose making is told these words too (`--companion <name>`), served, and what the
    /// making said on its standard output.
    pub fn of_a_making(more: &[&str]) -> (Home, String) {
        let home = Home::unmade(&[]);
        let said = home.make(more);
        (home.serve(), said)
    }

    /// Like [`Home::of_a_making`], passing `flags` to `oneiron run` from the vault's very first open.
    pub fn of_a_making_with_flags(more: &[&str], flags: &[&str]) -> (Home, String) {
        let mut home = Home::unmade(&[]);
        home.flags = flags.iter().map(|flag| (*flag).to_string()).collect();
        let said = home.make(more);
        (home.serve(), said)
    }

    /// A joining copy made with `make --joining` and served, holding no vault log yet.
    pub fn joining() -> Home {
        Self::joining_with_output().0
    }

    /// Like [`Home::joining`], also returning what `make --joining` printed.
    pub fn joining_with_output() -> (Home, String) {
        let home = Home::unmade(&[]);
        let made = said(output_of(
            home.program()
                .arg("make")
                .arg(home.machine.data())
                .arg(home.machine.keys())
                .arg("--joining"),
        ));
        (home.serve(), made)
    }

    /// A vault made by `oneiron host init --no-shell-changes --path <vault>` in a private HOME,
    /// then served at both doors. On macOS `host init` calls `launchctl`, so this is not for macOS.
    #[cfg(not(target_os = "macos"))]
    pub fn of_host_init(more: &[&str]) -> Home {
        let home = Home::unmade(&[]);
        let vault = home.file("home/vault");
        let out = output_of(
            home.program()
                .args(["host", "init", "--no-shell-changes", "--path"])
                .arg(&vault)
                .args(more),
        );
        assert!(
            out.status.success(),
            "host init failed: stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        std::fs::rename(vault.join("data"), home.machine.data()).expect("move data");
        std::fs::rename(vault.join("keys"), home.machine.keys()).expect("move keys");
        home.serve()
    }

    /// A vault of its own with no pack installed, served at both doors on listeners the program is handed, as the
    /// trusted host that swaps a serving program starts each one (`host update --now`). No copy of them is kept
    /// here: a connection the program leaves in their queue ends when the program does.
    pub fn supplied() -> Home {
        let mut home = Home::unmade(&[]);
        home.make(&[]);
        home.open_supplied();
        home
    }

    /// Serves the vault at both doors as [`Home::supplied`] says, on new listeners: once more after a stop.
    pub fn open_supplied(&mut self) {
        let listeners = [&self.door, &self.seats].map(|at| {
            // A program leaves the sockets it was handed at their paths.
            let _ = std::fs::remove_file(at);
            let listener = UnixListener::bind(at).expect("a door's socket");
            let private = std::fs::Permissions::from_mode(0o600);
            std::fs::set_permissions(at, private).expect("the socket is private");
            listener
        });
        self.status = crate::while_none_opens(|| {
            let host = door::inherited::spawn(self.serving(), &listeners);
            let host = self.host.insert(host.expect("the program starts"));
            drop(listeners);
            // The sockets take a connection before the program does: only its answer says that it serves.
            wait_for("the doors", || {
                let ended = host.try_wait().expect("the host's state");
                assert!(ended.is_none(), "the host ended early");
                let wait = Duration::from_secs(5);
                door::ask_waiting(&self.door, "status", &json!({}), wait).ok()
            })
        })["result"]
            .take();
    }

    fn serve(mut self) -> Home {
        self.open();
        self.status = self.ask("status", json!({}))["result"].take();
        self
    }

    /// Makes the vault, told these words too: what the program says of it.
    fn make(&self, more: &[&str]) -> String {
        let made = said(output_of(
            self.program()
                .arg("make")
                .arg(self.machine.data())
                .arg(self.machine.keys())
                .args(["--first-person", "Ann"])
                .args(more),
        ));
        // The machine's own signer named beside its keys, so that a test calls as the machine too.
        let host = self.machine.open();
        let signer = host.gate().peer_signer().expect("its signer").public();
        host.close();
        let named = self.machine.keys().join(door::OWN_KEY_FILE);
        std::fs::write(named, json!(signer).to_string()).expect("its key is named");
        made
    }

    /// The folders of a home before its vault is made.
    pub(crate) fn unmade(env: &[(&str, &str)]) -> Home {
        let machine = Machine::new();
        let folder = machine.folder();
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
            .expect("the folder is private");
        std::fs::create_dir(folder.join("home")).expect("a home folder");
        Home {
            door: door::door_in(&machine.keys()),
            seats: folder.join("seats"),
            place: world(),
            status: Value::Null,
            env: env
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            flags: vec![],
            host: None,
            machine,
        }
    }

    /// The program with a small environment: a home folder of the test's, and the Owner's door.
    pub fn program(&self) -> Command {
        let mut command = Command::new(program());
        command
            .env_clear()
            .env("HOME", self.file("home"))
            .env("TMPDIR", self.machine.folder())
            .env("PATH", "/usr/bin:/bin")
            .env(door::DOOR_VAR, &self.door)
            .envs(counters())
            .envs(self.env.iter().cloned());
        command
    }

    /// The program run to its end with these arguments at the Owner's door.
    pub fn run<S: AsRef<OsStr>>(&self, args: impl IntoIterator<Item = S>) -> Output {
        output_of(self.program().args(args))
    }

    /// The same as a seat, at the seats' door.
    pub fn run_as<S: AsRef<OsStr>>(
        &self,
        seat: &Seat,
        args: impl IntoIterator<Item = S>,
    ) -> Output {
        output_of(
            self.program()
                .env(door::DOOR_VAR, &self.seats)
                .arg("--as")
                .arg(&seat.folder)
                .args(args),
        )
    }

    pub fn install(&self, pack: &str) {
        said(self.run(["install", pack]));
    }

    /// A path in the test's folder.
    pub fn file(&self, name: &str) -> PathBuf {
        self.machine.folder().join(name)
    }

    /// The program told to serve the vault at both doors, not yet started.
    fn serving(&self) -> Command {
        let said = std::fs::File::create(self.file(SAID)).expect("a file for what it says");
        let mut program = self.program();
        program
            .arg("run")
            .arg(self.machine.data())
            .arg(self.machine.keys())
            .arg("--seats")
            .arg(&self.seats)
            .args(&self.flags)
            .stdout(Stdio::null())
            .stderr(said);
        program
    }

    /// Serves the vault at both doors.
    pub fn open(&mut self) {
        let mut host = self.serving().spawn().expect("the program starts");
        wait_for("the doors", || {
            assert!(
                host.try_wait().expect("the host's state").is_none(),
                "the host ended early"
            );
            (UnixStream::connect(&self.seats).is_ok() && UnixStream::connect(&self.door).is_ok())
                .then_some(())
        });
        self.host = Some(host);
    }

    /// Stops the host at the Owner's door: the folders are free afterwards ([`Machine::stored_rows`]).
    pub fn stop(&mut self) {
        said(self.run(["stop"]));
        assert!(
            self.host
                .take()
                .expect("the host runs")
                .wait()
                .expect("the host ends")
                .success()
        );
    }

    /// The serving host is lost: nothing of it is put away. [`Home::open`] serves the vault again.
    pub fn lose(&mut self) {
        let mut host = self.host.take().expect("the host runs");
        host.kill().expect("the host is killed");
        host.wait().expect("the host ends");
    }

    /// The program ends by itself and well, behind a `stop` the test told it in a way of its own.
    pub fn ended(&mut self) {
        let host = self.host.as_mut().expect("the host runs");
        let ended = wait_for("the host's end", || {
            host.try_wait().expect("the host's state")
        });
        assert!(ended.success(), "{ended}");
        self.host = None;
    }

    pub fn restart(&mut self) {
        self.stop();
        self.open();
        self.status = self.ask("status", json!({}))["result"].take();
    }

    /// The host is started again and leads this name to the stand-in service from now on.
    pub fn reaching(&mut self, name: &str, service: &Service) {
        let led = format!("{name}={}", service.address());
        self.flags.extend(["--reach".to_string(), led]);
        self.restart();
    }

    /// The host is started again with `--peer <machine>=<door>` added to its flags.
    pub fn with_peer(&mut self, machine: &str, door: &str) {
        self.flags
            .extend(["--peer".to_string(), format!("{machine}={door}")]);
        self.restart();
    }

    /// The calls answered with a receipt since the program started, oldest first. They are read from the door's own
    /// log (`host_node::door`): a plain read leaves nothing in the vault, so nothing else says that it was made.
    pub fn calls(&self) -> Vec<Called> {
        let said = std::fs::read(self.file(SAID)).expect("what the program says");
        let said = String::from_utf8_lossy(&said);
        let mut actors = BTreeMap::new();
        let mut calls = Vec::new();
        // A line is whole once its end is written.
        for line in said
            .split_inclusive('\n')
            .filter_map(|line| line.strip_suffix('\n'))
        {
            let words: Vec<&str> = line.split(' ').collect();
            match words.as_slice() {
                ["door.open:", _, connection, _, actor @ ..] => {
                    actors.insert(*connection, actor.join(" "));
                }
                ["door.call:", _, _, _, _, "-", ..] => {}
                ["door.call:", at, connection, method, verb, _, named @ ..] => calls.push(Called {
                    at: at.parse().expect("a moment"),
                    // The line names who called when that is not who opened the connection.
                    by: match named {
                        [] => actors.get(connection).cloned().unwrap_or_default(),
                        named => named.join(" "),
                    },
                    verb: verb.to_string(),
                    alone: *method == "call",
                }),
                _ => {}
            }
        }
        calls
    }

    /// The lines that begin with `mark` of what the program has said on its standard error since it last started,
    /// oldest first: each once its end is written.
    pub fn said_lines(&self, mark: &str) -> Vec<String> {
        let said = std::fs::read(self.file(SAID)).expect("what the program says");
        let said = String::from_utf8_lossy(&said);
        let whole = said
            .split_inclusive('\n')
            .filter_map(|line| line.strip_suffix('\n'));
        whole
            .filter(|line| line.starts_with(mark))
            .map(str::to_string)
            .collect()
    }

    /// One question at the Owner's door, its answer as it is.
    pub fn ask(&self, method: &str, params: Value) -> Value {
        door::ask(&self.door, method, &params).expect("the door answers")
    }

    /// One call of the Owner at `place`: the whole result, after his confirm by hand when it was held.
    #[track_caller]
    pub fn owner_act(&self, place: &Value, verb: &str, args: Value) -> Value {
        self.owner_told(
            verb,
            json!({"verb": verb, "args": args, "place": place, "call": door::fresh_name()}),
        )
    }

    /// One call of the Owner at `place` with postcard-encoded `args_raw`: the whole result, after his confirm by
    /// hand when it was held. For verbs whose forms are not in the door's JSON table.
    #[track_caller]
    pub fn owner_raw<A: serde::Serialize>(&self, place: &Value, verb: &str, args: &A) -> Value {
        let raw = hex::encode(&postcard::to_allocvec(args).expect("plain data"));
        self.owner_told(
            verb,
            json!({"verb": verb, "args_raw": raw, "place": place, "call": door::fresh_name()}),
        )
    }

    /// The same with the parameters of the door's `call` as they stand.
    #[track_caller]
    fn owner_told(&self, verb: &str, params: Value) -> Value {
        let mut answer = self.ask("call", params.clone());
        if answer["result"]["answer"] == "held" {
            self.confirm_the_open_ask();
            answer = wait_for(verb, || {
                Some(self.ask("call", params.clone()))
                    .filter(|answer| answer["result"]["answer"] != "held")
            });
        }
        assert_eq!(
            answer["result"]["answer"],
            "done",
            "{verb}: {}",
            shown(&answer)
        );
        answer["result"].take()
    }

    /// The same, its output alone.
    #[track_caller]
    pub fn owner_at(&self, place: &Value, verb: &str, args: Value) -> Value {
        self.owner_act(place, verb, args)["output"].take()
    }

    /// One call of the Owner in the home's world.
    #[track_caller]
    pub fn owner(&self, verb: &str, args: Value) -> Value {
        self.owner_at(&self.place, verb, args)
    }

    /// The Owner starts the project `name` under the vault's root project, its rows in the root's world: the project's
    /// place. He is alone on its board; a seat acts there by a Grant ([`Home::member_at`]).
    #[track_caller]
    pub fn start_project(&self, name: &str) -> Value {
        let root = self.ask("project_frame", json!({}))["result"].take();
        let owner = self.first_person();
        let card = json!({
            "name": name, "goal": null, "lead": null, "board": [owner], "members": [],
            "parents": [root["project"]], "world": root["place"]["world"],
            "slice": {"places": null, "powers": null},
        });
        let proposal = json!({"card": card, "shown_to": owner});
        let card = self.owner_at(&Value::Null, "project.propose", proposal);
        let mut framed = self.ask("project_frame", json!({ "card": card }));
        assert!(framed["result"].is_object(), "{}", shown(&framed));
        let framed = framed["result"].take();
        let start = json!({
            "verb": "project.start", "args_raw": framed["args_raw"], "call": door::fresh_name(),
        });
        self.owner_told("project.start", start);
        framed["place"].clone()
    }

    /// The Owner says yes, by hand, to his one open ask.
    pub fn confirm_the_open_ask(&self) {
        let asks = self.owner("checkin.open_asks", Value::Null);
        let [ask] = asks.as_array().expect("a list of asks").as_slice() else {
            panic!("one open ask: {asks}")
        };
        self.owner("checkin.answer", json!({"ask": ask["ask"], "effect": ask["effect"], "reply": "ApproveOnce", "proof": "ConfirmByHand"}));
    }

    /// The Owner's own id.
    pub fn first_person(&self) -> &Value {
        &self.status["first_person"]
    }

    /// Reversible work asks nobody, in the whole vault.
    pub fn never_ask(&self) {
        let work = Subject::Class(classes::REVERSIBLE_WORK);
        self.mode(work, Whom::Everyone, Mode::NeverAsk);
    }

    /// The Owner is asked before this seat's reversible work.
    pub fn always_ask(&self, seat: &Seat) {
        let work = Subject::Class(classes::REVERSIBLE_WORK);
        self.mode(work, Whom::Person(read(&seat.id)), Mode::AlwaysAsk);
    }

    /// The Owner is asked before anybody's act of this effect.
    pub fn always_ask_about(&self, effect: &str) {
        let effect = Subject::Effect(read(&json!(effect)));
        self.mode(effect, Whom::Everyone, Mode::AlwaysAsk);
    }

    /// The Owner's mode for these acts by these people, in the whole vault.
    pub fn mode(&self, about: Subject, whom: Whom, mode: Mode) {
        let author = Author::PolicyHolder(read(self.first_person()));
        let id = mode_row_id(&about, &Reach::Vault, &whom, &author);
        let row = json!({"id": id, "about": about, "at": "Vault", "whom": whom, "mode": mode, "author": author});
        self.owner_at(
            &Value::Null,
            "checkin.write_mode_row",
            json!({ "Put": row }),
        );
    }

    /// An agent invited, accepted, named on this machine, its key enrolled. It holds no Grant yet.
    pub fn seat(&self, label: &str) -> Seat {
        self.keyed(label, &self.let_in("Agent", label))
    }

    /// A person invited, accepted, their key enrolled: they are named on no machine and may call at each. They hold
    /// no Grant yet.
    pub fn person(&self, label: &str) -> Seat {
        self.enrolled(label, &self.let_in("Human", label))
    }

    fn let_in(&self, kind: &str, label: &str) -> Value {
        let invite = json!({
            "kind": kind, "label": label, "lasts": 86_400_000,
            "by_link": false, "asks_account": false,
        });
        let mut invite = self.owner("people.invite", invite);
        self.owner("people.accept", json!({"invitation": invite["invitation"]}));
        invite["person"].take()
    }

    /// An agent of the vault named on this machine, with a new key in a folder of this name.
    pub fn keyed(&self, folder: &str, agent: &Value) -> Seat {
        self.owner(
            "machine.name_agent",
            json!({"agent": agent, "machine": self.status["machine"], "moved_from": null}),
        );
        self.enrolled(folder, agent)
    }

    fn enrolled(&self, folder: &str, who: &Value) -> Seat {
        let seat = Seat {
            id: who.clone(),
            folder: self.file(folder),
        };
        let args = OwnKey::make(&seat.folder)
            .expect("a key folder")
            .enrol_args(read(&self.status["vault"]), read(who));
        self.owner("people.enrol_key", json!(args));
        seat
    }

    /// A resident of the home's world, made from a definition with these fields, with a key of its own; what its
    /// admission gave it is taken back, so it holds no Grant yet. The seat, and what a native clock is told of it.
    pub fn resident(&self, folder: &str, fields: Value) -> (Seat, Value) {
        let definition = json!({"definition": null, "after": null, "fields": fields});
        let made = self.owner("agentdef.save", definition)["made"].take();
        let admitted = self.owner("agentdef.admit", made.clone());
        let agent = &admitted["agent"];
        let seat = self.keyed(folder, agent);
        self.revoke(&seat);
        let known = json!({
            "vault": self.status["vault"], "place": self.place, "person": agent,
            "definition": made["definition"], "version": made["version"],
            "digest": hex::encode(&read::<ContentHash>(&admitted["digest"]).0),
        });
        (seat, known)
    }

    /// The seat is a member of the home's world.
    pub fn member(&self, seat: &Seat) {
        self.member_at(seat, &self.place);
    }

    pub fn member_at(&self, seat: &Seat, place: &Value) {
        self.owner(
            "grant.give_role",
            json!({"holder": seat.holder(), "role": "member", "reach": {"At": place}}),
        );
    }

    /// An ordinary Grant of exactly these powers in the home's world: its id.
    pub fn give(&self, holder: Value, powers: &[&str]) -> String {
        self.give_at(&self.place, holder, powers, json!("Ordinary"))
    }

    pub fn give_at(&self, place: &Value, holder: Value, powers: &[&str], kind: Value) -> String {
        given(&self.owner_act(place, "grant.give", json!({"holder": holder, "role": null, "powers": powers, "reach": {"At": place}, "kind": kind, "line_maxima": {}, "widens": null})))
    }

    pub fn take_back(&self, grant: &str) {
        self.owner("grant.take_back", json!({ "grant": grant }));
    }

    /// Every Grant of the seat's taken back.
    pub fn revoke(&self, seat: &Seat) {
        let shown = self.owner("grant.show", Value::Null);
        for given in shown["grants"].as_array().expect("the Grants") {
            if given[0]["holder"]["id"] == seat.id {
                self.take_back(text(&given[0]["id"]));
            }
        }
    }

    /// A room of the home's world with these seats in it, who read all of it.
    pub fn room(&self, seats: &[&Seat]) -> Value {
        self.room_at(&self.place, seats).id
    }

    /// A Setting as it is in force, as plain JSON.
    pub fn setting(&self, key: &str) -> Value {
        plain(&self.owner("setting.read", json!(key))["value"])
    }

    /// The Owner sets a key at the vault, to a value as the door writes it (`{"Bool": true}`).
    pub fn set(&self, key: &str, value: Value) {
        self.owner(
            "setting.set",
            json!({"key": key, "place": "Vault", "value": value}),
        );
    }

    /// The Owner sets a machine-scoped key for this machine, to a value as the door writes it.
    pub fn set_machine(&self, key: &str, value: Value) {
        self.owner_at(
            &Value::Null,
            "setting.set",
            json!({"key": key, "place": {"Machine": self.status["machine"]}, "value": value}),
        );
    }

    /// The Owner keeps a login for one account, sent to this host as a bearer, and for this purpose alone: its id.
    pub fn keeps_login(
        &self,
        account: impl serde::Serialize,
        host: &str,
        purpose: &str,
        paid: bool,
        login: &str,
    ) -> Value {
        let binding = json!({
            "account": account, "destination": {"host": host, "subdomains": false},
            "purpose": purpose,
        });
        let put = json!({
            "bindings": [binding], "placement": "BearerHeader", "paid": paid,
            "value": login.as_bytes(),
        });
        self.owner("secret.put", put)["secret"].take()
    }

    /// The serving host's bound WebSocket door address, learned from `<keys>/ws-door`.
    pub fn ws_door(&self) -> String {
        door::read_ws_door(&self.machine.keys()).expect("the host publishes ws-door")
    }

    /// This serving machine's id, as published in `status["machine"]`.
    pub fn machine_id(&self) -> core_pack_api::base::fingerprint::Id {
        read(&self.status["machine"])
    }

    /// Enrols a device signing key of the Owner's own in `folder`, returning a [`Seat`] for
    /// authenticating as the Owner over the WebSocket or seats door.
    pub fn owner_key(&self, folder: &str) -> Seat {
        let owner = self.first_person().clone();
        let seat = Seat {
            id: owner.clone(),
            folder: self.file(folder),
        };
        let args = OwnKey::make(&seat.folder)
            .expect("a key folder")
            .enrol_args(read(&self.status["vault"]), read(&owner));
        self.owner("people.enrol_key", json!(args));
        seat
    }

    /// Connects `seat` to the host's TCP WebSocket door at `addr`, proving its key with an
    /// optional browser-style `Origin` header and no decoded size cap.
    pub fn connect_ws(
        &self,
        seat: &Seat,
        addr: &str,
        origin: Option<&str>,
    ) -> door::ws_client::Wire<std::net::TcpStream> {
        self.connect_ws_with_beat(seat, addr, origin, None)
    }

    /// Like [`Home::connect_ws`], with optional holder-configured silence detection (`beat`).
    pub fn connect_ws_with_beat(
        &self,
        seat: &Seat,
        addr: &str,
        origin: Option<&str>,
        beat: Option<door::ws_client::sub::Beat>,
    ) -> door::ws_client::Wire<std::net::TcpStream> {
        let stream = std::net::TcpStream::connect(addr).expect("connect WebSocket door");
        stream
            .set_read_timeout(Some(PATIENCE))
            .expect("read timeout");
        stream
            .set_write_timeout(Some(PATIENCE))
            .expect("write timeout");
        let uri = format!("ws://{addr}/door");
        door::ws_client::Wire::open_with_beat(stream, &uri, origin, &seat.key(), None, beat)
            .expect("authenticated WebSocket handshake")
    }

    /// Connects `seat` to the host's TCP WebSocket door at `addr` over TLS 1.3, checking this
    /// machine's signing key against [`Home::machine_id`] before sending the caller's proof.
    pub fn connect_ws_sealed(
        &self,
        seat: &Seat,
        addr: &str,
        origin: Option<&str>,
    ) -> door::ws_client::Wire<door::ws_client::SealedStream<std::net::TcpStream>> {
        self.connect_ws_sealed_with_beat(seat, addr, origin, None)
    }

    /// Like [`Home::connect_ws_sealed`], with optional holder-configured silence detection (`beat`).
    pub fn connect_ws_sealed_with_beat(
        &self,
        seat: &Seat,
        addr: &str,
        origin: Option<&str>,
        beat: Option<door::ws_client::sub::Beat>,
    ) -> door::ws_client::Wire<door::ws_client::SealedStream<std::net::TcpStream>> {
        let uri = format!("wss://{addr}/door");
        door::ws_client::Wire::connect_sealed_with_beat(
            addr,
            Some(PATIENCE),
            &uri,
            origin,
            self.machine_id(),
            &seat.key(),
            None,
            beat,
        )
        .expect("sealed authenticated WebSocket handshake")
    }

    /// One call under a seat's own key at the seats' door, its answer as it is.
    pub fn call_as(&self, seat: &Seat, place: &Value, verb: &str, args: Value) -> Value {
        self.tell_as(seat, json!({"verb": verb, "place": place, "args": args}))
    }

    /// The open asks about acts at the vault's own place that reached a seat.
    pub fn asks_of(&self, seat: &Seat) -> Vec<Value> {
        self.asks_of_at(seat, &Value::Null)
    }

    /// The open asks that reached `seat`, called at `place`.
    pub fn asks_of_at(&self, seat: &Seat, place: &Value) -> Vec<Value> {
        let asks = self.call_as(seat, place, "checkin.open_asks", Value::Null);
        read(&output(asks))
    }

    /// A seat says `reply` (`ApproveOnce`, `Deny`), under its own key, to the one open ask about an act at the vault's
    /// own place that reached it.
    pub fn answer_as(&self, seat: &Seat, reply: &str) {
        let asks = self.asks_of(seat);
        let [ask] = asks.as_slice() else {
            panic!("one open ask: {asks:?}")
        };
        self.answer_ask_as(seat, ask, reply);
    }

    /// The same to this one of the asks that reached it.
    pub fn answer_ask_as(&self, seat: &Seat, ask: &Value, reply: &str) {
        let answer = json!({
            "ask": ask["ask"], "effect": ask["effect"], "reply": reply, "proof": "HolderKey",
        });
        output(self.call_as(seat, &Value::Null, "checkin.answer", answer));
    }

    /// Answers a missing-power ask (`ask["opening"]["choices"]`) as `seat` under its key at
    /// `ask["place"]`, returning the raw door answer.
    pub fn answer_power_ask_as(&self, seat: &Seat, ask: &Value, reply: &str) -> Value {
        let choice = ask["opening"]["choices"]
            .as_array()
            .expect("missing-power ask offers choices")
            .iter()
            .find(|c| c["choice"] == reply && c["proof"] == "HolderKey")
            .or_else(|| {
                ask["opening"]["choices"]
                    .as_array()
                    .and_then(|cs| cs.iter().find(|c| c["choice"] == reply))
            })
            .unwrap_or_else(|| panic!("no {reply:?} choice offered on ask: {ask}"));
        self.tell_as(
            seat,
            json!({
                "verb": "checkin.answer",
                "place": ask["place"],
                "call": choice["call_name"],
                "args": {
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": reply,
                    "proof": choice["proof"],
                },
            }),
        )
    }

    /// The same with the parameters of the door's `call` as they stand.
    pub fn tell_as(&self, seat: &Seat, params: Value) -> Value {
        door::call_as(&self.seats, &seat.key(), &params.to_string())
            .expect("the seats' door answers")
            .0
    }

    /// A call of a seat's in the home's world that is done: its output.
    #[track_caller]
    pub fn by(&self, seat: &Seat, verb: &str, args: Value) -> Value {
        output(self.call_as(seat, &self.place, verb, args))
    }

    /// The vault's short number for `id`, which this call of the seat's shows. A thing made here has one at once; one
    /// that came from another machine gets it at a tick, which is waited for.
    pub fn number(&self, seat: &Seat, id: &Value, verb: &str, args: Value) -> String {
        let params = json!({"verb": verb, "place": self.place, "args": args, "id_view": "model"});
        wait_for("a short number", || {
            let done = self.tell_as(seat, params.clone())["result"].take();
            let number = beside(id, &done["output"], &done["model_output"])?;
            (number != id).then(|| text(number).to_string())
        })
    }

    /// The same in the verb's own types, as a program that links its pack calls it (`args_raw`, `output_raw`).
    pub fn typed<A: serde::Serialize, O: serde::de::DeserializeOwned>(
        &self,
        seat: &Seat,
        place: &Value,
        verb: &str,
        args: &A,
    ) -> O {
        let raw = hex::encode(&postcard::to_allocvec(args).expect("plain data"));
        let answer = self.tell_as(seat, json!({"verb": verb, "place": place, "args_raw": raw}));
        assert_eq!(
            answer["result"]["answer"],
            "done",
            "{verb}: {}",
            shown(&answer)
        );
        let raw = text(&answer["result"]["output_raw"]);
        crate::decode(&hex::decode_vec_any_case(raw).expect("hex"))
    }

    /// A note of the Owner's: what `notes.create` answers.
    pub fn note(&self, kind: &str, title: &str, words: &str, tags: &[&str]) -> Value {
        self.owner("notes.create", note(kind, title, words, tags))
    }

    /// A note of a seat's own, as something it observed.
    pub fn note_by(
        &self,
        seat: &Seat,
        kind: &str,
        title: &str,
        words: &str,
        tags: &[&str],
    ) -> Value {
        let note = with(
            &note(kind, title, words, tags),
            json!({"source": "Observed"}),
        );
        self.by(seat, "notes.create", note)
    }

    /// The kind `plan` of notes, which the starts of seats read.
    pub fn plans(&self) {
        self.notes_of("plan", "Plan");
    }

    /// A kind of notes the vault keeps and every reader of a place is shown.
    pub fn notes_of(&self, kind: &str, name: &str) {
        let of = json!({
            "kind": kind, "name": name, "level": "vault", "extraction": "allowed",
            "retention": "durable", "archive_after_days": null,
        });
        self.owner("notes.kind.register", of);
    }

    /// What a hook of the seat's harness prints ([`Home::hook`]), its event on standard input.
    pub fn hooked(&self, seat: &Seat, room: &Value, args: &[&str], event: Value) -> String {
        said(fed(
            &mut self.hook(seat, room, args),
            event.to_string().as_bytes(),
        ))
    }

    /// The newest turns of a room, as `talk.read.room` answers.
    pub fn turns(&self, room: &Value, rows: u64) -> Value {
        self.turns_at(&self.place, room, rows)
    }

    fn turns_at(&self, place: &Value, room: &Value, rows: u64) -> Value {
        let read = json!({"room": room, "after": null, "rows": rows});
        self.owner_at(place, "talk.read.room", read)
    }

    /// The arguments of `talk.turn.post` for a finished turn of these words, after the room's newest.
    pub fn post(&self, room: &Value, words: &str, addressed: Value) -> Value {
        self.post_at(&self.place, room, words, addressed)
    }

    /// The same for a room of another place.
    pub fn post_at(&self, place: &Value, room: &Value, words: &str, addressed: Value) -> Value {
        json!({"placing": {"room": room, "thread": null, "head": self.turns_at(place, room, 1)["head"], "answers": null, "addressed": addressed, "once_for": null, "continues": null, "regenerates": null, "started_session": null},
            "parts": [{"text": words, "quote": null}], "end": "Complete"})
    }
}

/// What `shown` holds in the place where `full` holds `id`.
fn beside<'a>(id: &Value, full: &Value, shown: &'a Value) -> Option<&'a Value> {
    match full {
        Value::Array(items) => {
            let mut pairs = items.iter().zip(shown.as_array()?);
            pairs.find_map(|(full, shown)| beside(id, full, shown))
        }
        Value::Object(fields) => {
            let mut fields = fields.iter();
            fields.find_map(|(name, full)| beside(id, full, shown.get(name)?))
        }
        _ => (full == id).then_some(shown),
    }
}

/// Puts a variable into what a kit's file `.mcp.json` gives the vault's server.
pub fn kit_env(servers: &Path, name: &str, value: &str) {
    let kit = std::fs::read(servers).expect("the kit's servers");
    let mut kit: Value = serde_json::from_slice(&kit).expect("the kit is JSON");
    kit["mcpServers"]["oneiron"]["env"][name] = json!(value);
    std::fs::write(servers, kit.to_string()).expect("the kit is written");
}

/// The arguments of `notes.create`.
pub fn note(kind: &str, title: &str, words: &str, tags: &[&str]) -> Value {
    json!({"kind": kind, "title": title, "tags": tags, "about": [], "text": words, "overrides": {}, "source": "UserStated", "written_from": [], "origin": null})
}

/// The fields of a definition whose agent sits on the native seat, bound to these powers, with these dials.
pub fn definition(powers: &[&str], dials: Value) -> Value {
    json!({
        "name": "Cedar", "description": "a resident", "instructions": "Act only here.",
        "skills": [], "connectors": [], "models": ["fam/alpha-1"], "voice": null,
        "persona_hole": null, "seat": "loop", "dials": dials,
        "bound": {"verbs": powers, "places": [], "propose_only": false},
    })
}

/// The arguments of `tasks.create` for a task of this one line.
pub fn task(line: &str) -> Value {
    json!({"line": line, "role": "Task", "parent": null, "waits_on": [], "due": null, "type_ref": null, "assignee": null, "open_to_take": null, "watch": false, "origin": null, "written_from": [],
        "brief": {"objective": "", "intent": "", "limits": [], "read_first": [], "done_means": [], "ask_when": []}})
}

/// Milliseconds since 1970 by the machine's own clock.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_millis() as u64
}
