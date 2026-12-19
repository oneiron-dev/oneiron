//! Integration tests for `<program> host init fish`.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

fn find_fish() -> PathBuf {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path_var| std::env::split_paths(&path_var).collect::<Vec<_>>())
        .map(|dir| dir.join("fish"))
        .collect();
    for fixed in [
        "/usr/bin/fish",
        "/bin/fish",
        "/opt/homebrew/bin/fish",
        "/usr/local/bin/fish",
    ] {
        candidates.push(PathBuf::from(fixed));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.is_absolute() && is_exec(candidate))
        .expect("required shell fish is not available; cannot run fish integration checks")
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
    xdg_config: Option<&OsStr>,
    path_env: Option<&OsStr>,
    cwd: &Path,
    args: &[&str],
) -> Output {
    let mut cmd = Command::new(NODE);
    cmd.env_clear()
        .stdin(Stdio::null())
        .current_dir(cwd)
        .args(["host", "init", "fish"])
        .args(args);
    if let Some(home) = home {
        cmd.env("HOME", home);
    }
    if let Some(xdg_config) = xdg_config {
        cmd.env("XDG_CONFIG_HOME", xdg_config);
    }
    if let Some(path_env) = path_env {
        cmd.env("PATH", path_env);
    }
    cmd.output().unwrap()
}

fn run_fish(
    fish: &Path,
    home: &Path,
    xdg_config: Option<&OsStr>,
    xdg_data: &Path,
    path_env: &OsStr,
    cwd: &Path,
    script: &str,
) -> Output {
    let mut cmd = Command::new(fish);
    cmd.env_clear()
        .stdin(Stdio::null())
        .current_dir(cwd)
        .env("HOME", home)
        .env("XDG_DATA_HOME", xdg_data)
        .env("XDG_CACHE_HOME", xdg_data.join("cache"))
        .env("XDG_STATE_HOME", xdg_data.join("state"))
        .env("PATH", path_env)
        .args(["-c", script]);
    if let Some(xdg_config) = xdg_config {
        cmd.env("XDG_CONFIG_HOME", xdg_config);
    }
    cmd.output().unwrap()
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stdout_lines(output: &Output) -> Vec<&str> {
    std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .collect()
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
fn fish_resolution_preview_warning_idempotence_and_retarget() {
    let fish = find_fish();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("work");
    let home = root.path().join("my home's \"dir\" $HOME");
    let data = root.path().join("xdg-data");
    let decoy_bin = root.path().join("decoy bin");
    let extra_a = root.path().join("extra a");
    let extra_b = root.path().join("extra b");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&data).unwrap();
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

    let fish_dir = home.join(".config").join("fish");
    let conf_d = fish_dir.join("conf.d");
    fs::create_dir_all(&conf_d).unwrap();

    let config_fish = fish_dir.join("config.fish");
    let config_fish_bytes = b"set -gx CONFIG_FISH_RAN yes\n";
    fs::write(&config_fish, config_fish_bytes).unwrap();

    let sibling_snippet = conf_d.join("00-sibling.fish");
    let sibling_bytes = b"set -gx SIBLING_SNIPPET_RAN yes\n";
    fs::write(&sibling_snippet, sibling_bytes).unwrap();

    let zshrc = home.join(".zshrc");
    let zshrc_bytes = b"# untouched zsh file\n";
    fs::write(&zshrc, zshrc_bytes).unwrap();

    let incoming_path = join_paths(&[
        &decoy_bin,
        &extra_a,
        &bin_a,
        &extra_b,
        &bin_a,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);

    // Preview before any managed file exists: warns on decoy, writes nothing.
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
    let managed_file = conf_d.join("oneiron.fish");
    assert!(!managed_file.exists());
    assert_eq!(
        dir_entries(&conf_d),
        vec![OsString::from("00-sibling.fish")]
    );
    let preview_text = stdout_str(&preview);
    assert!(
        preview_text.starts_with("# oneiron PATH\n"),
        "{preview_text:?}"
    );
    assert!(preview_text.ends_with('\n'), "{preview_text:?}");

    // Sourcing preview snippet twice in one clean fish yields the same PATH as once.
    let snip_file = root.path().join("preview.fish");
    fs::write(&snip_file, &preview.stdout).unwrap();
    let snip_check = run_fish(
        &fish,
        &home,
        None,
        &data,
        incoming_path.as_os_str(),
        &cwd,
        &format!(
            concat!(
                "source '{}' && set p1 \"$PATH\" && source '{}' && ",
                "test \"$p1\" = \"$PATH\" && ",
                "printf '%s\\n' (command -s oneiron) && ",
                "oneiron && printf '%s\\n' (string join : -- $PATH)",
            ),
            snip_file.to_str().unwrap(),
            snip_file.to_str().unwrap()
        ),
    );
    assert!(
        snip_check.status.success(),
        "fish preview failed: {}",
        stderr_str(&snip_check)
    );
    let snip_lines: Vec<&str> = stdout_lines(&snip_check);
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

    // Ordinary install into default $HOME/.config/fish/conf.d/oneiron.fish.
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
    assert_eq!(
        stdout_str(&install),
        format!("{}\n", managed_file.display())
    );
    assert_eq!(fs::read(&managed_file).unwrap(), preview.stdout);
    assert!(!fish_dir.join("fish_variables").exists());

    // Fresh fish startup loads oneiron.fish, sibling snippet, and config.fish normally.
    let fresh_a = run_fish(
        &fish,
        &home,
        None,
        &data,
        incoming_path.as_os_str(),
        &cwd,
        concat!(
            "printf '%s\\n' (command -s oneiron); ",
            "oneiron; ",
            "printf '%s\\n' (string join : -- $PATH); ",
            "printf '%s %s\\n' \"$SIBLING_SNIPPET_RAN\" \"$CONFIG_FISH_RAN\"",
        ),
    );
    assert!(
        fresh_a.status.success(),
        "fresh fish failed: {}",
        stderr_str(&fresh_a)
    );
    let fresh_a_lines: Vec<&str> = stdout_lines(&fresh_a);
    assert_eq!(fresh_a_lines[0], exe_a.to_str().unwrap());
    assert_eq!(fresh_a_lines[1], "oneiron-alpha");
    assert_eq!(fresh_a_lines[2], expected_path_a.to_str().unwrap());
    assert_eq!(fresh_a_lines[3], "yes yes");
    assert!(!fish_dir.join("fish_variables").exists());

    // Second identical init is a byte/mode/inode no-op; no warning when target is first.
    fs::set_permissions(&managed_file, fs::Permissions::from_mode(0o640)).unwrap();
    let meta_before = fs::metadata(&managed_file).unwrap();
    let id_before = (meta_before.dev(), meta_before.ino());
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
    assert_eq!(stderr_str(&repeat), "");
    assert_eq!(stdout_str(&repeat), format!("{}\n", managed_file.display()));
    let meta_after = fs::metadata(&managed_file).unwrap();
    assert_eq!((meta_after.dev(), meta_after.ino()), id_before);
    assert_eq!(meta_after.permissions().mode() & 0o777, 0o640);
    assert_eq!(fs::read(&managed_file).unwrap(), preview.stdout);

    // Preview retarget with reversed flag order when previous program is first on PATH.
    let preview_b_rev = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_target_first.as_os_str()),
        &cwd,
        &["--no-shell-changes", "--to", engine_b.to_str().unwrap()],
    );
    assert!(
        preview_b_rev.status.success(),
        "preview B failed: {}",
        stderr_str(&preview_b_rev)
    );
    assert_single_warning(&stderr_str(&preview_b_rev), &exe_a);
    let preview_b_fwd = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_target_first.as_os_str()),
        &cwd,
        &["--to", engine_b.to_str().unwrap(), "--no-shell-changes"],
    );
    assert!(preview_b_fwd.status.success());
    assert_eq!(preview_b_rev.stdout, preview_b_fwd.stdout);
    assert_eq!(fs::read(&managed_file).unwrap(), preview.stdout);

    // Ordinary retarget replaces managed file (not appending) and preserves mode 0o640.
    let retarget = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_target_first.as_os_str()),
        &cwd,
        &["--to", engine_b.to_str().unwrap()],
    );
    assert!(
        retarget.status.success(),
        "retarget failed: {}",
        stderr_str(&retarget)
    );
    assert_single_warning(&stderr_str(&retarget), &exe_a);
    assert_eq!(
        stdout_str(&retarget),
        format!("{}\n", managed_file.display())
    );
    assert_eq!(fs::read(&managed_file).unwrap(), preview_b_rev.stdout);
    assert_eq!(
        fs::metadata(&managed_file).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(
        stdout_str(&preview_b_rev).matches("# oneiron PATH").count(),
        1
    );

    // Fresh fish resolves and executes beta even when alpha was first and beta duplicated later.
    let path_alpha_first = join_paths(&[
        &bin_a,
        &decoy_bin,
        &bin_b,
        &extra_a,
        &bin_b,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);
    let fresh_b = run_fish(
        &fish,
        &home,
        None,
        &data,
        path_alpha_first.as_os_str(),
        &cwd,
        "printf '%s\\n' (command -s oneiron); oneiron; printf '%s\\n' (string join : -- $PATH)",
    );
    assert!(
        fresh_b.status.success(),
        "fresh fish B failed: {}",
        stderr_str(&fresh_b)
    );
    let fresh_b_lines: Vec<&str> = stdout_lines(&fresh_b);
    assert_eq!(fresh_b_lines[0], exe_b.to_str().unwrap());
    assert_eq!(fresh_b_lines[1], "oneiron-beta");
    let expected_path_b = join_paths(&[
        &bin_b,
        &bin_a,
        &decoy_bin,
        &extra_a,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);
    assert_eq!(fresh_b_lines[2], expected_path_b.to_str().unwrap());

    // Unrelated files, sibling snippet, config.fish, zsh file, and decoy remain identical.
    assert_eq!(fs::read(&config_fish).unwrap(), config_fish_bytes);
    assert_eq!(fs::read(&sibling_snippet).unwrap(), sibling_bytes);
    assert_eq!(fs::read(&zshrc).unwrap(), zshrc_bytes);
    assert_eq!(fs::read(&decoy_exe).unwrap(), decoy_bytes);
    assert_eq!(
        fs::metadata(&decoy_exe).unwrap().permissions().mode() & 0o777,
        decoy_mode
    );
    assert_eq!(
        dir_entries(&conf_d),
        vec![
            OsString::from("00-sibling.fish"),
            OsString::from("oneiron.fish"),
        ]
    );
}

#[test]
fn explicit_xdg_absent_fish_absent_conf_d_and_empty_xdg() {
    let fish = find_fish();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("user home");
    let data = root.path().join("xdg-data");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&data).unwrap();

    let engine = home.join("custom 'oneiron'");
    let bin = engine.join("bin");
    let exe = stage_oneiron(&bin, "xdg-target");

    // 1. Absent .config / fish directory: ordinary mode is a successful no-op, preview prints.
    let noop_no_cfg = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap()],
    );
    assert!(
        noop_no_cfg.status.success(),
        "noop failed: {}",
        stderr_str(&noop_no_cfg)
    );
    assert_eq!(stdout_str(&noop_no_cfg), "");
    assert_eq!(stderr_str(&noop_no_cfg), "");
    assert!(!home.join(".config").exists());

    let prev_no_cfg = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap(), "--no-shell-changes"],
    );
    assert!(prev_no_cfg.status.success());
    assert!(stdout_str(&prev_no_cfg).starts_with("# oneiron PATH\n"));
    assert!(!home.join(".config").exists());

    // .config exists without fish: still a successful no-op, no fish dir created.
    fs::create_dir_all(home.join(".config")).unwrap();
    let noop_no_fish = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert!(noop_no_fish.status.success());
    assert_eq!(stdout_str(&noop_no_fish), "");
    assert!(!home.join(".config").join("fish").exists());

    // Explicit in-home XDG_CONFIG_HOME without fish (and nonexistent XDG_CONFIG_HOME): no-op.
    let absent_xdg = home.join("absent xdg");
    let noop_absent_xdg = run_init(
        Some(home.as_os_str()),
        Some(absent_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert!(noop_absent_xdg.status.success());
    assert_eq!(stdout_str(&noop_absent_xdg), "");
    assert!(!absent_xdg.exists());

    // 2. Explicit in-home XDG_CONFIG_HOME with fish/ present and conf.d/ absent.
    let xdg = home.join("xdg 'cfg' dir");
    let xdg_fish = xdg.join("fish");
    fs::create_dir_all(&xdg_fish).unwrap();
    let xdg_cfg_fish = xdg_fish.join("config.fish");
    let xdg_cfg_bytes = b"set -gx EXPLICIT_CFG_RAN 1\n";
    fs::write(&xdg_cfg_fish, xdg_cfg_bytes).unwrap();

    // Also create default $HOME/.config/fish to verify explicit XDG leaves default untouched.
    let default_fish = home.join(".config").join("fish");
    fs::create_dir_all(&default_fish).unwrap();

    // Preview does not create conf.d.
    let xdg_prev = run_init(
        Some(home.as_os_str()),
        Some(xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap(), "--no-shell-changes"],
    );
    assert!(xdg_prev.status.success());
    assert!(!xdg_fish.join("conf.d").exists());

    // Ordinary mode creates conf.d and writes oneiron.fish.
    let xdg_install = run_init(
        Some(home.as_os_str()),
        Some(xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap()],
    );
    assert!(
        xdg_install.status.success(),
        "xdg install failed: {}",
        stderr_str(&xdg_install)
    );
    let xdg_managed = xdg_fish.join("conf.d").join("oneiron.fish");
    assert_eq!(
        stdout_str(&xdg_install),
        format!("{}\n", xdg_managed.display())
    );
    assert_eq!(fs::read(&xdg_managed).unwrap(), xdg_prev.stdout);
    assert!(!default_fish.join("conf.d").exists());
    assert_eq!(fs::read(&xdg_cfg_fish).unwrap(), xdg_cfg_bytes);

    // Real fish with explicit XDG_CONFIG_HOME loads it and repeated sourcing is idempotent.
    let xdg_check = run_fish(
        &fish,
        &home,
        Some(xdg.as_os_str()),
        &data,
        OsStr::new(SYSTEM_PATH),
        &cwd,
        &format!(
            concat!(
                "set p1 \"$PATH\"; ",
                "source '{}' && ",
                "test \"$p1\" = \"$PATH\" && ",
                "printf '%s\\n' (command -s oneiron); ",
                "oneiron; ",
                "printf '%s\\n' \"$EXPLICIT_CFG_RAN\"",
            ),
            xdg_managed.to_str().unwrap().replace('\'', "\\'")
        ),
    );
    assert!(
        xdg_check.status.success(),
        "fish xdg check failed: {}",
        stderr_str(&xdg_check)
    );
    let lines: Vec<&str> = stdout_lines(&xdg_check);
    assert_eq!(lines[0], exe.to_str().unwrap());
    assert_eq!(lines[1], "xdg-target");
    assert_eq!(lines[2], "1");

    // 3. Empty XDG_CONFIG_HOME falls back to $HOME/.config.
    let default_bin = home.join(".oneiron").join("bin");
    let default_exe = stage_oneiron(&default_bin, "default-empty-xdg");
    let empty_xdg_install = run_init(
        Some(home.as_os_str()),
        Some(OsStr::new("")),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert!(empty_xdg_install.status.success());
    let default_managed = default_fish.join("conf.d").join("oneiron.fish");
    assert_eq!(
        stdout_str(&empty_xdg_install),
        format!("{}\n", default_managed.display())
    );
    let empty_xdg_fish = run_fish(
        &fish,
        &home,
        Some(OsStr::new("")),
        &data,
        OsStr::new(SYSTEM_PATH),
        &cwd,
        "printf '%s\\n' (command -s oneiron); oneiron",
    );
    assert!(
        empty_xdg_fish.status.success(),
        "fish empty xdg failed: {}",
        stderr_str(&empty_xdg_fish)
    );
    let empty_lines: Vec<&str> = stdout_lines(&empty_xdg_fish);
    assert_eq!(empty_lines[0], default_exe.to_str().unwrap());
    assert_eq!(empty_lines[1], "default-empty-xdg");
}

#[test]
fn never_creates_engine_home_or_bin_or_executes_commands() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let non_exec_dir = root.path().join("non-exec");
    let dir_named_oneiron = root.path().join("dir-cmd");
    let trap_bin = root.path().join("trap-bin");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(home.join(".config").join("fish").join("conf.d")).unwrap();
    fs::create_dir_all(&non_exec_dir).unwrap();
    fs::create_dir_all(dir_named_oneiron.join("oneiron")).unwrap();

    // Non-executable file named oneiron must be ignored.
    let non_exec_file = non_exec_dir.join("oneiron");
    fs::write(&non_exec_file, "#!/bin/sh\necho nope\n").unwrap();
    fs::set_permissions(&non_exec_file, fs::Permissions::from_mode(0o644)).unwrap();

    // Trap executable on PATH that writes a marker if invoked.
    let trap_bin_marker = root.path().join("trap-bin-ran");
    let trap_exe = trap_bin.join("oneiron");
    write_exec(
        &trap_exe,
        &format!("#!/bin/sh\nprintf ran > '{}'\n", trap_bin_marker.display()),
    );

    // Trap commands inside config.fish and a sibling snippet.
    let trap_fish_marker = root.path().join("trap-fish-ran");
    fs::write(
        home.join(".config").join("fish").join("config.fish"),
        format!("printf ran > '{}'\n", trap_fish_marker.display()),
    )
    .unwrap();
    fs::write(
        home.join(".config")
            .join("fish")
            .join("conf.d")
            .join("00-trap.fish"),
        format!("printf ran > '{}'\n", trap_fish_marker.display()),
    )
    .unwrap();

    // Non-exec file and directory named oneiron produce no warning.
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
    assert!(!home.join(".oneiron").exists());

    // Ordinary init with nonexistent engine home succeeds without creating engine home or bin.
    let path_with_trap = join_paths(&[
        &non_exec_dir,
        &dir_named_oneiron,
        &trap_bin,
        Path::new("/usr/bin"),
    ]);
    let uncreated = home.join("never-created-engine");
    let prev = run_init(
        Some(home.as_os_str()),
        None,
        Some(path_with_trap.as_os_str()),
        &cwd,
        &["--to", uncreated.to_str().unwrap(), "--no-shell-changes"],
    );
    assert!(
        prev.status.success(),
        "preview failed: {}",
        stderr_str(&prev)
    );
    assert_single_warning(&stderr_str(&prev), &trap_exe);
    assert!(!uncreated.exists());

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
    assert!(!home.join(".oneiron").exists());
    assert!(
        !trap_bin_marker.exists(),
        "PATH oneiron must not be invoked"
    );
    assert!(
        !trap_fish_marker.exists(),
        "fish startup commands must not run during edit"
    );
}

#[test]
fn rejects_bad_syntax_and_invalid_home() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let home_file = root.path().join("not-a-dir");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(home.join(".config").join("fish").join("conf.d")).unwrap();
    fs::write(&home_file, b"file").unwrap();

    let bad_args: &[&[&str]] = &[
        &["--unknown"],
        &["extra"],
        &["--to"],
        &["--to", "--no-shell-changes"],
        &["--to", "/tmp/a", "--to", "/tmp/b"],
        &["--no-shell-changes", "--no-shell-changes"],
        &["--to", "/tmp/a", "extra"],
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
        assert!(stdout_str(&out).is_empty());
        assert!(
            stderr_str(&out).contains("usage:"),
            "expected usage on stderr for {args:?}: {}",
            stderr_str(&out)
        );
    }
    assert!(
        !home
            .join(".config")
            .join("fish")
            .join("conf.d")
            .join("oneiron.fish")
            .exists()
    );

    let missing = root.path().join("missing-home");
    let trav = format!("{}/../home", home.display());
    let newline_home = format!("{}\nextra", home.display());
    let bad_homes: &[Option<OsString>] = &[
        None,
        Some(OsString::from("")),
        Some(OsString::from("relative/home")),
        Some(missing.into_os_string()),
        Some(home_file.into_os_string()),
        Some(OsString::from(trav)),
        Some(OsString::from(newline_home)),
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
fn refuses_outside_paths_symlinks_wrong_types_and_unmarked_files() {
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("home");
    let sibling = root.path().join("home-other");
    let outside = root.path().join("outside");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(home.join(".config").join("fish").join("conf.d")).unwrap();
    fs::create_dir_all(sibling.join("fish").join("conf.d")).unwrap();
    fs::create_dir_all(outside.join("fish").join("conf.d")).unwrap();

    let outside_oneiron = outside.join("fish").join("conf.d").join("oneiron.fish");
    let outside_target = outside.join("target-file");
    let outside_dangling = outside.join("dangling-target");
    let outside_marker = b"outside-marker-untouched\n";
    fs::write(&outside_oneiron, outside_marker).unwrap();
    fs::write(&outside_target, outside_marker).unwrap();

    let home_conf_d = home.join(".config").join("fish").join("conf.d");
    let home_managed = home_conf_d.join("oneiron.fish");
    let orig_home_managed = b"# oneiron PATH\nset -gx PATH /orig $PATH\n";
    fs::write(&home_managed, orig_home_managed).unwrap();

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

    // Invalid / outside --to cases (both ordinary and preview).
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

    // Invalid / outside XDG_CONFIG_HOME cases (both ordinary and preview).
    let bad_xdgs = vec![
        outside.as_os_str().to_os_string(),
        sibling.as_os_str().to_os_string(),
        OsString::from(format!("{}/../outside", home.display())),
        OsString::from(format!("{}/sub/../cfg", home.display())),
        escape_link.as_os_str().to_os_string(),
        escape_link.join("sub").into_os_string(),
        dangling_link.as_os_str().to_os_string(),
        regular_file.as_os_str().to_os_string(),
        OsString::from(format!("{}/has\nnewline", home.display())),
    ];
    for bad_xdg in &bad_xdgs {
        for preview in [false, true] {
            let args: &[&str] = if preview {
                &["--no-shell-changes"]
            } else {
                &[]
            };
            let out = run_init(
                Some(home.as_os_str()),
                Some(bad_xdg.as_os_str()),
                Some(OsStr::new(SYSTEM_PATH)),
                &cwd,
                args,
            );
            assert_eq!(
                out.status.code(),
                Some(1),
                "expected exit 1 for XDG_CONFIG_HOME={bad_xdg:?} (preview={preview})"
            );
            assert!(stdout_str(&out).is_empty());
            assert!(!stderr_str(&out).trim().is_empty());
        }
    }

    // Escaping symlink or non-dir at fish/ or conf.d/.
    let fish_escape_xdg = home.join("xdg-fish-escape");
    fs::create_dir_all(&fish_escape_xdg).unwrap();
    symlink(outside.join("fish"), fish_escape_xdg.join("fish")).unwrap();

    let fish_file_xdg = home.join("xdg-fish-file");
    fs::create_dir_all(&fish_file_xdg).unwrap();
    fs::write(fish_file_xdg.join("fish"), b"not a dir").unwrap();

    let confd_escape_xdg = home.join("xdg-confd-escape");
    fs::create_dir_all(confd_escape_xdg.join("fish")).unwrap();
    symlink(
        outside.join("fish").join("conf.d"),
        confd_escape_xdg.join("fish").join("conf.d"),
    )
    .unwrap();

    let confd_file_xdg = home.join("xdg-confd-file");
    fs::create_dir_all(confd_file_xdg.join("fish")).unwrap();
    fs::write(confd_file_xdg.join("fish").join("conf.d"), b"not a dir").unwrap();

    for bad_tree in [
        &fish_escape_xdg,
        &fish_file_xdg,
        &confd_escape_xdg,
        &confd_file_xdg,
    ] {
        let out = run_init(
            Some(home.as_os_str()),
            Some(bad_tree.as_os_str()),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit 1 for bad fish tree {}",
            bad_tree.display()
        );
        assert!(stdout_str(&out).is_empty());
        assert!(!stderr_str(&out).trim().is_empty());
    }

    // Unusable read-only fish/ (when conf.d is missing) and read-only conf.d/.
    let ro_fish_xdg = home.join("ro-fish-xdg");
    let ro_fish = ro_fish_xdg.join("fish");
    fs::create_dir_all(&ro_fish).unwrap();
    fs::set_permissions(&ro_fish, fs::Permissions::from_mode(0o555)).unwrap();
    let _restore_ro_fish = RestoreMode {
        path: ro_fish.clone(),
        mode: 0o755,
    };
    let ro_fish_out = run_init(
        Some(home.as_os_str()),
        Some(ro_fish_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(ro_fish_out.status.code(), Some(1));
    assert!(stdout_str(&ro_fish_out).is_empty());
    assert!(!ro_fish.join("conf.d").exists());

    let ro_confd_xdg = home.join("ro-confd-xdg");
    let ro_confd = ro_confd_xdg.join("fish").join("conf.d");
    fs::create_dir_all(&ro_confd).unwrap();
    fs::set_permissions(&ro_confd, fs::Permissions::from_mode(0o555)).unwrap();
    let _restore_ro_confd = RestoreMode {
        path: ro_confd.clone(),
        mode: 0o755,
    };
    let ro_confd_out = run_init(
        Some(home.as_os_str()),
        Some(ro_confd_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(ro_confd_out.status.code(), Some(1));
    assert!(stdout_str(&ro_confd_out).is_empty());
    assert!(!ro_confd.join("oneiron.fish").exists());

    // Symlink startup target (outside, inside, dangling) and directory target.
    let sym_out_xdg = home.join("sym-outside-xdg");
    let sym_out_file = sym_out_xdg.join("fish").join("conf.d").join("oneiron.fish");
    fs::create_dir_all(sym_out_file.parent().unwrap()).unwrap();
    symlink(&outside_target, &sym_out_file).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_out_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(stdout_str(&out).is_empty());
    assert!(
        fs::symlink_metadata(&sym_out_file)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let sym_in_xdg = home.join("sym-inside-xdg");
    let sym_in_file = sym_in_xdg.join("fish").join("conf.d").join("oneiron.fish");
    fs::create_dir_all(sym_in_file.parent().unwrap()).unwrap();
    let inside_target = home.join("inside-target");
    let inside_marker = b"inside-target-untouched\n";
    fs::write(&inside_target, inside_marker).unwrap();
    symlink(&inside_target, &sym_in_file).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_in_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(fs::read(&inside_target).unwrap(), inside_marker);

    let sym_dang_xdg = home.join("sym-dangling-xdg");
    let sym_dang_file = sym_dang_xdg
        .join("fish")
        .join("conf.d")
        .join("oneiron.fish");
    fs::create_dir_all(sym_dang_file.parent().unwrap()).unwrap();
    symlink(&outside_dangling, &sym_dang_file).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(sym_dang_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!outside_dangling.exists());

    let dir_target_xdg = home.join("dir-target-xdg");
    let dir_target_file = dir_target_xdg
        .join("fish")
        .join("conf.d")
        .join("oneiron.fish");
    fs::create_dir_all(&dir_target_file).unwrap();
    let out = run_init(
        Some(home.as_os_str()),
        Some(dir_target_xdg.as_os_str()),
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &[],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(dir_target_file.is_dir());

    // Unmarked existing oneiron.fish files must be refused with bytes and mode preserved.
    let unmarked_cases: &[(&str, &[u8])] = &[
        ("user-script", b"set -gx USER_OWNED 1\n"),
        ("empty", b""),
        ("line-two-marker", b"# comment\n# oneiron PATH\n"),
        ("trailing-space", b"# oneiron PATH \nset -gx A 1\n"),
        ("leading-space", b" # oneiron PATH\nset -gx A 1\n"),
        ("extra-suffix", b"# oneiron PATH helper\nset -gx A 1\n"),
        ("wrong-case", b"# oneiron path\nset -gx A 1\n"),
    ];
    for (name, bytes) in unmarked_cases {
        let xdg = home.join(format!("unmarked-{name}"));
        let conf_d = xdg.join("fish").join("conf.d");
        fs::create_dir_all(&conf_d).unwrap();
        let file = conf_d.join("oneiron.fish");
        fs::write(&file, bytes).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
        let out = run_init(
            Some(home.as_os_str()),
            Some(xdg.as_os_str()),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &[],
        );
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected refusal for unmarked case {name}"
        );
        assert!(stdout_str(&out).is_empty());
        assert!(!stderr_str(&out).trim().is_empty());
        assert_eq!(fs::read(&file).unwrap(), *bytes);
        assert_eq!(
            fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o640
        );
        assert_eq!(dir_entries(&conf_d), vec![OsString::from("oneiron.fish")]);
    }

    // Original files and outside markers remain completely identical.
    assert_eq!(fs::read(&home_managed).unwrap(), orig_home_managed);
    assert_eq!(fs::read(&outside_oneiron).unwrap(), outside_marker);
    assert_eq!(fs::read(&outside_target).unwrap(), outside_marker);
    assert!(!outside_dangling.exists());
}

#[test]
fn shell_metacharacters_in_paths_act_strictly_as_data() {
    let fish = find_fish();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("cwd");
    let home = root.path().join("meta home");
    let data = root.path().join("xdg-data");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(home.join(".config").join("fish").join("conf.d")).unwrap();
    fs::create_dir_all(&data).unwrap();

    let tricky_name = "a'b \"c\" \\d\\ $HOME (touch x) $(touch y) `touch z` * ? #n ;e";
    let engine = home.join(tricky_name);
    let bin = engine.join("bin");
    let exe = stage_oneiron(&bin, "meta-ok");

    let out = run_init(
        Some(home.as_os_str()),
        None,
        Some(OsStr::new(SYSTEM_PATH)),
        &cwd,
        &["--to", engine.to_str().unwrap()],
    );
    assert!(out.status.success(), "init failed: {}", stderr_str(&out));

    let managed = home
        .join(".config")
        .join("fish")
        .join("conf.d")
        .join("oneiron.fish");
    let bytes_first = fs::read(&managed).unwrap();

    // Repeat is idempotent even with quotes, backslashes, and # in the path.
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
    assert_eq!(fs::read(&managed).unwrap(), bytes_first);

    let check = run_fish(
        &fish,
        &home,
        None,
        &data,
        OsStr::new(SYSTEM_PATH),
        &cwd,
        "printf '%s\\n' (command -s oneiron); oneiron",
    );
    assert!(
        check.status.success(),
        "fish failed: {}",
        stderr_str(&check)
    );
    let lines: Vec<&str> = stdout_lines(&check);
    assert_eq!(lines[0], exe.to_str().unwrap());
    assert_eq!(lines[1], "meta-ok");
    assert!(!cwd.join("x").exists(), "fish command substitution ran");
    assert!(!cwd.join("y").exists(), "dollar command substitution ran");
    assert!(!cwd.join("z").exists(), "backtick substitution ran");
}

#[test]
fn relative_xdg_falls_back_to_home_config() {
    let fish = find_fish();
    let root = tempfile::tempdir().unwrap();
    let cwd = root.path().join("work").join("cwd");
    let decoy_rel = cwd.join("relative").join("xdg").join("fish").join("conf.d");
    let decoy_up = root
        .path()
        .join("work")
        .join("outside")
        .join("fish")
        .join("conf.d");
    fs::create_dir_all(&decoy_rel).unwrap();
    fs::create_dir_all(&decoy_up).unwrap();

    for (idx, rel_xdg) in ["relative/xdg", "../outside"].into_iter().enumerate() {
        let home = root.path().join(format!("home-{idx}"));
        let data = root.path().join(format!("xdg-data-{idx}"));
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&data).unwrap();
        let bin = home.join(".oneiron").join("bin");
        let exe = stage_oneiron(&bin, &format!("rel-xdg-{idx}"));

        // Baseline preview with XDG_CONFIG_HOME unset.
        let unset_preview = run_init(
            Some(home.as_os_str()),
            None,
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &["--no-shell-changes"],
        );
        assert!(
            unset_preview.status.success(),
            "unset preview failed: {}",
            stderr_str(&unset_preview)
        );

        // Absent $HOME/.config/fish: ordinary mode is a no-op; preview prints snippet.
        let noop = run_init(
            Some(home.as_os_str()),
            Some(OsStr::new(rel_xdg)),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &[],
        );
        assert_eq!(noop.status.code(), Some(0), "noop failed for {rel_xdg}");
        assert_eq!(stdout_str(&noop), "");
        assert_eq!(stderr_str(&noop), "");
        assert!(!home.join(".config").exists());

        let preview_absent = run_init(
            Some(home.as_os_str()),
            Some(OsStr::new(rel_xdg)),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &["--no-shell-changes"],
        );
        assert_eq!(
            preview_absent.status.code(),
            Some(0),
            "absent preview failed for {rel_xdg}"
        );
        assert_eq!(preview_absent.stdout, unset_preview.stdout);
        assert_eq!(stderr_str(&preview_absent), "");
        assert!(!home.join(".config").exists());

        // Present $HOME/.config/fish (without conf.d): preview writes nothing.
        let fish_dir = home.join(".config").join("fish");
        fs::create_dir_all(&fish_dir).unwrap();
        let preview_present = run_init(
            Some(home.as_os_str()),
            Some(OsStr::new(rel_xdg)),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &["--no-shell-changes"],
        );
        assert_eq!(
            preview_present.status.code(),
            Some(0),
            "present preview failed for {rel_xdg}"
        );
        assert_eq!(preview_present.stdout, unset_preview.stdout);
        assert_eq!(stderr_str(&preview_present), "");
        assert!(!fish_dir.join("conf.d").exists());

        // Ordinary mode creates conf.d and writes $HOME/.config/fish/conf.d/oneiron.fish.
        let install = run_init(
            Some(home.as_os_str()),
            Some(OsStr::new(rel_xdg)),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &[],
        );
        assert_eq!(
            install.status.code(),
            Some(0),
            "install failed for {rel_xdg}: {}",
            stderr_str(&install)
        );
        assert_eq!(stderr_str(&install), "");
        let managed = fish_dir.join("conf.d").join("oneiron.fish");
        assert_eq!(stdout_str(&install), format!("{}\n", managed.display()));
        assert_eq!(fs::read(&managed).unwrap(), unset_preview.stdout);

        // Preview after install prints snippet without changing the managed file.
        let meta_before = fs::metadata(&managed).unwrap();
        let preview_after = run_init(
            Some(home.as_os_str()),
            Some(OsStr::new(rel_xdg)),
            Some(OsStr::new(SYSTEM_PATH)),
            &cwd,
            &["--no-shell-changes"],
        );
        assert_eq!(preview_after.status.code(), Some(0));
        assert_eq!(preview_after.stdout, unset_preview.stdout);
        let meta_after = fs::metadata(&managed).unwrap();
        assert_eq!(
            (meta_after.dev(), meta_after.ino()),
            (meta_before.dev(), meta_before.ino())
        );

        // Real fish (default config base) loads the installed file.
        let check = run_fish(
            &fish,
            &home,
            None,
            &data,
            OsStr::new(SYSTEM_PATH),
            &cwd,
            "printf '%s\\n' (command -s oneiron); oneiron",
        );
        assert!(
            check.status.success(),
            "fish failed for {rel_xdg}: {}",
            stderr_str(&check)
        );
        let lines = stdout_lines(&check);
        assert_eq!(lines[0], exe.to_str().unwrap());
        assert_eq!(lines[1], format!("rel-xdg-{idx}"));
    }

    // Relative decoy directories were never touched.
    assert!(dir_entries(&decoy_rel).is_empty());
    assert!(dir_entries(&decoy_up).is_empty());
}
