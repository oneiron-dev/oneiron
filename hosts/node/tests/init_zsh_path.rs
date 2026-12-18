//! Integration tests for `<program> host init zsh`.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const NODE: &str = env!("CARGO_BIN_EXE_host-node");
const SYSTEM_PATH: &str = "/usr/bin:/bin";

struct RestoreMode {
    path: PathBuf,
    mode: u32,
}

impl Drop for RestoreMode {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, fs::Permissions::from_mode(self.mode));
    }
}

fn find_zsh() -> PathBuf {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path_var| std::env::split_paths(&path_var).collect::<Vec<_>>())
        .map(|dir| dir.join("zsh"))
        .collect();
    for fixed in [
        "/bin/zsh",
        "/usr/bin/zsh",
        "/opt/homebrew/bin/zsh",
        "/usr/local/bin/zsh",
    ] {
        candidates.push(PathBuf::from(fixed));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.is_absolute() && is_exec(candidate))
        .expect("required shell zsh is not available; cannot run zsh integration checks")
}

fn is_exec(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

fn write_exec(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn stage_oneiron(bin_dir: &Path, label: &str) -> PathBuf {
    let exe = bin_dir.join("oneiron");
    let body = format!("#!/bin/sh\nprintf '%s\\n' '{label}'\n");
    write_exec(&exe, &body);
    exe
}

fn join_paths(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs.iter().copied()).unwrap()
}

fn run_init(
    home: Option<&OsStr>,
    zdotdir: Option<&OsStr>,
    path_env: Option<&OsStr>,
    cwd: &Path,
    args: &[&str],
) -> Output {
    let mut cmd = Command::new(NODE);
    cmd.env_clear()
        .current_dir(cwd)
        .args(["host", "init", "zsh"])
        .args(args);
    if let Some(home) = home {
        cmd.env("HOME", home);
    }
    if let Some(zdotdir) = zdotdir {
        cmd.env("ZDOTDIR", zdotdir);
    }
    if let Some(path_env) = path_env {
        cmd.env("PATH", path_env);
    }
    cmd.output().unwrap()
}

fn run_zsh(
    zsh: &Path,
    home: &Path,
    zdotdir: Option<&Path>,
    path_env: &OsStr,
    cwd: &Path,
    script: &str,
) -> Output {
    let mut cmd = Command::new(zsh);
    cmd.env_clear()
        .current_dir(cwd)
        .env("HOME", home)
        .env("PATH", path_env)
        .args(["-ic", script]);
    if let Some(zdotdir) = zdotdir {
        cmd.env("ZDOTDIR", zdotdir);
    }
    cmd.output().unwrap()
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn dir_entries(dir: &Path) -> Vec<OsString> {
    let mut names: Vec<OsString> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    names
}

fn assert_single_warning(stderr: &str, expected_path: &Path) {
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(lines.len(), 1, "expected 1 warning line, got: {stderr:?}");
    let expected = expected_path.to_str().unwrap();
    assert!(
        lines[0].contains(expected),
        "warning {lines:?} does not name {expected}"
    );
}

#[test]
fn zsh_resolution_preview_warning_idempotence_and_retarget() {
    let zsh = find_zsh();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("work");
    let home = root.path().join("my home's \"dir\" $HOME");
    let decoy_bin = root.path().join("decoy bin");
    let extra_a = root.path().join("extra a");
    let extra_b = root.path().join("extra b");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&extra_a).unwrap();
    fs::create_dir_all(&extra_b).unwrap();

    let decoy_exe = stage_oneiron(&decoy_bin, "oneiron-decoy");
    let decoy_bytes = fs::read(&decoy_exe).unwrap();
    let decoy_mode = fs::metadata(&decoy_exe).unwrap().permissions().mode() & 0o777;

    let engine_a = home.join(".oneiron");
    let bin_a = engine_a.join("bin");
    let exe_a = stage_oneiron(&bin_a, "oneiron-alpha");

    let engine_b = home.join("alt 'engine' \"$USER\"");
    let bin_b = engine_b.join("bin");
    let exe_b = stage_oneiron(&bin_b, "oneiron-beta");

    let unused_zdot = home.join("unused-zdot");
    fs::create_dir_all(&unused_zdot).unwrap();
    let unused_zshrc = unused_zdot.join(".zshrc");
    let unused_bytes = b"# unused zdotdir file\n";
    fs::write(&unused_zshrc, unused_bytes).unwrap();

    let incoming_path = join_paths(&[
        &decoy_bin,
        &extra_a,
        &bin_a,
        &extra_b,
        &bin_a,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);

    // Preview before any .zshrc exists: warns on decoy, writes nothing.
    let home_entries_before = dir_entries(&home);
    let preview = run_init(
        Some(home.as_os_str()),
        None,
        Some(incoming_path.as_os_str()),
        &cwd,
        &["--no-shell-changes"],
    );
    assert!(
        preview.status.success(),
        "preview failed: {}",
        stderr_str(&preview)
    );
    assert_single_warning(&stderr_str(&preview), &decoy_exe);
    assert!(!home.join(".zshrc").exists());
    assert_eq!(dir_entries(&home), home_entries_before);
    let preview_text = stdout_str(&preview);
    assert!(
        preview_text.ends_with("# oneiron PATH\n"),
        "{preview_text:?}"
    );
    assert_eq!(preview_text.lines().count(), 1);

    // Sourcing preview snippet twice in fresh interactive zsh yields the same PATH.
    let snip_file = root.path().join("preview.zsh");
    fs::write(&snip_file, &preview.stdout).unwrap();
    let snip_check = run_zsh(
        &zsh,
        &home,
        None,
        incoming_path.as_os_str(),
        &cwd,
        &format!(
            concat!(
                "source '{}' && p1=$PATH && source '{}' && ",
                "[[ \"$p1\" == \"$PATH\" ]] && ",
                "print -r -- \"$(command -v oneiron)\" && ",
                "oneiron && print -r -- \"$PATH\"",
            ),
            snip_file.to_str().unwrap(),
            snip_file.to_str().unwrap()
        ),
    );
    assert!(
        snip_check.status.success(),
        "zsh preview failed: {}",
        stderr_str(&snip_check)
    );
    let snip_lines: Vec<&str> = std::str::from_utf8(&snip_check.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(snip_lines[0], exe_a.to_str().unwrap());
    assert_eq!(snip_lines[1], "oneiron-alpha");
    let expected_path_a = join_paths(&[
        &bin_a,
        &decoy_bin,
        &extra_a,
        &extra_b,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);
    assert_eq!(snip_lines[2], expected_path_a.to_str().unwrap());

    // Install into default $HOME/.zshrc.
    let install = run_init(
        Some(home.as_os_str()),
        None,
        Some(incoming_path.as_os_str()),
        &cwd,
        &[],
    );
    assert!(
        install.status.success(),
        "install failed: {}",
        stderr_str(&install)
    );
    assert_single_warning(&stderr_str(&install), &decoy_exe);
    let zshrc = home.join(".zshrc");
    assert_eq!(stdout_str(&install), format!("{}\n", zshrc.display()));
    assert_eq!(fs::read(&zshrc).unwrap(), preview.stdout);
    assert_eq!(fs::read(&decoy_exe).unwrap(), decoy_bytes);
    assert_eq!(
        fs::metadata(&decoy_exe).unwrap().permissions().mode() & 0o777,
        decoy_mode
    );
    assert_eq!(fs::read(&unused_zshrc).unwrap(), unused_bytes);

    // Fresh interactive zsh reads $HOME/.zshrc, overrides decoy, deduplicates, preserves order.
    let startup_a = run_zsh(
        &zsh,
        &home,
        None,
        incoming_path.as_os_str(),
        &cwd,
        concat!(
            "p1=$PATH; source \"$HOME/.zshrc\"; ",
            "[[ \"$p1\" == \"$PATH\" ]] || exit 9; ",
            "print -r -- \"$(command -v oneiron)\"; ",
            "oneiron; print -r -- \"$PATH\"",
        ),
    );
    assert!(
        startup_a.status.success(),
        "zsh startup A failed: {}",
        stderr_str(&startup_a)
    );
    let lines_a: Vec<&str> = std::str::from_utf8(&startup_a.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines_a[0], exe_a.to_str().unwrap());
    assert_eq!(lines_a[1], "oneiron-alpha");
    assert_eq!(lines_a[2], expected_path_a.to_str().unwrap());
    let bin_a_count = lines_a[2]
        .split(':')
        .filter(|entry| *entry == bin_a.to_str().unwrap())
        .count();
    assert_eq!(bin_a_count, 1);

    // Idempotence: second identical init preserves bytes, mode, inode; no warning if target first.
    fs::set_permissions(&zshrc, fs::Permissions::from_mode(0o640)).unwrap();
    let meta_before = fs::metadata(&zshrc).unwrap();
    let bytes_before = fs::read(&zshrc).unwrap();
    let path_target_first = join_paths(&[&bin_a, &decoy_bin, Path::new("/usr/bin")]);
    let repeat = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_target_first.as_os_str()),
        &cwd,
        &[],
    );
    assert!(
        repeat.status.success(),
        "repeat failed: {}",
        stderr_str(&repeat)
    );
    assert_eq!(stdout_str(&repeat), format!("{}\n", zshrc.display()));
    assert_eq!(
        stderr_str(&repeat),
        "",
        "unexpected warning when target is first"
    );
    let meta_after = fs::metadata(&zshrc).unwrap();
    assert_eq!(fs::read(&zshrc).unwrap(), bytes_before);
    assert_eq!(meta_after.permissions().mode() & 0o777, 0o640);
    assert_eq!(meta_after.ino(), meta_before.ino());

    // No warning when no oneiron exists on PATH.
    let no_match = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--no-shell-changes"],
    );
    assert!(no_match.status.success());
    assert_eq!(stderr_str(&no_match), "");

    // Both option orders produce identical preview for retarget B.
    let engine_b_str = engine_b.to_str().unwrap();
    let prev_b1 = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine_b_str, "--no-shell-changes"],
    );
    let prev_b2 = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--no-shell-changes", "--to", engine_b_str],
    );
    assert!(prev_b1.status.success() && prev_b2.status.success());
    assert_eq!(prev_b1.stdout, prev_b2.stdout);

    // Retarget to B when A is first on PATH: warns on A, replaces line, keeps mode 0o640.
    let retarget = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_target_first.as_os_str()),
        &cwd,
        &["--to", engine_b_str],
    );
    assert!(
        retarget.status.success(),
        "retarget failed: {}",
        stderr_str(&retarget)
    );
    assert_single_warning(&stderr_str(&retarget), &exe_a);
    assert_eq!(stdout_str(&retarget), format!("{}\n", zshrc.display()));
    assert_eq!(fs::read(&zshrc).unwrap(), prev_b1.stdout);
    assert_eq!(
        fs::metadata(&zshrc).unwrap().permissions().mode() & 0o777,
        0o640
    );

    let startup_b = run_zsh(
        &zsh,
        &home,
        None,
        path_target_first.as_os_str(),
        &cwd,
        "print -r -- \"$(command -v oneiron)\"; oneiron; print -r -- \"$PATH\"",
    );
    assert!(
        startup_b.status.success(),
        "zsh startup B failed: {}",
        stderr_str(&startup_b)
    );
    let lines_b: Vec<&str> = std::str::from_utf8(&startup_b.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines_b[0], exe_b.to_str().unwrap());
    assert_eq!(lines_b[1], "oneiron-beta");
    let expected_path_b = join_paths(&[&bin_b, &bin_a, &decoy_bin, Path::new("/usr/bin")]);
    assert_eq!(lines_b[2], expected_path_b.to_str().unwrap());
    assert_eq!(fs::read(&unused_zshrc).unwrap(), unused_bytes);
}

#[test]
fn zdotdir_no_newline_lookalikes_and_empty_path() {
    let zsh = find_zsh();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home with space");
    let zdotdir = home.join("zdot 'dir'");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&zdotdir).unwrap();

    let engine_a = home.join(".oneiron");
    let bin_a = engine_a.join("bin");
    let exe_a = stage_oneiron(&bin_a, "zdot-alpha");

    let engine_b = home.join("engine-b");
    let bin_b = engine_b.join("bin");
    let exe_b = stage_oneiron(&bin_b, "zdot-beta");

    // Unused $HOME/.zshrc must stay untouched when ZDOTDIR is set.
    let home_zshrc = home.join(".zshrc");
    let home_zshrc_sentinel = b"export HOME_ZSHRC_ONLY=1\n";
    fs::write(&home_zshrc, home_zshrc_sentinel).unwrap();

    // Pre-existing $ZDOTDIR/.zshrc with lookalike comments, blanks, mode 0o600, and NO final LF.
    let zdot_zshrc = zdotdir.join(".zshrc");
    let prefix = concat!(
        "# oneiron PATH\n",
        "# oneiron PATH helper\n",
        "# oneiron path\n",
        "# export PATH=\"/fake:$PATH\" # oneiron PATH\n",
        "\n",
        "export KEEP_ONEIRON='oneiron' # oneiron PATH backup\n",
        "export FINAL_NO_NL='still here'",
    );
    fs::write(&zdot_zshrc, prefix.as_bytes()).unwrap();
    fs::set_permissions(&zdot_zshrc, fs::Permissions::from_mode(0o600)).unwrap();

    let out = run_init(
        Some(home.as_os_str()),
        Some(zdotdir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert!(
        out.status.success(),
        "zdotdir init failed: {}",
        stderr_str(&out)
    );
    assert_eq!(stdout_str(&out), format!("{}\n", zdot_zshrc.display()));
    assert_eq!(fs::read(&home_zshrc).unwrap(), home_zshrc_sentinel);
    assert_eq!(
        fs::metadata(&zdot_zshrc).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let after_a = fs::read_to_string(&zdot_zshrc).unwrap();
    assert!(after_a.starts_with(&format!("{prefix}\n")));
    let managed_count = after_a
        .lines()
        .filter(|l| l.ends_with(" # oneiron PATH") && !l.trim_start().starts_with('#'))
        .count();
    assert_eq!(managed_count, 1);

    // Interactive zsh with ZDOTDIR sees preserved variables and resolves oneiron.
    let check_a = run_zsh(
        &zsh,
        &home,
        Some(&zdotdir),
        OsStr::new(SYSTEM_PATH),
        &cwd,
        concat!(
            "print -r -- \"$KEEP_ONEIRON|$FINAL_NO_NL\"; ",
            "print -r -- \"$(command -v oneiron)\"; oneiron",
        ),
    );
    assert!(
        check_a.status.success(),
        "zsh zdotdir failed: {}",
        stderr_str(&check_a)
    );
    let lines: Vec<&str> = std::str::from_utf8(&check_a.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines[0], "oneiron|still here");
    assert_eq!(lines[1], exe_a.to_str().unwrap());
    assert_eq!(lines[2], "zdot-alpha");

    // Empty incoming PATH yields PATH == bin_a with no trailing colon.
    let empty_path_check = run_zsh(
        &zsh,
        &home,
        Some(&zdotdir),
        OsStr::new(""),
        &cwd,
        "print -r -- \"$PATH\"",
    );
    assert!(empty_path_check.status.success());
    assert_eq!(
        stdout_str(&empty_path_check),
        format!("{}\n", bin_a.display())
    );

    // Append a trailing no-newline user line, then retarget to B; prefix & suffix stay exact.
    let trailing = "export AFTER_NO_NL='kept'";
    fs::write(&zdot_zshrc, format!("{after_a}{trailing}")).unwrap();
    fs::set_permissions(&zdot_zshrc, fs::Permissions::from_mode(0o600)).unwrap();

    let retarget = run_init(
        Some(home.as_os_str()),
        Some(zdotdir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine_b.to_str().unwrap()],
    );
    assert!(
        retarget.status.success(),
        "zdotdir retarget failed: {}",
        stderr_str(&retarget)
    );
    let after_b = fs::read_to_string(&zdot_zshrc).unwrap();
    assert!(after_b.starts_with(&format!("{prefix}\n")));
    assert!(after_b.ends_with(&format!("\n{trailing}")));
    assert_eq!(
        fs::metadata(&zdot_zshrc).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(fs::read(&home_zshrc).unwrap(), home_zshrc_sentinel);

    let check_b = run_zsh(
        &zsh,
        &home,
        Some(&zdotdir),
        OsStr::new(SYSTEM_PATH),
        &cwd,
        "print -r -- \"$AFTER_NO_NL\"; print -r -- \"$(command -v oneiron)\"; oneiron",
    );
    assert!(check_b.status.success());
    let lines_b: Vec<&str> = std::str::from_utf8(&check_b.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines_b[0], "kept");
    assert_eq!(lines_b[1], exe_b.to_str().unwrap());
    assert_eq!(lines_b[2], "zdot-beta");

    // Empty ZDOTDIR="" falls back to $HOME/.zshrc, leaving $ZDOTDIR/.zshrc untouched.
    let zdot_before_fallback = fs::read(&zdot_zshrc).unwrap();
    let fallback = run_init(
        Some(home.as_os_str()),
        Some(OsStr::new("")),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert!(fallback.status.success());
    assert_eq!(stdout_str(&fallback), format!("{}\n", home_zshrc.display()));
    assert_eq!(fs::read(&zdot_zshrc).unwrap(), zdot_before_fallback);
}

#[test]
fn never_creates_bin_or_executes_user_or_path_commands() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let non_exec_dir = root.path().join("non-exec");
    let dir_named_oneiron = root.path().join("dir-cmd");
    let trap_bin = root.path().join("trap-bin");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&non_exec_dir).unwrap();
    fs::create_dir_all(dir_named_oneiron.join("oneiron")).unwrap();

    // Non-executable file named oneiron must be ignored.
    let non_exec_file = non_exec_dir.join("oneiron");
    fs::write(&non_exec_file, "#!/bin/sh\necho nope\n").unwrap();
    fs::set_permissions(&non_exec_file, fs::Permissions::from_mode(0o644)).unwrap();

    // Trap executable on PATH that creates a marker if ever invoked.
    let trap_bin_marker = root.path().join("trap-bin-ran");
    let trap_exe = trap_bin.join("oneiron");
    write_exec(
        &trap_exe,
        &format!("#!/bin/sh\nprintf ran > '{}'\n", trap_bin_marker.display()),
    );

    // Trap line inside existing .zshrc that would create a marker if evaluated during edit.
    let trap_zshrc_marker = root.path().join("trap-zshrc-ran");
    fs::write(
        home.join(".zshrc"),
        format!("printf ran > '{}'\n", trap_zshrc_marker.display()),
    )
    .unwrap();

    let non_exec_path = join_paths(&[&non_exec_dir, &dir_named_oneiron, Path::new("/usr/bin")]);
    let no_warn = run_init(
        Some(home.as_os_str()),
        None,
        Some(non_exec_path.as_os_str()),
        &cwd,
        &["--no-shell-changes"],
    );
    assert!(no_warn.status.success());
    assert_eq!(stderr_str(&no_warn), "");

    let path_with_trap = join_paths(&[
        &non_exec_dir,
        &dir_named_oneiron,
        &trap_bin,
        Path::new("/usr/bin"),
    ]);
    let uncreated = home.join("never-created-engine");
    let out = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_with_trap.as_os_str()),
        &cwd,
        &["--to", uncreated.to_str().unwrap()],
    );
    assert!(out.status.success(), "init failed: {}", stderr_str(&out));
    assert_single_warning(&stderr_str(&out), &trap_exe);
    assert!(!uncreated.exists(), "engine home must not be created");
    assert!(
        !uncreated.join("bin").exists(),
        "bin dir must not be created"
    );
    assert!(
        !trap_bin_marker.exists(),
        "PATH oneiron must never be invoked"
    );
    assert!(
        !trap_zshrc_marker.exists(),
        ".zshrc commands must never run during edit"
    );
}

#[test]
fn rejects_bad_syntax_and_invalid_home() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let home_file = root.path().join("not-a-dir");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(&home_file, b"file").unwrap();

    let bad_args: &[&[&str]] = &[
        &["--unknown"],
        &["extra"],
        &["--to"],
        &["--to", "--no-shell-changes"],
        &["--to", "/tmp/a", "--to", "/tmp/b"],
        &["--no-shell-changes", "--no-shell-changes"],
    ];
    for args in bad_args {
        let out = run_init(
            Some(home.as_os_str()),
            None,
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            args,
        );
        assert_eq!(out.status.code(), Some(2), "expected exit 2 for {args:?}");
        assert!(
            stdout_str(&out).is_empty(),
            "expected empty stdout for {args:?}"
        );
        assert!(
            stderr_str(&out).contains("usage:"),
            "expected usage on stderr for {args:?}: {}",
            stderr_str(&out)
        );
    }
    assert!(!home.join(".zshrc").exists());

    let missing = root.path().join("missing-home");
    let trav = format!("{}/../home", home.display());
    let bad_homes: &[Option<OsString>] = &[
        None,
        Some(OsString::from("")),
        Some(OsString::from("relative/home")),
        Some(missing.into_os_string()),
        Some(home_file.into_os_string()),
        Some(OsString::from(trav)),
    ];
    for bad_home in bad_homes {
        let out = run_init(
            bad_home.as_deref(),
            None,
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit 1 for HOME={bad_home:?}"
        );
        assert!(stdout_str(&out).is_empty());
        assert!(!stderr_str(&out).trim().is_empty());
    }
}

#[test]
fn refuses_outside_paths_symlinks_wrong_types_and_conflicts() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let sibling = root.path().join("home-other");
    let outside = root.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&sibling).unwrap();
    fs::create_dir_all(&outside).unwrap();

    let outside_zshrc = outside.join(".zshrc");
    let outside_target = outside.join("target-file");
    let outside_dangling = outside.join("dangling-target");
    let outside_marker = b"outside-marker-untouched\n";
    fs::write(&outside_zshrc, outside_marker).unwrap();
    fs::write(&outside_target, outside_marker).unwrap();

    let home_zshrc = home.join(".zshrc");
    let orig_home_zshrc = b"export ORIGINAL_HOME=1\n";
    fs::write(&home_zshrc, orig_home_zshrc).unwrap();

    let escape_link = home.join("escape-link");
    symlink(&outside, &escape_link).unwrap();
    let dangling_link = home.join("dangling-link");
    symlink(&outside_dangling, &dangling_link).unwrap();

    let inst_bad_bin = home.join("inst-bad-bin");
    fs::create_dir_all(&inst_bad_bin).unwrap();
    symlink(&outside, inst_bad_bin.join("bin")).unwrap();

    let regular_file = home.join("regular-file");
    fs::write(&regular_file, b"not a dir").unwrap();
    let inst_file_bin = home.join("inst-file-bin");
    fs::create_dir_all(&inst_file_bin).unwrap();
    fs::write(inst_file_bin.join("bin"), b"not a dir").unwrap();

    let bad_targets = vec![
        String::new(),
        "relative/engine".to_string(),
        outside.join("engine").to_str().unwrap().to_string(),
        sibling.join("engine").to_str().unwrap().to_string(),
        format!("{}/../outside/engine", home.display()),
        format!("{}/sub/../.oneiron", home.display()),
        escape_link.to_str().unwrap().to_string(),
        escape_link.join("sub").to_str().unwrap().to_string(),
        dangling_link.to_str().unwrap().to_string(),
        dangling_link.join("sub").to_str().unwrap().to_string(),
        inst_bad_bin.to_str().unwrap().to_string(),
        format!("{}/has:colon", home.display()),
        format!("{}/has\nnewline", home.display()),
        format!("{}/has\rcarriage", home.display()),
        regular_file.to_str().unwrap().to_string(),
        inst_file_bin.to_str().unwrap().to_string(),
    ];

    for bad_to in &bad_targets {
        for preview in [false, true] {
            let args: Vec<&str> = if preview {
                vec!["--to", bad_to, "--no-shell-changes"]
            } else {
                vec!["--to", bad_to]
            };
            let out = run_init(
                Some(home.as_os_str()),
                None,
                Some(OsStr::new(SYSTEM_PATH)),
                &cwd,
                &args,
            );
            assert_eq!(
                out.status.code(),
                Some(1),
                "expected exit 1 for --to {bad_to:?} (preview={preview})"
            );
            assert!(stdout_str(&out).is_empty());
            assert!(!stderr_str(&out).trim().is_empty());
        }
    }

    // Invalid / outside ZDOTDIR cases.
    let bad_zdotdirs = vec![
        OsString::from("relative/zdot"),
        outside.as_os_str().to_os_string(),
        sibling.as_os_str().to_os_string(),
        OsString::from(format!("{}/../outside", home.display())),
        escape_link.as_os_str().to_os_string(),
        home.join("missing-zdot").into_os_string(),
        regular_file.as_os_str().to_os_string(),
    ];
    for bad_zdot in &bad_zdotdirs {
        for preview in [false, true] {
            let args: &[&str] = if preview {
                &["--no-shell-changes"]
            } else {
                &[]
            };
            let out = run_init(
                Some(home.as_os_str()),
                Some(bad_zdot.as_os_str()),
                Some(OsStr::new(SYSTEM_PATH)),
                &cwd,
                args,
            );
            assert_eq!(
                out.status.code(),
                Some(1),
                "expected exit 1 for ZDOTDIR={bad_zdot:?} (preview={preview})"
            );
            assert!(stdout_str(&out).is_empty());
            assert!(!stderr_str(&out).trim().is_empty());
        }
    }

    // Unusable read-only parent ZDOTDIR.
    let ro_zdot = home.join("ro-zdot");
    fs::create_dir_all(&ro_zdot).unwrap();
    fs::set_permissions(&ro_zdot, fs::Permissions::from_mode(0o555)).unwrap();
    let _restore_ro = RestoreMode {
        path: ro_zdot.clone(),
        mode: 0o755,
    };
    let ro_out = run_init(
        Some(home.as_os_str()),
        Some(ro_zdot.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(ro_out.status.code(), Some(1));
    assert!(stdout_str(&ro_out).is_empty());
    assert!(!stderr_str(&ro_out).trim().is_empty());
    assert!(!ro_zdot.join(".zshrc").exists());

    // Symlink startup target (outside, inside, dangling) and directory target.
    let sym_outside_dir = home.join("sym-outside");
    fs::create_dir_all(&sym_outside_dir).unwrap();
    symlink(&outside_target, sym_outside_dir.join(".zshrc")).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_outside_dir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_str(&out).is_empty());
    assert!(
        fs::symlink_metadata(sym_outside_dir.join(".zshrc"))
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let sym_inside_dir = home.join("sym-inside");
    fs::create_dir_all(&sym_inside_dir).unwrap();
    let inside_target = home.join("inside-target");
    let inside_marker = b"inside-target-untouched\n";
    fs::write(&inside_target, inside_marker).unwrap();
    symlink(&inside_target, sym_inside_dir.join(".zshrc")).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_inside_dir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(fs::read(&inside_target).unwrap(), inside_marker);

    let sym_dangling_dir = home.join("sym-dangling");
    fs::create_dir_all(&sym_dangling_dir).unwrap();
    symlink(&outside_dangling, sym_dangling_dir.join(".zshrc")).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_dangling_dir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!outside_dangling.exists());

    let dir_target_zdot = home.join("dir-target");
    fs::create_dir_all(dir_target_zdot.join(".zshrc")).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(dir_target_zdot.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(dir_target_zdot.join(".zshrc").is_dir());

    // Conflicting multiple managed lines must refuse and keep bytes and mode unchanged.
    let conflict_dir = home.join("conflict-zdot");
    fs::create_dir_all(&conflict_dir).unwrap();
    let conflict_zshrc = conflict_dir.join(".zshrc");
    let conflict_bytes = concat!(
        "export A=1\n",
        "export PATH=\"/one:$PATH\" # oneiron PATH\n",
        "export PATH=\"/two:$PATH\" # oneiron PATH\n",
    )
    .as_bytes();
    fs::write(&conflict_zshrc, conflict_bytes).unwrap();
    fs::set_permissions(&conflict_zshrc, fs::Permissions::from_mode(0o640)).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(conflict_dir.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_str(&out).is_empty());
    assert!(!stderr_str(&out).trim().is_empty());
    assert_eq!(fs::read(&conflict_zshrc).unwrap(), conflict_bytes);
    assert_eq!(
        fs::metadata(&conflict_zshrc).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(dir_entries(&conflict_dir), vec![OsString::from(".zshrc")]);

    // Original files and outside markers remain completely identical.
    assert_eq!(fs::read(&home_zshrc).unwrap(), orig_home_zshrc);
    assert_eq!(fs::read(&outside_zshrc).unwrap(), outside_marker);
    assert_eq!(fs::read(&outside_target).unwrap(), outside_marker);
    assert!(!outside_dangling.exists());
}

#[test]
fn shell_metacharacters_in_paths_act_strictly_as_data() {
    let zsh = find_zsh();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("meta home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();

    let tricky_name = "ab #c $(touch x) `touch y`";
    let engine = home.join(tricky_name);
    let bin = engine.join("bin");
    let exe = stage_oneiron(&bin, "meta-ok");

    // Pre-seed .zshrc with strict zsh options including RC_QUOTES, KSH_ARRAYS, NO_UNSET.
    let zshrc = home.join(".zshrc");
    fs::write(
        &zshrc,
        "setopt RC_QUOTES KSH_ARRAYS NO_UNSET ERREXIT EXTENDED_GLOB GLOB_SUBST SH_WORD_SPLIT
",
    )
    .unwrap();

    let out = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap()],
    );
    assert!(out.status.success(), "init failed: {}", stderr_str(&out));

    // Re-running with # inside the path must still detect the managed line (idempotent).
    let bytes_after_first = fs::read(&zshrc).unwrap();
    let repeat = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap()],
    );
    assert!(
        repeat.status.success(),
        "repeat failed: {}",
        stderr_str(&repeat)
    );
    assert_eq!(fs::read(&zshrc).unwrap(), bytes_after_first);

    let check = run_zsh(
        &zsh,
        &home,
        None,
        OsStr::new(SYSTEM_PATH),
        &cwd,
        "print -r -- \"$(command -v oneiron)\"; oneiron",
    );
    assert!(check.status.success(), "zsh failed: {}", stderr_str(&check));
    let lines: Vec<&str> = std::str::from_utf8(&check.stdout)
        .unwrap()
        .lines()
        .collect();
    assert_eq!(lines[0], exe.to_str().unwrap());
    assert_eq!(lines[1], "meta-ok");
    assert!(!cwd.join("x").exists(), "command substitution ran");
    assert!(!cwd.join("y").exists(), "backtick substitution ran");
}
