// SPDX-License-Identifier: Apache-2.0
//! The hand-in guard against home paths, in every feature set: `check_no_home_paths.py`
//! (run as `python3 -I`) passes its own unit tests, rejects each kind of home path on the line
//! it is on, passes a clean record, and finds the shipped package tree clean (the files
//! `PACKAGE.sha256` lists, or the root without `target/` and `.git/`). `record_paths.sh`
//! (sourced by the record scripts) writes the record folder, the package root and the home
//! directory as tokens. A missing `python3` or `bash` fails the test: a guard that skips is no guard.
use std::{
    env,
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

// Pieces of home-directory paths, joined at run time so that this file itself stays clean.
const USERS: &str = concat!("/", "Users");
const HOMES: &str = concat!("/", "home");
const ROOT_HOME: &str = concat!("/", "root", "/");
const TILDE: &str = concat!("~", "/");
const USER: &str = "neon-guard-user";
/// The HOME every checker run below sees, so that the results do not depend on this machine.
const FAKE_HOME: &str = "/opt/neon-guard-home";

fn package_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn checker() -> PathBuf {
    package_root().join("check_no_home_paths.py")
}

fn run(program: &str, cmd: &mut Command) -> Output {
    match cmd.output() {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => panic!(
            "`{program}` is not on PATH, so the home-path guard cannot run. Install it \
             (Python 3, standard library only, for check_no_home_paths.py) and run the tests again."
        ),
        Err(e) => panic!("cannot start `{program}`: {e}"),
    }
}

/// `python3 -I check_no_home_paths.py ARGS` with HOME set to `home` (None: this machine's HOME).
fn check<S: AsRef<OsStr>>(args: &[S], home: Option<&str>, dir: &Path) -> Output {
    let mut cmd = Command::new("python3");
    cmd.arg("-I").arg(checker()).args(args).current_dir(dir).stdin(Stdio::null());
    if let Some(home) = home {
        cmd.env("HOME", home);
    }
    run("python3", &mut cmd)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn describe(output: &Output) -> String {
    format!("status {:?}\n--- stdout\n{}--- stderr\n{}", output.status.code(), text(&output.stdout), text(&output.stderr))
}

/// A private folder under the system temp directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = env::temp_dir().join(format!(
            "neon-home-path-guard-{}-{label}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn write(&self, name: &str, body: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::File::create(&path).unwrap().write_all(body).unwrap();
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Two clean lines, then `line` as line 3.
fn record_with_line_3(line: &str) -> String {
    format!("{{\n  \"executable\": \"neon-decode\",\n{line}\n}}\n")
}

#[test]
fn checker_self_test_passes() {
    let output = check(&["--self-test"], Some(FAKE_HOME), &package_root());
    assert!(output.status.success(), "--self-test failed:\n{}", describe(&output));
    assert!(text(&output.stderr).contains("OK"), "{}", describe(&output));
}

#[test]
fn clean_record_passes() {
    let scratch = Scratch::new("clean");
    let body = [
        "{",
        "  \"binary\": \"neon-decode\",",
        "  \"binary_sha256\": \"6b5c835f3a0886821549f5d1d44a3c18838a3a96b25da0e7d747ca651e04d55c\",",
        "  \"file\": \"recorded_wire/01_hello.json\",",
        "  \"rustflags\": \"--remap-path-prefix=<package>=/src --remap-path-prefix=<home>/.cargo=/cargo --remap-path-prefix=<home>=/builder\",",
        "  \"note\": \"remapped sources live under /src, /cargo/registry and /builder; the bare words /home and /Users name no one\",",
        &format!("  \"docs\": \"https://example.com{HOMES}/{USER}/page and http://host{USERS}/{USER}/\","),
        &format!("  \"placeholder\": \"{HOMES}/<name>/ and {USERS}/$USER/ and ~<name>/\","),
        "  \"trace\": \"openat(AT_FDCWD, \\\"<run>/neon-decode\\\", O_RDONLY) = 3\"",
        "}",
    ]
    .join("\n");
    let path = scratch.write("RELEASE-RECORD.json", body.as_bytes());
    let output = check(&[&path], Some(FAKE_HOME), &scratch.0);
    assert_eq!(output.status.code(), Some(0), "clean record rejected:\n{}", describe(&output));
    assert!(text(&output.stdout).contains("0 findings in 0 files; 1 text file checked"), "{}", describe(&output));
}

#[test]
fn each_rule_rejects_its_path_on_its_line() {
    let windows_backslash = format!("C:\\Users\\{USER}");
    let windows_slash = format!("C:/Users/{USER}");
    let windows_json = format!("C:\\\\Users\\\\{USER}");
    let cases: Vec<(&str, &str, String, String)> = vec![
        // (file name, rule, line 3, matched text); each match starts at column 14, after `  "binary": "`.
        ("users.json", "unix-user-home", format!("  \"binary\": \"{USERS}/{USER}/t/neon-decode\","), format!("{USERS}/{USER}")),
        ("home.json", "unix-user-home", format!("  \"binary\": \"{HOMES}/{USER}/t/neon-decode\","), format!("{HOMES}/{USER}")),
        ("escaped.json", "unix-user-home", format!("  \"binary\": \"\\{HOMES}\\/{USER}\\/x\","), format!("\\{HOMES}\\/{USER}")),
        ("root.txt", "root-home", format!("  \"binary\": \"{ROOT_HOME}.cargo/bin/x\","), ROOT_HOME.to_string()),
        ("var-root.txt", "root-home", format!("  \"binary\": \"/var{ROOT_HOME}x\","), format!("/var{ROOT_HOME}")),
        ("windows.txt", "windows-user-home", format!("  \"binary\": \"{windows_backslash}\\x\","), windows_backslash.clone()),
        ("windows-slash.txt", "windows-user-home", format!("  \"binary\": \"{windows_slash}/x\","), windows_slash.clone()),
        ("windows-json.json", "windows-user-home", format!("  \"binary\": \"{windows_json}\\\\x\","), windows_json.clone()),
        ("file-url.md", "file-url-home", format!("  \"binary\": \"file://{HOMES}/{USER}/x\","), format!("file://{HOMES}/{USER}")),
        ("tilde.log", "tilde-home", format!("  \"binary\": \"{TILDE}notes\","), TILDE.to_string()),
        ("tilde-user.log", "tilde-home", format!("  \"binary\": \"~{USER}/notes\","), format!("~{USER}/")),
        ("home-variable.txt", "home-variable", format!("  \"binary\": \"{FAKE_HOME}/records/x\","), FAKE_HOME.to_string()),
    ];
    let scratch = Scratch::new("rules");
    for (name, rule, line, matched) in &cases {
        let path = scratch.write(name, record_with_line_3(line).as_bytes());
        let output = check(&[&path], Some(FAKE_HOME), &scratch.0);
        let expected = format!("{}:3:14: {rule}: {matched}\n", path.display());
        assert_eq!(output.status.code(), Some(1), "{name}: not rejected:\n{}", describe(&output));
        assert!(text(&output.stdout).contains(&expected), "{name}: wanted {expected:?}\n{}", describe(&output));
    }

    // The password-database home of this user, when the machine has one (a container user may not).
    let mut ask = Command::new("python3");
    ask.args(["-I", "-c", "import os, pwd\nprint(pwd.getpwuid(os.getuid()).pw_dir)"]);
    let passwd = text(&run("python3", &mut ask).stdout).trim().trim_end_matches('/').to_string();
    if passwd.len() > 1 && passwd != FAKE_HOME {
        let path = scratch.write("passwd.txt", record_with_line_3(&format!("  \"binary\": \"{passwd}/x\",")).as_bytes());
        let output = check(&[&path], Some(FAKE_HOME), &scratch.0);
        let expected = format!("{}:3:14: passwd-home: {passwd}\n", path.display());
        assert_eq!(output.status.code(), Some(1), "passwd-home not rejected:\n{}", describe(&output));
        assert!(text(&output.stdout).contains(&expected), "wanted {expected:?}\n{}", describe(&output));
    } else {
        eprintln!("note: this user has no password-database home longer than one character; passwd-home not exercised here (its unit test still runs in --self-test)");
    }
}

#[test]
fn binary_file_is_skipped_and_listed() {
    let scratch = Scratch::new("binary");
    let mut body = b"\x7fELF\0\0\0".to_vec();
    body.extend_from_slice(format!("{HOMES}/{USER}/src").as_bytes());
    let path = scratch.write("neon-decode", &body);
    let output = check(&[&scratch.0], Some(FAKE_HOME), &scratch.0);
    assert_eq!(output.status.code(), Some(0), "{}", describe(&output));
    let listed = format!("{}: skipped: binary file", path.display());
    assert!(text(&output.stdout).contains(&listed), "{}", describe(&output));
}

#[test]
fn allow_admits_a_deliberate_fixture() {
    let scratch = Scratch::new("allow");
    let path = scratch.write("fixture.txt", format!("{HOMES}/{USER}/x\n").as_bytes());
    assert_eq!(check(&[&path], Some(FAKE_HOME), &scratch.0).status.code(), Some(1));
    let allowed = check(&[OsStr::new("--allow"), OsStr::new(USER), path.as_os_str()], Some(FAKE_HOME), &scratch.0);
    assert_eq!(allowed.status.code(), Some(0), "{}", describe(&allowed));
}

#[test]
fn usage_and_read_errors_exit_2() {
    let scratch = Scratch::new("usage");
    let none: [&str; 0] = [];
    for (label, output) in [
        ("no path", check(&none, Some(FAKE_HOME), &scratch.0)),
        ("missing path", check(&["no-such-record"], Some(FAKE_HOME), &scratch.0)),
        ("bad --allow", check(&["--allow", "(", "."], Some(FAKE_HOME), &scratch.0)),
        ("unknown option", check(&["--no-such-option", "."], Some(FAKE_HOME), &scratch.0)),
    ] {
        assert_eq!(output.status.code(), Some(2), "{label}:\n{}", describe(&output));
    }
}

/// What a check of the shipped tree reads, relative to `root`. With `PACKAGE.sha256` in the root:
/// exactly the files it lists, and itself; a listed file that is missing is an error. Without it
/// (a development tree): every entry of the root but `target/` and `.git/`. So a file that a
/// runner or a person leaves in the root of a sealed package is not taken for a shipped one.
fn shipped_entries(root: &Path) -> Result<Vec<PathBuf>, String> {
    let manifest = root.join("PACKAGE.sha256");
    if !manifest.exists() {
        let mut entries = Vec::new();
        for entry in fs::read_dir(root).map_err(|e| format!("cannot list {}: {e}", root.display()))? {
            let name = entry.map_err(|e| format!("cannot list {}: {e}", root.display()))?.file_name();
            if name != "target" && name != ".git" {
                entries.push(PathBuf::from(name));
            }
        }
        entries.sort();
        return Ok(entries);
    }
    let text = fs::read_to_string(&manifest).map_err(|e| format!("cannot read PACKAGE.sha256: {e}"))?;
    let mut entries = vec![PathBuf::from("PACKAGE.sha256")];
    let mut missing = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        // A `sha256sum` / `shasum -a 256` line: 64 hex digits, a space, a space or `*`, the path.
        let bytes = line.as_bytes();
        let well_formed = bytes.len() > 66
            && bytes[..64].iter().all(u8::is_ascii_hexdigit)
            && bytes[64] == b' '
            && (bytes[65] == b' ' || bytes[65] == b'*');
        if !well_formed {
            return Err(format!("PACKAGE.sha256 line {}: not `<sha256>  <path>`: {line:?}", index + 1));
        }
        let name = &line[66..];
        if !root.join(name).is_file() {
            missing.push(name.to_string());
        }
        entries.push(PathBuf::from(name));
    }
    if !missing.is_empty() {
        return Err(format!(
            "PACKAGE.sha256 lists {} file(s) that are not in the package tree: {}",
            missing.len(),
            missing.join(", ")
        ));
    }
    Ok(entries)
}

/// The checker on the shipped files of `root` (see `shipped_entries`), run from `root`.
fn check_shipped_tree(root: &Path, home: Option<&str>) -> Result<Output, String> {
    let entries = shipped_entries(root)?;
    Ok(check(&entries, home, root))
}

#[test]
fn shipped_package_tree_is_clean() {
    let root = package_root();
    let mode = if root.join("PACKAGE.sha256").exists() {
        "the files PACKAGE.sha256 lists"
    } else {
        "the root without target/ and .git/ (no PACKAGE.sha256)"
    };
    // This machine's own HOME and password-database home apply here.
    let output = check_shipped_tree(&root, None).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        output.status.code(),
        Some(0),
        "the shipped package tree ({mode}) names a home directory; fix the file, or report it to its owner:\n{}",
        describe(&output)
    );
}

#[test]
fn package_list_decides_what_is_checked() {
    let scratch = Scratch::new("listed");
    let digest = "0".repeat(64);
    scratch.write("clean.txt", b"neon-decode\n");
    let left_behind = format!("vendor = {HOMES}/{USER}/vendor\n");
    scratch.write("operator.log", left_behind.as_bytes());
    fs::create_dir_all(scratch.0.join(".cargo")).unwrap();
    scratch.write(".cargo/config.toml", left_behind.as_bytes());

    // Only clean.txt is listed: the files left in the root are not shipped, so the check passes.
    scratch.write("PACKAGE.sha256", format!("{digest}  clean.txt\n").as_bytes());
    let output = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap();
    assert_eq!(output.status.code(), Some(0), "unlisted files were checked:\n{}", describe(&output));

    // The same file listed (in the binary-mode form too): the check fails and names it.
    scratch.write("PACKAGE.sha256", format!("{digest}  clean.txt\n{digest} *operator.log\n").as_bytes());
    let output = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap();
    assert_eq!(output.status.code(), Some(1), "a listed dirty file passed:\n{}", describe(&output));
    let expected = format!("operator.log:1:10: unix-user-home: {HOMES}/{USER}\n");
    assert!(text(&output.stdout).contains(&expected), "wanted {expected:?}\n{}", describe(&output));
    assert!(!text(&output.stdout).contains("config.toml"), "{}", describe(&output));

    // A listed file that is missing, and a malformed line: errors that say so.
    scratch.write("PACKAGE.sha256", format!("{digest}  clean.txt\n{digest}  src/gone.rs\n").as_bytes());
    let error = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap_err();
    assert!(error.contains("not in the package tree: src/gone.rs"), "{error}");
    scratch.write("PACKAGE.sha256", b"not a digest line\n");
    let error = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap_err();
    assert!(error.contains("PACKAGE.sha256 line 1"), "{error}");
}

#[test]
fn development_tree_without_package_list_skips_target_and_git() {
    let scratch = Scratch::new("development");
    let dirty = format!("{HOMES}/{USER}/src/main.rs\n");
    scratch.write("clean.txt", b"neon-decode\n");
    for dir in ["target/debug", ".git"] {
        fs::create_dir_all(scratch.0.join(dir)).unwrap();
    }
    scratch.write("target/debug/neon-decode.d", dirty.as_bytes());
    scratch.write(".git/config", dirty.as_bytes());
    let output = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap();
    assert_eq!(output.status.code(), Some(0), "target/ or .git/ was checked:\n{}", describe(&output));

    scratch.write("notes.md", dirty.as_bytes());
    let output = check_shipped_tree(&scratch.0, Some(FAKE_HOME)).unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", describe(&output));
    assert!(text(&output.stdout).contains("notes.md:1:1: unix-user-home: "), "{}", describe(&output));
}

#[test]
fn record_paths_writes_tokens_for_the_run_folder_package_and_home() {
    let scratch = Scratch::new("redact");
    let home = scratch.0.join("home");
    let run_dir = home.join("work").join("evidence");
    fs::create_dir_all(&run_dir).unwrap();
    let home = home.to_str().unwrap().to_string();
    let run_dir = run_dir.to_str().unwrap().to_string();
    let package = root_text();
    let input = format!(
        "Compiling neon-decode v0.1.0 ({package})\n\
         RUSTFLAGS=--remap-path-prefix={package}=/src --remap-path-prefix={home}/.cargo=/cargo --remap-path-prefix={home}=/builder\n\
         readlink(\"/proc/self/exe\", \"{run_dir}/neon-decode\", 4096) = 60\n\
         {home}-other/x {home}2 /mnt{run_dir}\n"
    );
    let script = "set -euo pipefail\n\
                  source ./record_paths.sh\n\
                  record_paths_init \"$1\"\n\
                  redact_paths\n\
                  digest_by_name \"$PWD/record_paths.sh\"\n";
    let mut cmd = Command::new("bash");
    cmd.args(["-c", script, "record_paths", &run_dir])
        .current_dir(package_root())
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => panic!("`bash` is not on PATH: record_paths.sh cannot be tested"),
        Err(e) => panic!("cannot start bash: {e}"),
    };
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", describe(&output));
    let out = text(&output.stdout);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "Compiling neon-decode v0.1.0 (<package>)", "{out}");
    assert_eq!(
        lines[1],
        "RUSTFLAGS=--remap-path-prefix=<package>=/src --remap-path-prefix=<home>/.cargo=/cargo --remap-path-prefix=<home>=/builder",
        "{out}"
    );
    assert_eq!(lines[2], "readlink(\"/proc/self/exe\", \"<run>/neon-decode\", 4096) = 60", "{out}");
    // Whole path components only: a longer name or a path that merely contains the prefix stays.
    assert_eq!(lines[3], format!("{home}-other/x {home}2 /mnt{run_dir}"), "{out}");
    let digest: Vec<&str> = lines[4].split("  ").collect();
    assert_eq!(digest.len(), 2, "{out}");
    assert_eq!(digest[0].len(), 64, "{out}");
    assert_eq!(digest[1], "record_paths.sh", "{out}");
}

fn root_text() -> String {
    // record_paths_init writes the package root as `cd ... && pwd` gives it.
    let output = run("bash", Command::new("bash").args(["-c", "pwd"]).current_dir(package_root()));
    text(&output.stdout).trim().to_string()
}
