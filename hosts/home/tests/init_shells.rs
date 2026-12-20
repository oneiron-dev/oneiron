//! Integration tests for `oneiron host init --shells --to <engine-home>`.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Mutex, PoisonError};

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");
const SYSTEM_PATH: &str = "/usr/bin:/bin";

// Prevent ETXTBSY races when parallel test threads write executable fixtures while another
// thread forks a child process.
static EXEC_LOCK: Mutex<()> = Mutex::new(());

struct EnvDirs {
    _root: tempfile::TempDir,
    cwd: PathBuf,
    home: PathBuf,
    zdotdir: PathBuf,
    xdg_config: PathBuf,
    xdg_cache: PathBuf,
    xdg_data: PathBuf,
    xdg_state: PathBuf,
    engine: PathBuf,
}

impl EnvDirs {
    fn new(create_fish_dir: bool) -> Self {
        let root = tempfile::Builder::new()
            .prefix("init shells ")
            .tempdir()
            .unwrap();
        let cwd = root.path().join("work dir");
        let home = root.path().join("user home space");
        let zdotdir = home.join("zsh config");
        let xdg_config = home.join("xdg config");
        let xdg_cache = root.path().join("xdg cache");
        let xdg_data = root.path().join("xdg data");
        let xdg_state = root.path().join("xdg state");
        let engine = home.join("my engine");
        fs::create_dir_all(&cwd).unwrap();
        fs::create_dir_all(&zdotdir).unwrap();
        fs::create_dir_all(&xdg_config).unwrap();
        fs::create_dir_all(&xdg_cache).unwrap();
        fs::create_dir_all(&xdg_data).unwrap();
        fs::create_dir_all(&xdg_state).unwrap();
        if create_fish_dir {
            fs::create_dir_all(xdg_config.join("fish")).unwrap();
        }
        Self {
            _root: root,
            cwd,
            home,
            zdotdir,
            xdg_config,
            xdg_cache,
            xdg_data,
            xdg_state,
            engine,
        }
    }

    fn root(&self) -> &Path {
        self._root.path()
    }

    fn engine_bin(&self) -> PathBuf {
        self.engine.join("bin")
    }

    fn installed_exe(&self) -> PathBuf {
        self.engine_bin().join("oneiron")
    }

    fn zshrc(&self) -> PathBuf {
        self.zdotdir.join(".zshrc")
    }

    fn fish_dir(&self) -> PathBuf {
        self.xdg_config.join("fish")
    }

    fn fish_conf_d(&self) -> PathBuf {
        self.fish_dir().join("conf.d")
    }

    fn fish_managed(&self) -> PathBuf {
        self.fish_conf_d().join("oneiron.fish")
    }

    fn run_oneiron(&self, exe: &Path, path_env: &OsStr, args: &[&str]) -> Output {
        Command::new(exe)
            .env_clear()
            .stdin(Stdio::null())
            .current_dir(&self.cwd)
            .env("HOME", &self.home)
            .env("ZDOTDIR", &self.zdotdir)
            .env("XDG_CONFIG_HOME", &self.xdg_config)
            .env("XDG_CACHE_HOME", &self.xdg_cache)
            .env("XDG_DATA_HOME", &self.xdg_data)
            .env("XDG_STATE_HOME", &self.xdg_state)
            .env("TERM", "xterm-256color")
            .env("PATH", path_env)
            .args(args)
            .output()
            .unwrap()
    }

    fn run_zsh(&self, zsh: &Path, path_env: &OsStr, script: &str) -> Output {
        Command::new(zsh)
            .env_clear()
            .stdin(Stdio::null())
            .current_dir(&self.cwd)
            .env("HOME", &self.home)
            .env("ZDOTDIR", &self.zdotdir)
            .env("XDG_CONFIG_HOME", &self.xdg_config)
            .env("XDG_CACHE_HOME", &self.xdg_cache)
            .env("XDG_DATA_HOME", &self.xdg_data)
            .env("XDG_STATE_HOME", &self.xdg_state)
            .env("TERM", "xterm-256color")
            .env("PATH", path_env)
            .args(["-dic", script])
            .output()
            .unwrap()
    }

    fn run_fish(&self, fish: &Path, path_env: &OsStr, script: &str) -> Output {
        Command::new(fish)
            .env_clear()
            .stdin(Stdio::null())
            .current_dir(&self.cwd)
            .env("HOME", &self.home)
            .env("ZDOTDIR", &self.zdotdir)
            .env("XDG_CONFIG_HOME", &self.xdg_config)
            .env("XDG_CACHE_HOME", &self.xdg_cache)
            .env("XDG_DATA_HOME", &self.xdg_data)
            .env("XDG_STATE_HOME", &self.xdg_state)
            .env("TERM", "xterm-256color")
            .env("PATH", path_env)
            .args(["-ic", script])
            .output()
            .unwrap()
    }

    fn install_shells(&self, to: &Path, staged: &Path, preview: bool) -> Output {
        let mut args = vec![
            "host",
            "init",
            "--shells",
            "--to",
            to.to_str().unwrap(),
            "--from",
            staged.to_str().unwrap(),
        ];
        if preview {
            args.push("--no-shell-changes");
        }
        self.run_oneiron(Path::new(ONEIRON), OsStr::new(SYSTEM_PATH), &args)
    }

    fn expected_previews(&self, path_env: &OsStr) -> (String, String) {
        let engine = self.engine.to_str().unwrap();
        let zsh_out = self.run_oneiron(
            Path::new(ONEIRON),
            path_env,
            &["host", "init", "zsh", "--to", engine, "--no-shell-changes"],
        );
        assert!(zsh_out.status.success(), "{}", stderr_str(&zsh_out));
        let fish_out = self.run_oneiron(
            Path::new(ONEIRON),
            path_env,
            &["host", "init", "fish", "--to", engine, "--no-shell-changes"],
        );
        assert!(fish_out.status.success(), "{}", stderr_str(&fish_out));
        (stdout_str(&zsh_out), stdout_str(&fish_out))
    }
}

fn find_shell(name: &str, fixed: &[&str]) -> PathBuf {
    let mut candidates: Vec<PathBuf> = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|path_var| std::env::split_paths(&path_var).collect::<Vec<_>>())
        .map(|dir| dir.join(name))
        .collect();
    for path in fixed {
        candidates.push(PathBuf::from(path));
    }
    candidates
        .into_iter()
        .find(|candidate| candidate.is_absolute() && is_exec(candidate))
        .unwrap_or_else(|| panic!("required shell {name} is not available"))
}

fn find_zsh() -> PathBuf {
    find_shell(
        "zsh",
        &[
            "/bin/zsh",
            "/usr/bin/zsh",
            "/opt/homebrew/bin/zsh",
            "/usr/local/bin/zsh",
        ],
    )
}

fn find_fish() -> PathBuf {
    find_shell(
        "fish",
        &[
            "/usr/bin/fish",
            "/bin/fish",
            "/opt/homebrew/bin/fish",
            "/usr/local/bin/fish",
        ],
    )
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

fn stage_fixture(dir: &Path, label: &str) -> PathBuf {
    let exe = dir.join("oneiron");
    let body = format!("#!/bin/sh\nprintf '%s\\n' '{label}'\n");
    write_exec(&exe, &body);
    exe
}

fn join_paths(dirs: &[&Path]) -> OsString {
    std::env::join_paths(dirs.iter().copied()).unwrap()
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn executables_under(dir: &Path) -> BTreeSet<PathBuf> {
    let mut found = BTreeSet::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let meta = path.symlink_metadata().unwrap();
        if meta.is_dir() {
            found.extend(executables_under(&path));
        } else if meta.is_file() && (meta.permissions().mode() & 0o111 != 0) {
            found.insert(path);
        }
    }
    found
}

fn path_entries_from(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("PATH_ENTRY:"))
        .map(str::to_string)
        .collect()
}

fn assert_bin_once_before(entries: &[String], bin_dir: &Path, incoming: &[&Path]) {
    let bin_text = bin_dir.to_str().unwrap();
    let occurrences = entries
        .iter()
        .filter(|entry| entry.as_str() == bin_text)
        .count();
    assert_eq!(
        occurrences, 1,
        "expected {bin_text} once in PATH, got {entries:?}"
    );
    let bin_pos = entries
        .iter()
        .position(|entry| entry.as_str() == bin_text)
        .unwrap();
    for expected in incoming {
        let text = expected.to_str().unwrap();
        let pos = entries
            .iter()
            .position(|entry| entry.as_str() == text)
            .unwrap_or_else(|| panic!("missing incoming PATH entry {text} in {entries:?}"));
        assert!(
            bin_pos < pos,
            "expected {bin_text} before {text} in {entries:?}"
        );
    }
}

fn assert_single_warning(stderr: &str, expected_path: &Path) {
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines.len(),
        1,
        "expected exactly 1 warning line, got: {stderr:?}"
    );
    let expected = expected_path.to_str().unwrap();
    assert!(
        lines[0].contains(expected),
        "warning {lines:?} does not name {expected}"
    );
}

#[test]
fn shells_install_configures_both_shells_preserves_settings_and_stays_idempotent() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let zsh = find_zsh();
    let fish = find_fish();
    let env = EnvDirs::new(true);

    let extra_a = env.root().join("extra a");
    let extra_b = env.root().join("extra b");
    fs::create_dir_all(&extra_a).unwrap();
    fs::create_dir_all(&extra_b).unwrap();
    let incoming_path = join_paths(&[&extra_a, &extra_b, Path::new("/usr/bin"), Path::new("/bin")]);

    // Decoy default startup files under HOME must remain untouched when ZDOTDIR and
    // XDG_CONFIG_HOME point elsewhere.
    let home_zshrc = env.home.join(".zshrc");
    let home_fish_cfg = env.home.join(".config/fish/config.fish");
    fs::write(&home_zshrc, b"export HOME_ZSHRC_UNTOUCHED=1\n").unwrap();
    fs::create_dir_all(home_fish_cfg.parent().unwrap()).unwrap();
    fs::write(&home_fish_cfg, b"set -gx HOME_FISH_UNTOUCHED 1\n").unwrap();

    // Real user startup files under ZDOTDIR and XDG_CONFIG_HOME (omit trailing newline in zshrc).
    let user_zshrc = concat!(
        "export USER_ZSH_SETTING=kept-zsh\n",
        "export USER_ZSH_COUNT=$(( ${USER_ZSH_COUNT:-0} + 1 ))"
    );
    fs::write(env.zshrc(), user_zshrc).unwrap();

    let user_fish_config = concat!(
        "set -gx USER_FISH_SETTING kept-fish\n",
        "if set -q USER_FISH_COUNT\n",
        "    set -gx USER_FISH_COUNT (math $USER_FISH_COUNT + 1)\n",
        "else\n",
        "    set -gx USER_FISH_COUNT 1\n",
        "end\n"
    );
    let fish_config_path = env.fish_dir().join("config.fish");
    fs::write(&fish_config_path, user_fish_config).unwrap();

    let user_conf_d_path = env.fish_conf_d().join("10-user.fish");
    fs::create_dir_all(env.fish_conf_d()).unwrap();
    let user_conf_d_body = "set -gx USER_FISH_CONFD kept-confd\n";
    fs::write(&user_conf_d_path, user_conf_d_body).unwrap();

    let (zsh_preview, fish_preview) = env.expected_previews(&incoming_path);

    let stage_v1_dir = env.root().join("stage v1");
    let staged_v1 = stage_fixture(&stage_v1_dir, "installed-v1");
    let v1_bytes = fs::read(&staged_v1).unwrap();

    let engine_arg = env.engine.to_str().unwrap();
    let out = env.run_oneiron(
        Path::new(ONEIRON),
        &incoming_path,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged_v1.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "{}", stderr_str(&out));
    assert!(stderr_str(&out).is_empty(), "{}", stderr_str(&out));

    // Binary installed once with exact bytes and mode.
    assert_eq!(fs::read(env.installed_exe()).unwrap(), v1_bytes);
    assert_eq!(
        fs::metadata(env.installed_exe())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o755
    );
    assert_eq!(
        executables_under(&env.home),
        BTreeSet::from([env.installed_exe()])
    );

    // Default HOME startup locations untouched.
    assert_eq!(
        fs::read(&home_zshrc).unwrap(),
        b"export HOME_ZSHRC_UNTOUCHED=1\n"
    );
    assert_eq!(
        fs::read(&home_fish_cfg).unwrap(),
        b"set -gx HOME_FISH_UNTOUCHED 1\n"
    );
    assert!(!env.home.join(".config/fish/conf.d/oneiron.fish").exists());

    // Target startup files match existing zsh and fish contributions while preserving user files.
    assert_eq!(
        fs::read_to_string(env.zshrc()).unwrap(),
        format!("{user_zshrc}\n{zsh_preview}")
    );
    assert_eq!(
        fs::read_to_string(&fish_config_path).unwrap(),
        user_fish_config
    );
    assert_eq!(
        fs::read_to_string(&user_conf_d_path).unwrap(),
        user_conf_d_body
    );
    assert_eq!(
        fs::read_to_string(env.fish_managed()).unwrap(),
        fish_preview
    );

    // Remove staging input before opening fresh interactive shells.
    fs::remove_dir_all(&stage_v1_dir).unwrap();

    let zsh_script = concat!(
        "print -r -- \"INTERACTIVE:$options[interactive]\"\n",
        "print -r -- \"WHENCE_W:$(whence -w oneiron)\"\n",
        "print -r -- \"WHENCE_P:$(whence -p oneiron)\"\n",
        "print -r -- \"RUN:$(oneiron)\"\n",
        "print -r -- \"SETTING:$USER_ZSH_SETTING\"\n",
        "print -r -- \"COUNT:$USER_ZSH_COUNT\"\n",
        "for e in \"${path[@]}\"; do print -r -- \"PATH_ENTRY:$e\"; done\n",
    );
    let fish_script = concat!(
        "if status is-interactive; printf 'INTERACTIVE:yes\\n'; end\n",
        "printf 'TYPE_T:%s\\n' (type -t oneiron)\n",
        "printf 'COMMAND_S:%s\\n' (command -s oneiron)\n",
        "printf 'RUN:%s\\n' (oneiron)\n",
        "printf 'SETTING:%s\\n' \"$USER_FISH_SETTING\"\n",
        "printf 'COUNT:%s\\n' \"$USER_FISH_COUNT\"\n",
        "printf 'CONFD:%s\\n' \"$USER_FISH_CONFD\"\n",
        "for e in $PATH; printf 'PATH_ENTRY:%s\\n' \"$e\"; end\n",
    );

    let check_shells = |path_for_shell: &OsStr| {
        let zsh_run = env.run_zsh(&zsh, path_for_shell, zsh_script);
        assert!(zsh_run.status.success(), "{}", stderr_str(&zsh_run));
        let zsh_out = stdout_str(&zsh_run);
        assert!(zsh_out.contains("INTERACTIVE:on\n"), "{zsh_out}");
        assert!(zsh_out.contains("WHENCE_W:oneiron: command\n"), "{zsh_out}");
        assert!(
            zsh_out.contains(&format!("WHENCE_P:{}\n", env.installed_exe().display())),
            "{zsh_out}"
        );
        assert!(zsh_out.contains("RUN:installed-v1\n"), "{zsh_out}");
        assert!(zsh_out.contains("SETTING:kept-zsh\n"), "{zsh_out}");
        assert!(zsh_out.contains("COUNT:1\n"), "{zsh_out}");
        assert_bin_once_before(
            &path_entries_from(&zsh_out),
            &env.engine_bin(),
            &[&extra_a, &extra_b, Path::new("/usr/bin"), Path::new("/bin")],
        );

        let fish_run = env.run_fish(&fish, path_for_shell, fish_script);
        assert!(fish_run.status.success(), "{}", stderr_str(&fish_run));
        let fish_out = stdout_str(&fish_run);
        assert!(fish_out.contains("INTERACTIVE:yes\n"), "{fish_out}");
        assert!(fish_out.contains("TYPE_T:file\n"), "{fish_out}");
        assert!(
            fish_out.contains(&format!("COMMAND_S:{}\n", env.installed_exe().display())),
            "{fish_out}"
        );
        assert!(fish_out.contains("RUN:installed-v1\n"), "{fish_out}");
        assert!(fish_out.contains("SETTING:kept-fish\n"), "{fish_out}");
        assert!(fish_out.contains("COUNT:1\n"), "{fish_out}");
        assert!(fish_out.contains("CONFD:kept-confd\n"), "{fish_out}");
        assert_bin_once_before(
            &path_entries_from(&fish_out),
            &env.engine_bin(),
            &[&extra_a, &extra_b, Path::new("/usr/bin"), Path::new("/bin")],
        );
    };

    check_shells(&incoming_path);

    // Repeat install with a different staged input and then without --from must keep the
    // installed executable and startup files unchanged and idempotent.
    let exe_ino = fs::metadata(env.installed_exe()).unwrap().ino();
    let zshrc_ino = fs::metadata(env.zshrc()).unwrap().ino();
    let fish_ino = fs::metadata(env.fish_managed()).unwrap().ino();

    let stage_v2_dir = env.root().join("stage v2");
    let staged_v2 = stage_fixture(&stage_v2_dir, "different-v2");
    let repeat_from = env.run_oneiron(
        Path::new(ONEIRON),
        &incoming_path,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged_v2.to_str().unwrap(),
        ],
    );
    assert!(repeat_from.status.success(), "{}", stderr_str(&repeat_from));
    assert!(stderr_str(&repeat_from).is_empty());
    fs::remove_dir_all(&stage_v2_dir).unwrap();

    let repeat_self = env.run_oneiron(
        Path::new(ONEIRON),
        &incoming_path,
        &["host", "init", "--shells", "--to", engine_arg],
    );
    assert!(repeat_self.status.success(), "{}", stderr_str(&repeat_self));
    assert!(stderr_str(&repeat_self).is_empty());

    assert_eq!(fs::read(env.installed_exe()).unwrap(), v1_bytes);
    assert_eq!(fs::metadata(env.installed_exe()).unwrap().ino(), exe_ino);
    assert_eq!(fs::metadata(env.zshrc()).unwrap().ino(), zshrc_ino);
    assert_eq!(fs::metadata(env.fish_managed()).unwrap().ino(), fish_ino);
    assert_eq!(
        executables_under(&env.home),
        BTreeSet::from([env.installed_exe()])
    );

    // Even when incoming PATH already contains <engine-home>/bin, PATH does not grow duplicates.
    let repeat_path = join_paths(&[
        &extra_a,
        &env.engine_bin(),
        &extra_b,
        Path::new("/usr/bin"),
        Path::new("/bin"),
    ]);
    check_shells(&repeat_path);
}

#[test]
fn no_shell_changes_prints_both_contributions_and_keeps_binary_install() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let zsh = find_zsh();
    let fish = find_fish();
    let env = EnvDirs::new(true);
    let path_env = OsStr::new(SYSTEM_PATH);

    let initial_zshrc = b"export KEEP_ME=yes\n";
    let initial_fish = b"set -gx KEEP_FISH yes\n";
    fs::write(env.zshrc(), initial_zshrc).unwrap();
    fs::write(env.fish_dir().join("config.fish"), initial_fish).unwrap();

    let (zsh_preview, fish_preview) = env.expected_previews(path_env);

    let stage_dir = env.root().join("stage preview");
    let staged = stage_fixture(&stage_dir, "preview-installed");
    let staged_bytes = fs::read(&staged).unwrap();

    let engine_arg = env.engine.to_str().unwrap();
    let out = env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged.to_str().unwrap(),
            "--no-shell-changes",
        ],
    );
    assert!(out.status.success(), "{}", stderr_str(&out));
    assert!(stderr_str(&out).is_empty(), "{}", stderr_str(&out));

    // Binary install contract remains intact while startup files are untouched.
    assert_eq!(fs::read(env.installed_exe()).unwrap(), staged_bytes);
    assert_eq!(fs::read(env.zshrc()).unwrap(), initial_zshrc);
    assert_eq!(
        fs::read(env.fish_dir().join("config.fish")).unwrap(),
        initial_fish
    );
    assert!(!env.fish_conf_d().exists());

    // Stdout contains both exact sourceable contributions.
    let printed = stdout_str(&out);
    assert_eq!(printed, format!("{zsh_preview}{fish_preview}"));

    // Sourcing each printed contribution resolves and executes the installed binary after staging
    // is removed.
    fs::remove_dir_all(&stage_dir).unwrap();
    let zsh_snippet = printed.lines().next().unwrap();
    let fish_snippet = &printed[zsh_snippet.len() + 1..];

    let zsh_check = env.run_zsh(
        &zsh,
        path_env,
        &format!("{zsh_snippet}\nwhence -p oneiron\noneiron\n"),
    );
    assert!(zsh_check.status.success(), "{}", stderr_str(&zsh_check));
    assert_eq!(
        stdout_str(&zsh_check),
        format!("{}\npreview-installed\n", env.installed_exe().display())
    );

    let fish_check = env.run_fish(
        &fish,
        path_env,
        &format!("{fish_snippet}\ncommand -s oneiron\noneiron\n"),
    );
    assert!(fish_check.status.success(), "{}", stderr_str(&fish_check));
    assert_eq!(
        stdout_str(&fish_check),
        format!("{}\npreview-installed\n", env.installed_exe().display())
    );
}

#[test]
fn missing_fish_dir_skips_fish_cleanly_while_updating_zsh() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let zsh = find_zsh();
    let env = EnvDirs::new(false);
    let path_env = OsStr::new(SYSTEM_PATH);

    assert!(!env.fish_dir().exists());
    assert!(!env.home.join(".config/fish").exists());

    let (zsh_preview, fish_preview) = env.expected_previews(path_env);

    let stage_dir = env.root().join("stage no fish");
    let staged = stage_fixture(&stage_dir, "zsh-only-ok");
    let engine_arg = env.engine.to_str().unwrap();

    // Preview still prints both contributions and leaves fish absent.
    let preview = env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged.to_str().unwrap(),
            "--no-shell-changes",
        ],
    );
    assert!(preview.status.success(), "{}", stderr_str(&preview));
    assert!(stderr_str(&preview).is_empty());
    assert_eq!(stdout_str(&preview), format!("{zsh_preview}{fish_preview}"));
    assert!(!env.zshrc().exists());
    assert!(!env.fish_dir().exists());

    // Applying updates zsh cleanly and skips missing fish config dir without failing.
    let apply = env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged.to_str().unwrap(),
        ],
    );
    assert!(apply.status.success(), "{}", stderr_str(&apply));
    assert!(stderr_str(&apply).is_empty());
    assert!(!env.fish_dir().exists());
    assert!(!env.home.join(".config/fish").exists());
    assert_eq!(fs::read_to_string(env.zshrc()).unwrap(), zsh_preview);

    fs::remove_dir_all(&stage_dir).unwrap();
    let zsh_run = env.run_zsh(&zsh, path_env, "whence -p oneiron\noneiron\n");
    assert!(zsh_run.status.success(), "{}", stderr_str(&zsh_run));
    assert_eq!(
        stdout_str(&zsh_run),
        format!("{}\nzsh-only-ok\n", env.installed_exe().display())
    );
}

#[test]
fn installing_into_missing_fish_dir_keeps_fish_startup_absent() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let path_env = OsStr::new(SYSTEM_PATH);
    for preview in [true, false] {
        let mut env = EnvDirs::new(false);
        env.engine = env.fish_dir();
        let staged = stage_fixture(&env.root().join("stage"), "zsh-only");
        let (zsh_preview, fish_preview) = env.expected_previews(path_env);
        assert!(!env.fish_dir().exists());

        let out = env.install_shells(&env.engine, &staged, preview);
        assert!(out.status.success(), "{}", stderr_str(&out));
        assert_eq!(
            fs::read(env.installed_exe()).unwrap(),
            fs::read(&staged).unwrap()
        );
        assert!(!env.fish_conf_d().exists());
        if preview {
            assert_eq!(stdout_str(&out), format!("{zsh_preview}{fish_preview}"));
            assert!(!env.zshrc().exists());
        } else {
            assert_eq!(fs::read_to_string(env.zshrc()).unwrap(), zsh_preview);
            fs::remove_file(staged).unwrap();
            let run = env.run_zsh(&find_zsh(), path_env, "whence -p oneiron\noneiron\n");
            assert!(run.status.success(), "{}", stderr_str(&run));
            assert_eq!(
                stdout_str(&run),
                format!("{}\nzsh-only\n", env.installed_exe().display())
            );
        }
    }
}

#[test]
fn rejects_install_at_or_below_startup_files_before_writing() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    for fish_present in [true, false] {
        let env = EnvDirs::new(fish_present);
        if fish_present {
            fs::create_dir(env.fish_conf_d()).unwrap();
        }
        let staged = stage_fixture(&env.root().join("stage"), "not-installed");
        for to in [
            env.zshrc(),
            env.zshrc().join("nested"),
            env.fish_managed(),
            env.fish_managed().join("nested"),
        ] {
            for preview in [true, false] {
                let out = env.install_shells(&to, &staged, preview);
                assert_eq!(out.status.code(), Some(1), "{to:?} preview={preview}");
                assert!(!to.join("bin/oneiron").exists());
                assert!(!env.zshrc().exists());
                assert!(!env.fish_managed().exists());
                assert_eq!(env.fish_conf_d().exists(), fish_present);
                assert_eq!(env.fish_dir().exists(), fish_present);
            }
        }
    }
}

#[test]
fn warns_once_on_earlier_oneiron_in_path_and_removes_nothing() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let zsh = find_zsh();
    let fish = find_fish();
    let env = EnvDirs::new(true);

    let decoy_bin = env.root().join("decoy bin");
    let decoy_exe = stage_fixture(&decoy_bin, "decoy-oneiron");
    let decoy_bytes = fs::read(&decoy_exe).unwrap();
    let decoy_mode = fs::metadata(&decoy_exe).unwrap().permissions().mode() & 0o777;
    let shadowed_path = join_paths(&[&decoy_bin, Path::new("/usr/bin"), Path::new("/bin")]);

    let stage_dir = env.root().join("stage real");
    let staged = stage_fixture(&stage_dir, "real-installed");
    let engine_arg = env.engine.to_str().unwrap();

    // Preview warns once.
    let preview = env.run_oneiron(
        Path::new(ONEIRON),
        &shadowed_path,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged.to_str().unwrap(),
            "--no-shell-changes",
        ],
    );
    assert!(preview.status.success(), "{}", stderr_str(&preview));
    assert_single_warning(&stderr_str(&preview), &decoy_exe);

    // Apply warns once and removes nothing.
    let apply = env.run_oneiron(
        Path::new(ONEIRON),
        &shadowed_path,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--from",
            staged.to_str().unwrap(),
        ],
    );
    assert!(apply.status.success(), "{}", stderr_str(&apply));
    assert_single_warning(&stderr_str(&apply), &decoy_exe);
    assert_eq!(fs::read(&decoy_exe).unwrap(), decoy_bytes);
    assert_eq!(
        fs::metadata(&decoy_exe).unwrap().permissions().mode() & 0o777,
        decoy_mode
    );

    // Fresh interactive sessions prefer the installed binary ahead of decoy_bin while keeping
    // decoy_bin later on PATH.
    fs::remove_dir_all(&stage_dir).unwrap();
    let zsh_run = env.run_zsh(
        &zsh,
        &shadowed_path,
        "whence -p oneiron\noneiron\nfor e in \"${path[@]}\"; do print -r -- \"PATH_ENTRY:$e\"; done\n",
    );
    assert!(zsh_run.status.success(), "{}", stderr_str(&zsh_run));
    let zsh_out = stdout_str(&zsh_run);
    assert!(
        zsh_out.starts_with(&format!(
            "{}\nreal-installed\n",
            env.installed_exe().display()
        )),
        "{zsh_out}"
    );
    assert_bin_once_before(
        &path_entries_from(&zsh_out),
        &env.engine_bin(),
        &[&decoy_bin, Path::new("/usr/bin"), Path::new("/bin")],
    );

    let fish_run = env.run_fish(
        &fish,
        &shadowed_path,
        "command -s oneiron\noneiron\nfor e in $PATH; printf 'PATH_ENTRY:%s\\n' \"$e\"; end\n",
    );
    assert!(fish_run.status.success(), "{}", stderr_str(&fish_run));
    let fish_out = stdout_str(&fish_run);
    assert!(
        fish_out.starts_with(&format!(
            "{}\nreal-installed\n",
            env.installed_exe().display()
        )),
        "{fish_out}"
    );
    assert_bin_once_before(
        &path_entries_from(&fish_out),
        &env.engine_bin(),
        &[&decoy_bin, Path::new("/usr/bin"), Path::new("/bin")],
    );
}

#[test]
fn raw_copy_only_is_unchanged_and_self_install_without_from_works() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let zsh = find_zsh();
    let fish = find_fish();
    let path_env = OsStr::new(SYSTEM_PATH);
    let oneiron_bytes = fs::read(ONEIRON).unwrap();

    // Raw copy-only (without --shells) prints only <engine-home>/bin/oneiron\n and touches no
    // startup files.
    let raw_env = EnvDirs::new(true);
    let raw_zshrc = b"export RAW_ONLY=1\n";
    fs::write(raw_env.zshrc(), raw_zshrc).unwrap();
    let raw_out = raw_env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &["host", "init", "--to", raw_env.engine.to_str().unwrap()],
    );
    assert!(raw_out.status.success(), "{}", stderr_str(&raw_out));
    assert!(stderr_str(&raw_out).is_empty());
    assert_eq!(
        stdout_str(&raw_out),
        format!("{}\n", raw_env.installed_exe().display())
    );
    assert_eq!(fs::read(raw_env.installed_exe()).unwrap(), oneiron_bytes);
    assert_eq!(fs::read(raw_env.zshrc()).unwrap(), raw_zshrc);
    assert!(!raw_env.fish_conf_d().exists());

    // Self-install with --shells and without --from installs a byte-identical copy of the running
    // linked binary, which runs from both interactive shells after the staging dir is removed.
    let env = EnvDirs::new(true);
    let stage_dir = env.root().join("staged binary");
    fs::create_dir_all(&stage_dir).unwrap();
    let staged_exe = stage_dir.join("oneiron");
    fs::copy(ONEIRON, &staged_exe).unwrap();

    let out = env.run_oneiron(
        &staged_exe,
        path_env,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            env.engine.to_str().unwrap(),
        ],
    );
    assert!(out.status.success(), "{}", stderr_str(&out));
    assert!(stderr_str(&out).is_empty());
    assert_eq!(fs::read(env.installed_exe()).unwrap(), oneiron_bytes);
    assert_eq!(
        executables_under(&env.home),
        BTreeSet::from([env.installed_exe()])
    );

    fs::remove_dir_all(&stage_dir).unwrap();

    let zsh_run = env.run_zsh(
        &zsh,
        path_env,
        "whence -w oneiron\nwhence -p oneiron\noneiron host update --status --json\n",
    );
    assert!(zsh_run.status.success(), "{}", stderr_str(&zsh_run));
    let zsh_out = stdout_str(&zsh_run);
    assert!(zsh_out.contains("oneiron: command\n"), "{zsh_out}");
    assert!(
        zsh_out.contains(&format!("{}\n", env.installed_exe().display())),
        "{zsh_out}"
    );
    assert!(zsh_out.contains("\"mode\""), "{zsh_out}");

    let fish_run = env.run_fish(
        &fish,
        path_env,
        "type -t oneiron\ncommand -s oneiron\noneiron host update --status --json\n",
    );
    assert!(fish_run.status.success(), "{}", stderr_str(&fish_run));
    let fish_out = stdout_str(&fish_run);
    assert!(fish_out.contains("file\n"), "{fish_out}");
    assert!(
        fish_out.contains(&format!("{}\n", env.installed_exe().display())),
        "{fish_out}"
    );
    assert!(fish_out.contains("\"mode\""), "{fish_out}");
}

#[test]
fn rejects_bad_flags_and_invalid_targets_without_mutating_startup() {
    let _guard = EXEC_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let env = EnvDirs::new(true);
    let path_env = OsStr::new(SYSTEM_PATH);
    let initial_zshrc = b"export STAY_INTACT=1\n";
    fs::write(env.zshrc(), initial_zshrc).unwrap();

    let engine_arg = env.engine.to_str().unwrap();
    for bad_args in [
        vec!["host", "init", "--to", engine_arg, "--no-shell-changes"],
        vec!["host", "init", "--shells"],
        vec!["host", "init", "--shells", "--shells", "--to", engine_arg],
        vec![
            "host",
            "init",
            "--shells",
            "--to",
            engine_arg,
            "--no-shell-changes",
            "--no-shell-changes",
        ],
    ] {
        let out = env.run_oneiron(Path::new(ONEIRON), path_env, &bad_args);
        assert_eq!(out.status.code(), Some(2), "{bad_args:?}");
        assert!(!out.stderr.is_empty());
        assert!(out.stdout.is_empty());
        assert!(!env.installed_exe().exists());
        assert_eq!(fs::read(env.zshrc()).unwrap(), initial_zshrc);
        assert!(!env.fish_conf_d().exists());
    }

    // Engine destination outside HOME is rejected cleanly without installing or editing startup.
    let outside = env.root().join("outside engine");
    let out = env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &[
            "host",
            "init",
            "--shells",
            "--to",
            outside.to_str().unwrap(),
        ],
    );
    assert_eq!(out.status.code(), Some(1));
    assert!(!outside.exists());
    assert_eq!(fs::read(env.zshrc()).unwrap(), initial_zshrc);
    assert!(!env.fish_conf_d().exists());

    // An unmarked user oneiron.fish blocks the whole --shells install before writing binary or zshrc.
    fs::create_dir_all(env.fish_conf_d()).unwrap();
    let unmarked = b"set -gx CUSTOM_USER_FILE 1\n";
    fs::write(env.fish_managed(), unmarked).unwrap();
    let blocked = env.run_oneiron(
        Path::new(ONEIRON),
        path_env,
        &["host", "init", "--shells", "--to", engine_arg],
    );
    assert_eq!(blocked.status.code(), Some(1));
    assert!(!env.installed_exe().exists());
    assert_eq!(fs::read(env.zshrc()).unwrap(), initial_zshrc);
    assert_eq!(fs::read(env.fish_managed()).unwrap(), unmarked);
}
