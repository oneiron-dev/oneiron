// SPDX-License-Identifier: Apache-2.0
//! Exercise the same checker and redactor as the shipped package.
#[path = "support/private_dir.rs"]
mod private_dir;
use private_dir::Dir;
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

// The guard scans this file too. Assemble the sample paths at runtime.
const USERS: &str = concat!("/", "Users");
const HOMES: &str = concat!("/", "home");
const ROOT_HOME: &str = concat!("/", "root", "/");
const TILDE: &str = concat!("~", "/");
const USER: &str = "neon-guard-user";
const FAKE_HOME: &str = "/opt/neon-guard-home";
const PACKAGE: &str = env!("CARGO_MANIFEST_DIR");

impl Dir {
    fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
}

fn check(root: &Path, args: &[impl AsRef<OsStr>], expected: i32) -> String {
    let mut cmd = Command::new("python3");
    cmd.arg("-I").arg(Path::new(PACKAGE).join("check_no_home_paths.py")).args(args).current_dir(root);
    if root != Path::new(PACKAGE) {
        cmd.env("HOME", FAKE_HOME);
    }
    let output = cmd.output().expect("python3 is required for the home-path guard");
    assert_eq!(output.status.code(), Some(expected), "{cmd:?}: {output:?}");
    if args.first().is_some_and(|a| a.as_ref() == "--self-test") {
        assert!(String::from_utf8_lossy(&output.stderr).contains("OK"), "{output:?}");
    }
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn checker_self_test_passes() {
    check(&Dir::new().0, &["--self-test"], 0);
}

#[test]
fn clean_record_passes() {
    let scratch = Dir::new();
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
    assert!(check(&scratch.0, &[path], 0).contains("0 findings in 0 files; 1 text file checked"));
}

#[test]
fn each_rule_rejects_its_path_on_its_line() {
    let dir = Dir::new();
    let reject = |file: &str, rule: &str, matched: String, suffix: &str| {
        let path = dir.write(
            file,
            format!("{{\n  \"executable\": \"neon-decode\",\n  \"binary\": \"{matched}{suffix}\",\n}}\n"),
        );
        let out = check(&dir.0, &[&path], 1);
        let expected = format!("{}:3:14: {rule}: {matched}\n", path.display());
        assert!(out.contains(&expected), "wanted {expected:?}, got {out}");
    };
    for (file, rule, matched, tail) in [
        ("users.json", "unix-user-home", format!("{USERS}/{USER}"), "/t/neon-decode"),
        ("home.json", "unix-user-home", format!("{HOMES}/{USER}"), "/t/neon-decode"),
        ("escaped.json", "unix-user-home", format!(r"\{HOMES}\/{USER}"), r"\/x"),
        ("root.txt", "root-home", ROOT_HOME.into(), ".cargo/bin/x"),
        ("var-root.txt", "root-home", format!("/var{ROOT_HOME}"), "x"),
        ("windows.txt", "windows-user-home", format!(r"C:\Users\{USER}"), r"\x"),
        ("windows-slash.txt", "windows-user-home", format!("C:/Users/{USER}"), "/x"),
        ("windows-json.json", "windows-user-home", format!(r"C:\\Users\\{USER}"), r"\\x"),
        ("file-url.md", "file-url-home", format!("file://{HOMES}/{USER}"), "/x"),
        ("tilde.log", "tilde-home", TILDE.into(), "notes"),
        ("tilde-user.log", "tilde-home", format!("~{USER}/"), "notes"),
        ("home-variable.txt", "home-variable", FAKE_HOME.into(), "/records/x"),
    ] {
        reject(file, rule, matched, tail);
    }
    let passwd = Command::new("python3")
        .args(["-I", "-c", "import os,pwd\nprint(pwd.getpwuid(os.getuid()).pw_dir)"])
        .output()
        .unwrap();
    let home = String::from_utf8(passwd.stdout).unwrap();
    let home = home.trim().trim_end_matches('/');
    if home.len() > 1 && home != FAKE_HOME {
        reject("passwd.txt", "passwd-home", home.into(), "/x");
    } else {
        eprintln!("No distinct password-database home available for this user");
    }
}

#[test]
fn binary_allowlist_and_usage_contracts() {
    let dir = Dir::new();
    let path = dir.write("neon-decode", format!("\x7fELF\0\0\0{HOMES}/{USER}/src"));
    assert!(check(&dir.0, &[&dir.0], 0).contains(&format!("{}: skipped: binary file", path.display())));
    let path = dir.write("fixture.txt", format!("{HOMES}/{USER}/x\n"));
    check(&dir.0, &[&path], 1);
    check(&dir.0, &[OsStr::new("--allow"), OsStr::new(USER), path.as_os_str()], 0);
    for args in [&[][..], &["no-such-record"], &["--allow", "(", "."], &["--no-such-option", "."]] {
        check(&dir.0, args, 2);
    }
}

// A seal fixes the exact file list. Ignore artifacts left beside that list.
fn shipped_entries(root: &Path) -> Result<Vec<PathBuf>, String> {
    let manifest = root.join("PACKAGE.sha256");
    if !manifest.exists() {
        let mut entries: Vec<_> = fs::read_dir(root)
            .unwrap()
            .map(|e| PathBuf::from(e.unwrap().file_name()))
            .filter(|name| name != Path::new("target") && name != Path::new(".git"))
            .collect();
        entries.sort();
        return Ok(entries);
    }
    let mut files = vec![PathBuf::from("PACKAGE.sha256")];
    let mut missing = Vec::new();
    for (i, line) in fs::read_to_string(manifest).unwrap().lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let bytes = line.as_bytes();
        if bytes.len() <= 66
            || !bytes[..64].iter().all(u8::is_ascii_hexdigit)
            || bytes[64] != b' '
            || !matches!(bytes[65], b' ' | b'*')
        {
            return Err(format!("PACKAGE.sha256 line {}: {line:?}", i + 1));
        }
        let name = &line[66..];
        if !root.join(name).is_file() {
            missing.push(name.to_string());
        }
        files.push(PathBuf::from(name));
    }
    if missing.is_empty() {
        Ok(files)
    } else {
        Err(format!("not in the package tree: {}", missing.join(", ")))
    }
}

#[test]
fn shipped_package_tree_is_clean() {
    let root = Path::new(PACKAGE);
    check(root, &shipped_entries(root).unwrap(), 0);
}

#[test]
fn package_list_decides_what_is_checked() {
    let dir = Dir::new();
    let scan = |status| check(&dir.0, &shipped_entries(&dir.0).unwrap(), status);
    let dirty = format!("{HOMES}/{USER}/src/main.rs\n");
    dir.write("clean.txt", "neon-decode\n");
    dir.write("target/debug/neon-decode.d", &dirty);
    dir.write(".git/config", &dirty);
    scan(0);
    dir.write("notes.md", &dirty);
    assert!(scan(1).contains("notes.md:1:1: unix-user-home: "));

    let left = format!("vendor = {HOMES}/{USER}/vendor\n");
    dir.write("operator.log", &left);
    dir.write(".cargo/config.toml", &left);
    let digest = "0".repeat(64);
    let manifest = |more: &str| dir.write("PACKAGE.sha256", format!("{digest}  clean.txt\n{more}"));
    manifest("");
    scan(0);
    manifest(&format!("{digest} *operator.log\n"));
    let out = scan(1);
    assert!(out.contains(&format!("operator.log:1:10: unix-user-home: {HOMES}/{USER}\n")));
    assert!(!out.contains("config.toml"));
    manifest(&format!("{digest}  src/gone.rs\n"));
    assert!(shipped_entries(&dir.0).unwrap_err().contains("not in the package tree: src/gone.rs"));
    dir.write("PACKAGE.sha256", "not a digest line\n");
    assert!(shipped_entries(&dir.0).unwrap_err().contains("PACKAGE.sha256 line 1"));
}

#[test]
fn record_paths_writes_tokens_for_the_run_folder_package_and_home() {
    let scratch = Dir::new();
    let home = scratch.0.join("home");
    let run_dir = home.join("work").join("evidence");
    fs::create_dir_all(&run_dir).unwrap();
    let home = home.to_str().unwrap().to_string();
    let run_dir = run_dir.to_str().unwrap().to_string();
    let pwd = Command::new("bash").args(["-c", "pwd"]).current_dir(PACKAGE).output().unwrap();
    let package = String::from_utf8(pwd.stdout).unwrap();
    let package = package.trim();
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
        .current_dir(PACKAGE)
        .env("HOME", &home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("bash is required to check record_paths.sh");
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let out = String::from_utf8(output.stdout).unwrap();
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
