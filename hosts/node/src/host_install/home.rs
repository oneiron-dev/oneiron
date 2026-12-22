//! `oneiron host init` that names no engine, or names a vault: the whole setup in one foreground
//! run. The program goes into the engine home, new shells find it there, the vault is made when
//! there is none, and its login job is left for launchd.
//!
//! Every place is looked at before the first write, and nothing that stands is replaced: a run
//! again keeps the program, the startup files, the vault and its job. Every vault of the user
//! runs the one program, so the one updater serves them all.

use super::{inspect, publish, shells};
use crate::door::door_in;
use crate::launchd;
use crate::program::unit;
use anyhow::{Context, Error, Result, ensure};
use std::fs::{self, File};
use std::io::{self, ErrorKind, IsTerminal};
use std::os::fd::AsFd;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

/// The engine home in HOME, when none is named.
const ENGINE_HOME: &str = ".oneiron";
/// The vault's folder in the engine home, when none is named.
const DEFAULT_VAULT: &str = "default";
/// The user's own login jobs, in HOME.
const LAUNCH_AGENTS: &str = "Library/LaunchAgents";
/// The folders in HOME that macOS keeps for synced files: iCloud Drive, and every other provider
/// (Dropbox, Google Drive, OneDrive).
const SYNCED: [&str; 2] = ["Library/Mobile Documents", "Library/CloudStorage"];
/// iCloud Drive in HOME. With "Desktop & Documents Folders" on, it syncs those two folders of HOME
/// as well: each stays where it is, and a link of its name in here leads to it.
const ICLOUD_DRIVE: &str = "Library/Mobile Documents/com~apple~CloudDocs";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Request<'a> {
    engine: Option<&'a str>,
    vault: Option<&'a str>,
    no_shell_changes: bool,
}

/// The words of this form, or `None` for any other: those are the copy's, and its usage error.
pub(super) fn parse<'a>(args: &[&'a str]) -> Option<Request<'a>> {
    let mut request = Request::default();
    let mut index = 0;
    while index < args.len() {
        match args[index] {
            "--to" => super::take_value(args, &mut index, &mut request.engine),
            "--path" => super::take_value(args, &mut index, &mut request.vault),
            "--no-shell-changes" => super::take_flag(&mut index, &mut request.no_shell_changes),
            _ => Err(()),
        }
        .ok()?;
    }
    // An engine named alone asks for one copy of the program and nothing else.
    (request.engine.is_none() || request.vault.is_some()).then_some(request)
}

/// Runs the setup. `make` makes the vault in its two folders, hands its kit to the caller and
/// answers the line that names it.
pub(super) fn run(
    request: Request<'_>,
    make: impl FnOnce(&str, &str) -> Result<String, ExitCode>,
) -> ExitCode {
    let setup = match Setup::check(&request) {
        Ok(setup) => setup,
        Err(error) => return failed(&error),
    };
    let installed = shells::run(&setup.engine, None, request.no_shell_changes);
    if installed != ExitCode::SUCCESS {
        return installed;
    }
    let vault = match setup.found {
        Found::Nothing => match make(&setup.data, &setup.keys) {
            Ok(made) => made,
            Err(code) => return code,
        },
        Found::Vault => format!("kept the vault {}", setup.vault.display()),
        Found::Serving => format!("kept the vault {}, a host serves it", setup.vault.display()),
    };
    if let Err(error) = setup.job.leave(setup.found) {
        return failed(&error);
    }
    let said = format!("{vault}\n{}", setup.job.file.display());
    // The output of a preview is the two shells' lines alone, for the caller to source.
    if request.no_shell_changes {
        eprintln!("{said}");
    } else {
        println!("{said}");
    }
    ExitCode::SUCCESS
}

fn failed(error: &Error) -> ExitCode {
    eprintln!("host init: {error:#}");
    ExitCode::FAILURE
}

/// What one run leaves, checked and not yet written.
struct Setup {
    engine: String,
    vault: PathBuf,
    data: String,
    keys: String,
    found: Found,
    job: LoginJob,
}

impl Setup {
    fn check(request: &Request<'_>) -> Result<Self> {
        let home = Home::of_this_user()?;
        let engine = match request.engine {
            Some(named) => absolute(named)?,
            None => home.spelled.join(ENGINE_HOME),
        };
        let vault = match request.vault {
            Some(named) => absolute(named)?,
            None => engine.join(DEFAULT_VAULT),
        };
        let bin = home.local(&engine.join("bin"), "bin directory")?;
        let vault = home.local(&vault, "vault folder")?;
        let data = text(home.local(&vault.join("data"), "data folder")?)?;
        let keys = text(home.local(&vault.join("keys"), "keys folder")?)?;
        let found = look(&vault, Path::new(&data), Path::new(&keys))?;
        if found == Found::Nothing {
            kit_reaches_the_caller()?;
        }
        let job = LoginJob::of(&home, text(bin.join("oneiron"))?, &vault, &data, &keys)?;
        Ok(Self {
            engine: text(engine)?,
            vault,
            data,
            keys,
            found,
            job,
        })
    }
}

fn absolute(named: &str) -> Result<PathBuf> {
    let path = shells::resolve_engine_home(named).map_err(Error::msg)?;
    Ok(PathBuf::from(path))
}

fn text(path: PathBuf) -> Result<String> {
    path.into_os_string()
        .into_string()
        .map_err(|path| Error::msg(format!("{} is not valid UTF-8", path.display())))
}

/// HOME as the user spells it, and where that is.
struct Home {
    spelled: PathBuf,
    real: PathBuf,
}

impl Home {
    fn of_this_user() -> Result<Self> {
        let home = std::env::var_os("HOME");
        let (spelled, real) = shells::validate_home(home).map_err(Error::msg)?;
        Ok(Self { spelled, real })
    }

    /// The folder that `path` names, spelled under HOME with the links inside HOME followed. It
    /// must lie inside HOME, on HOME's own disk and in no synced folder.
    fn local(&self, path: &Path, what: &str) -> Result<PathBuf> {
        let clean = shells::clean_absolute_path(path, what).map_err(Error::msg)?;
        let real = shells::resolve_in_home(&self.real, &clean, what).map_err(Error::msg)?;
        let inside = real.strip_prefix(&self.real)?;
        let named = path.display();
        ensure!(
            !inside.as_os_str().is_empty(),
            "{what} {named} is HOME itself"
        );
        ensure!(
            !SYNCED.iter().any(|root| inside.starts_with(root)) && !self.icloud_syncs(&real)?,
            "{what} {named} is in a synced folder"
        );
        let standing = real.ancestors().find(|folder| folder.exists());
        let disk = fs::metadata(standing.unwrap_or(&self.real))?.dev();
        ensure!(
            disk == fs::metadata(&self.real)?.dev(),
            "{what} {named} is not on the disk of HOME"
        );
        Ok(self.spelled.join(inside))
    }

    /// True when `real` is in the Desktop or the Documents folder of HOME, and iCloud Drive syncs
    /// that folder where it stands.
    fn icloud_syncs(&self, real: &Path) -> Result<bool> {
        let drive = self.real.join(ICLOUD_DRIVE);
        let resolve = |path: &Path| shells::resolve_in_home(&self.real, path, "folder").ok();
        for name in ["Desktop", "Documents"] {
            let own = resolve(&self.real.join(name));
            if !own.as_ref().is_some_and(|own| real.starts_with(own)) {
                continue;
            }
            let entry = drive.join(name);
            // A link is read, not followed: the folder it leads to may not be made yet.
            let leads = match fs::read_link(&entry) {
                Ok(link) => drive.join(link),
                // Nobody can tell where it leads, so the place may be a synced one.
                Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                    return Err(error).with_context(|| format!("cannot read {}", entry.display()));
                }
                Err(_) => entry,
            };
            if resolve(&leads) == own {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    /// No vault, and nothing else either: the one case in which a vault is made.
    Nothing,
    /// A whole vault that no host holds.
    Vault,
    /// A whole vault, and a host that answers at its door.
    Serving,
}

/// What the vault's folder holds. Part of a vault, or anything that is no vault, is refused.
fn look(vault: &Path, data: &Path, keys: &Path) -> Result<Found> {
    let (some_data, some_keys) = (holds_beside(data, &[])?, holds_beside(keys, &[])?);
    if !some_data && !some_keys && !holds_beside(vault, &["data", "keys"])? {
        return Ok(Found::Nothing);
    }
    if some_data && some_keys && UnixStream::connect(door_in(keys)).is_ok() {
        return Ok(Found::Serving);
    }
    unit::validate(data, keys).with_context(|| {
        let folder = vault.display();
        format!("{folder} is not empty and holds no vault that opens; it stays as it is")
    })?;
    Ok(Found::Vault)
}

/// True when `folder` holds an entry beside those named. One that is not there holds none.
fn holds_beside(folder: &Path, named: &[&str]) -> Result<bool> {
    let entries = match fs::read_dir(folder) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        entries => entries.with_context(|| format!("cannot look into {}", folder.display()))?,
    };
    for entry in entries {
        let name = entry?.file_name();
        if !named.iter().any(|known| name == *known) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The kit of a new vault is told once, on the standard error. A terminal or a pipe hands it to
/// the caller; a file would keep it as a log, and the null device would lose it.
fn kit_reaches_the_caller() -> Result<()> {
    let stderr = io::stderr();
    let kind = File::from(stderr.as_fd().try_clone_to_owned()?)
        .metadata()?
        .file_type();
    ensure!(
        stderr.is_terminal() || kind.is_fifo() || kind.is_socket(),
        "a new vault's recovery kit is told once, on the standard error: \
         make that a terminal or a pipe (no vault was made)"
    );
    Ok(())
}

/// The job that starts one vault's host at login, or at the first call to one of its doors.
struct LoginJob {
    file: PathBuf,
    plist: String,
    stands: bool,
}

impl LoginJob {
    fn of(home: &Home, program: String, vault: &Path, data: &str, keys: &str) -> Result<Self> {
        let name = vault.file_name().context("the vault folder has no name")?;
        let label = format!("dev.oneiron.engine.{}", text(name.into())?);
        let seats = text(vault.join("seats-door"))?;
        let plist = launchd::unit_job(&label, &program, data, keys, &seats)
            .with_context(|| format!("no login job for the vault folder {}", vault.display()))?;
        let jobs = home.local(&home.spelled.join(LAUNCH_AGENTS), "folder of login jobs")?;
        let file = jobs.join(format!("{label}.plist"));
        let stands = inspect(&file)?.is_some();
        ensure!(
            !stands || starts_the_same(&file, &plist)?,
            "{} starts something else and stays as it is: \
             give the vault folder another name, or move that file away",
            file.display()
        );
        Ok(Self {
            file,
            plist,
            stands,
        })
    }

    fn leave(&self, found: Found) -> Result<()> {
        if !self.stands {
            let jobs = self.file.parent().context("missing folder")?;
            fs::create_dir_all(jobs)?;
            publish(self.plist.as_bytes(), &self.file, 0o600)
                .with_context(|| format!("cannot write {}", self.file.display()))?;
        }
        // launchd binds the doors of a job it takes: never under a host that serves them.
        if cfg!(target_os = "macos") && found != Found::Serving {
            enrol(&self.file)?;
        }
        Ok(())
    }
}

/// True when the job in `file` has the label, the arguments and the doors of `plist`. Whatever
/// else its user changed there (its limits, its start at login) is his, and stays.
fn starts_the_same(file: &Path, plist: &str) -> Result<bool> {
    fn start(plist: &str) -> Option<&str> {
        let from = plist.find("<key>Label</key>")?;
        let to = plist.find("<key>RunAtLoad</key>")?;
        plist.get(from..to)
    }
    if !fs::symlink_metadata(file)?.is_file() {
        return Ok(false);
    }
    let standing = fs::read(file)?;
    Ok(start(&String::from_utf8_lossy(&standing)) == start(plist))
}

/// Hands the job to launchd in the login session of its owner; its file alone waits for the next
/// login.
fn enrol(file: &Path) -> Result<()> {
    let session = format!("gui/{}", fs::metadata(file)?.uid());
    let taken = Command::new("/bin/launchctl")
        .args(["bootstrap", &session])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()
        .context("cannot run launchctl")?;
    ensure!(
        taken.success(),
        "launchd did not take {} now ({taken}); it reads it at the next login",
        file.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_forms_that_choose_a_vault_are_read_here() {
        let request = |engine, vault, no_shell_changes| {
            Some(Request {
                engine,
                vault,
                no_shell_changes,
            })
        };
        assert_eq!(parse(&[]), request(None, None, false));
        assert_eq!(parse(&["--no-shell-changes"]), request(None, None, true));
        assert_eq!(parse(&["--path", "v"]), request(None, Some("v"), false));
        assert_eq!(
            parse(&["--path", "v", "--no-shell-changes", "--to", "e"]),
            request(Some("e"), Some("v"), true)
        );
        for other in [
            &["--to", "e"][..],
            &["--to", "e", "--no-shell-changes"],
            &["--path"],
            &["--path", "--no-shell-changes"],
            &["--path", "v", "--path", "w"],
            &["--path", "v", "--from", "r"],
            &["--path", "v", "--shells"],
            &["--no-shell-changes", "--no-shell-changes"],
            &["v"],
        ] {
            assert_eq!(parse(other), None, "{other:?}");
        }
    }

    #[test]
    fn a_job_is_the_same_by_what_it_starts() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("job.plist");
        let job = |data| launchd::unit_job("dev.oneiron.engine.v", "/e", data, "/k", "/s").unwrap();
        let plist = job("/d");
        assert!(plist.contains("<string>--unit</string>"));
        let quiet = plist.replace(
            "<key>RunAtLoad</key><true/>",
            "<key>RunAtLoad</key><false/>",
        );
        assert_ne!(quiet, plist);
        for (standing, same) in [
            (plist.clone(), true),
            (quiet, true),
            (job("/other"), false),
            (
                plist.replace("        <string>--unit</string>\n", ""),
                false,
            ),
            (String::new(), false),
        ] {
            fs::write(&file, &standing).unwrap();
            assert_eq!(starts_the_same(&file, &plist).unwrap(), same, "{standing}");
        }
        assert!(!starts_the_same(folder.path(), &plist).unwrap());
    }
}
