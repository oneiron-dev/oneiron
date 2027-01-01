//! Install one release without ever replacing the user's command. Only the updater replaces it.

mod home;
mod paths;
mod shells;

use anyhow::{Context, Result, ensure};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The program that links the packs. Its `host init` chooses the places nobody named ([`home`]).
pub(crate) const LINKED: &str = "oneiron";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Options<'a> {
    to: &'a str,
    from: Option<&'a str>,
    shells: bool,
    no_shell_changes: bool,
}

/// Runs `<program> host init`. `make` makes a vault in its data and keys folders, hands its kit to
/// the caller and answers the line that names it.
pub(crate) fn main(
    program: &str,
    args: &[&str],
    make: impl FnOnce(&str, &str) -> Result<String, ExitCode>,
) -> ExitCode {
    match args {
        ["zsh", rest @ ..] => return shells::Shell::Zsh.init(program, rest),
        ["fish", rest @ ..] => return shells::Shell::Fish.init(program, rest),
        _ => {}
    }
    if program == LINKED
        && let Some(request) = home::parse(args)
    {
        return home::run(request, make);
    }
    let Ok(options) = parse_options(args) else {
        return usage(program);
    };
    if options.shells {
        return shells::run(options.to, options.from, options.no_shell_changes);
    }
    match install(Path::new(options.to), options.from) {
        Ok(path) => {
            println!("{}", path.display());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("host init: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn usage(program: &str) -> ExitCode {
    eprintln!(
        "expected: host init [--shells] --to <dest-dir> [--from <release-file>] [--no-shell-changes]"
    );
    if program == LINKED {
        eprintln!(
            "or: host init [[--to <engine-home>] --path <vault-folder>] [--no-shell-changes]"
        );
    }
    ExitCode::from(2)
}

fn take_value<'a>(
    args: &[&'a str],
    index: &mut usize,
    slot: &mut Option<&'a str>,
) -> Result<(), ()> {
    if slot.is_some() {
        return Err(());
    }
    let value = *args.get(*index + 1).ok_or(())?;
    if value.starts_with('-') {
        return Err(());
    }
    *slot = Some(value);
    *index += 2;
    Ok(())
}

fn take_flag(index: &mut usize, slot: &mut bool) -> Result<(), ()> {
    if *slot {
        return Err(());
    }
    *slot = true;
    *index += 1;
    Ok(())
}

fn parse_options<'a>(args: &[&'a str]) -> Result<Options<'a>, ()> {
    let mut to = None;
    let mut from = None;
    let mut shells = false;
    let mut no_shell_changes = false;
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--to" => take_value(args, &mut index, &mut to)?,
            "--from" => take_value(args, &mut index, &mut from)?,
            "--shells" => take_flag(&mut index, &mut shells)?,
            "--no-shell-changes" => take_flag(&mut index, &mut no_shell_changes)?,
            _ => return Err(()),
        }
    }
    let to = to.ok_or(())?;
    if no_shell_changes && !shells {
        return Err(());
    }
    Ok(Options {
        to,
        from,
        shells,
        no_shell_changes,
    })
}

fn install(to: &Path, from: Option<&str>) -> Result<PathBuf> {
    let source = match from {
        Some(path) => PathBuf::from(path),
        None => std::env::current_exe()?,
    };
    let release = open_release(&source)
        .with_context(|| format!("cannot read release {}", source.display()))?;
    let bin = checked_bin(to)?;
    let command = bin.join("oneiron");
    if !installed(&command)? {
        fs::create_dir_all(&bin)?;
        publish(release, &command, 0o755)?;
    }
    Ok(to.join("bin/oneiron"))
}

fn open_release(path: &Path) -> Result<File> {
    // Check before open: a named pipe must not block init.
    let meta = fs::symlink_metadata(path)?;
    ensure!(meta.is_file(), "not a regular file");
    ensure!(meta.len() > 0, "empty file");
    Ok(File::open(path)?)
}

fn check_prefix(path: &Path) -> Result<()> {
    let system = ["/usr", "/bin", "/sbin", "/Library", "/System"];
    ensure!(
        !system.iter().any(|prefix| path.starts_with(prefix)),
        "not a per-user destination: {}",
        path.display()
    );
    Ok(())
}

fn checked_bin(to: &Path) -> Result<PathBuf> {
    ensure!(!to.as_os_str().is_empty(), "empty destination");
    let bin = std::path::absolute(to)?.join("bin");
    check_prefix(&bin)?;
    // Resolve existing ancestors (including symlinks) before creating any missing component.
    let mut base = bin.parent().context("missing destination")?;
    while !base.try_exists()? {
        ensure!(
            base.file_name().is_some(),
            "unresolved destination component"
        );
        base = base.parent().context("missing parent")?;
    }
    let resolved = base.canonicalize()?.join(bin.strip_prefix(base)?);
    check_prefix(&resolved)?;
    if let Some(meta) = inspect(&resolved)? {
        ensure!(meta.is_dir(), "{} is not a directory", bin.display());
    }
    Ok(resolved)
}

fn inspect(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn installed(path: &Path) -> Result<bool> {
    let Some(meta) = inspect(path)? else {
        return Ok(false);
    };
    ensure!(meta.is_file(), "{} is not a regular file", path.display());
    Ok(true)
}

fn publish(content: impl io::Read, target: &Path, mode: u32) -> Result<()> {
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| io::Error::other(e.to_string()))?;
    let temp = target.with_file_name(format!(".oneiron-init-{:x}", u128::from_ne_bytes(nonce)));
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.write(true).create_new(true).open(&temp)?;
    // Close the writer before publication. A hard link, unlike rename, never replaces a winner.
    let result = stage(content, file, mode).and_then(|()| fs::hard_link(&temp, target));
    let cleanup = fs::remove_file(&temp);
    match result {
        Err(e) if e.kind() == ErrorKind::AlreadyExists && installed(target)? => (),
        other => other?,
    }
    Ok(cleanup?)
}

fn stage(mut content: impl io::Read, mut file: File, mode: u32) -> io::Result<()> {
    io::copy(&mut content, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(mode))?;
    }
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_options_handles_raw_and_shells_orders() {
        assert_eq!(
            parse_options(&["--to", "/tmp/engine"]),
            Ok(Options {
                to: "/tmp/engine",
                from: None,
                shells: false,
                no_shell_changes: false,
            })
        );
        assert_eq!(
            parse_options(&["--from", "/tmp/bin", "--to", "/tmp/engine"]),
            Ok(Options {
                to: "/tmp/engine",
                from: Some("/tmp/bin"),
                shells: false,
                no_shell_changes: false,
            })
        );
        assert_eq!(
            parse_options(&[
                "--no-shell-changes",
                "--from",
                "/tmp/bin",
                "--to",
                "/tmp/engine",
                "--shells",
            ]),
            Ok(Options {
                to: "/tmp/engine",
                from: Some("/tmp/bin"),
                shells: true,
                no_shell_changes: true,
            })
        );
        assert!(parse_options(&["--to", "/tmp/engine", "--no-shell-changes"]).is_err());
        assert!(parse_options(&["--shells"]).is_err());
        assert!(parse_options(&["--shells", "--shells", "--to", "/tmp/engine"]).is_err());
        assert!(parse_options(&["--shells", "--to", "--no-shell-changes"]).is_err());
    }

    // Guards against a later install silently swapping the copy already installed.
    #[test]
    fn publishing_never_replaces_a_copy_already_installed_at_the_target() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("oneiron");
        publish(b"the first copy".as_slice(), &target, 0o755).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"the first copy");
        fs::set_permissions(&target, fs::Permissions::from_mode(0o711)).unwrap();
        publish(b"another copy".as_slice(), &target, 0o755).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"the first copy");
        #[cfg(unix)]
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o711
        );
    }
}
