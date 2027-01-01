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

enum Request<'a> {
    Vault(home::Request<'a>),
    Shells {
        to: &'a str,
        from: Option<&'a str>,
        preview: bool,
    },
    Copy {
        to: &'a str,
        from: Option<&'a str>,
    },
}

fn parse<'a>(program: &str, args: &[&'a str]) -> Option<Request<'a>> {
    let (mut to, mut from, mut vault) = (None, None, None);
    let (mut shells, mut preview) = (false, false);
    let mut words = args.iter().copied();
    while let Some(flag) = words.next() {
        let mut value = || words.next().filter(|arg| !arg.starts_with('-'));
        match flag {
            "--to" if to.is_none() => to = Some(value()?),
            "--from" if from.is_none() => from = Some(value()?),
            "--path" if vault.is_none() => vault = Some(value()?),
            "--shells" if !shells => shells = true,
            "--no-shell-changes" if !preview => preview = true,
            _ => return None,
        }
    }
    // An engine named alone selects a copy. Only the linked program can make a vault.
    match (program, to, from, vault, shells, preview) {
        (LINKED, None, None, None, false, _) | (LINKED, _, None, Some(_), false, _) => {
            Some(Request::Vault(home::Request {
                engine: to,
                vault,
                no_shell_changes: preview,
            }))
        }
        (_, Some(to), _, None, true, _) => Some(Request::Shells { to, from, preview }),
        (_, Some(to), _, None, false, false) => Some(Request::Copy { to, from }),
        _ => None,
    }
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
    let (to, from) = match parse(program, args) {
        Some(Request::Vault(request)) => return home::run(request, make),
        Some(Request::Shells { to, from, preview }) => return shells::run(to, from, preview),
        Some(Request::Copy { to, from }) => (to, from),
        None => return usage(program),
    };
    match install(Path::new(to), from) {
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
