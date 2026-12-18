//! Install one release without ever replacing the user's command. Only the updater replaces it.

use anyhow::{Context, Result, ensure};
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub(crate) fn main(args: &[&str]) -> ExitCode {
    let (to, from) = match args {
        ["--to", to, "--from", from] | ["--from", from, "--to", to] => (*to, Some(*from)),
        ["--to", to] => (*to, None),
        _ => return usage(),
    };
    if to.starts_with('-') || from.is_some_and(|name| name.starts_with('-')) {
        return usage();
    }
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

fn usage() -> ExitCode {
    eprintln!("expected: host init --to <dest-dir> [--from <release-file>]");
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
        publish(release, &command)?;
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

fn publish(release: File, command: &Path) -> Result<()> {
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| io::Error::other(e.to_string()))?;
    let temp = command.with_file_name(format!(".oneiron-init-{:x}", u128::from_ne_bytes(nonce)));
    let mut options = OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.write(true).create_new(true).open(&temp)?;
    // Close the writer before publication. A hard link, unlike rename, never replaces a winner.
    let result = stage(release, file).and_then(|()| fs::hard_link(&temp, command));
    let cleanup = fs::remove_file(&temp);
    match result {
        Err(e) if e.kind() == ErrorKind::AlreadyExists && installed(command)? => (),
        other => other?,
    }
    Ok(cleanup?)
}

fn stage(mut release: File, mut file: File) -> io::Result<()> {
    io::copy(&mut release, &mut file)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o755))?;
    }
    file.sync_all()
}
