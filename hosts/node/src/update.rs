//! The installation updater and update mode, factored into six submodules:
//! - [`policy`]: `$HOME/.oneiron/update-mode.json`, pin/unpin, and read-only policy selection.
//! - [`record`]: a release record, and the program file that hashes to what it names.
//! - [`place`]: safe exclusive staging, retire-before-install placement, waiting-slot writes, and
//!   the replaced command, kept until the new one has answered and put back when it does not.
//! - [`first_run`]: the one bounded run that a release which replaces a command must answer.
//! - [`swap`]: draining the old program and starting its successor on host-held listeners.
//! - [`notice`]: rendering and reporting already-completed outcomes and paired metadata.
//!
//! `<program> host update` sets, pins, unpins and reports that mode, `--offer` offers a program
//! file that its release record names, and `--now` installs a waiting release. A pin holds the
//! installed version until `--unpin`. Then the mode from before the pin is back, and a release that
//! waited through the pin goes by that mode.
//! [`offer_verified`] preserves the legacy idle byte-only contract, and
//! [`offer_release`] pairs release identity, executable bytes, and supplied change metadata
//! atomically end-to-end.

mod first_run;
mod notice;
mod place;
mod policy;
mod record;
mod swap;

use serde_json::{Map, Value, json};
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The folder of the update that waits for `--now`, in the engine home.
const WAITING_DIR: &str = "update-waiting";
/// The name of the command, installed in `bin` and waiting in [`WAITING_DIR`].
const COMMAND: &str = "oneiron";
/// Beside the waiting command: `{"version": ..., "changes": [...], "executable_hash": ...}`.
const WAITING_VERSION: &str = "version.json";

/// Where a verified release's executable bytes are read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseSource {
    /// A verified executable file on disk (read only; never executed by the updater).
    Path(PathBuf),
    /// Verified executable bytes already held in memory.
    Bytes(Vec<u8>),
}

/// A verified release pairing its release identity (`version`), executable source, and supplied
/// change metadata as one value from supply through placement and notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedRelease {
    version: String,
    source: ReleaseSource,
    changes: Vec<String>,
}

impl VerifiedRelease {
    /// Pairs `version`, a verified executable at `executable`, and supplied `changes`.
    pub fn from_path(
        version: impl Into<String>,
        executable: impl Into<PathBuf>,
        changes: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            version: version.into(),
            source: ReleaseSource::Path(executable.into()),
            changes: changes.into_iter().map(Into::into).collect(),
        }
    }

    /// Pairs `version`, verified executable `bytes`, and supplied `changes`.
    pub fn from_bytes(
        version: impl Into<String>,
        bytes: impl Into<Vec<u8>>,
        changes: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        Self {
            version: version.into(),
            source: ReleaseSource::Bytes(bytes.into()),
            changes: changes.into_iter().map(Into::into).collect(),
        }
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn source(&self) -> &ReleaseSource {
        &self.source
    }

    pub fn changes(&self) -> &[String] {
        &self.changes
    }
}

/// The completed outcome of [`offer_release`], carrying the exact release metadata and rendered
/// notice of what actually completed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OfferOutcome {
    /// Placed at `$HOME/.oneiron/bin/oneiron`, with any stale waiting update retired.
    Installed {
        version: String,
        changes: Vec<String>,
        notice: String,
    },
    /// Kept waiting in `$HOME/.oneiron/update-waiting` for `host update --now`; the installed
    /// command was not changed.
    Waiting {
        version: String,
        changes: Vec<String>,
        notice: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WaitingMetadata {
    version: String,
    changes: Vec<String>,
    executable_hash: Option<String>,
}

impl WaitingMetadata {
    fn new(version: String, changes: Vec<String>, executable_hash: Option<String>) -> Self {
        Self {
            version,
            changes,
            executable_hash,
        }
    }
}

/// Runs `<program> host update` on the words after `host update`.
pub fn main(args: &[&str]) -> ExitCode {
    match args {
        ["--mode", value] => set_mode(value),
        ["--pin"] => pin(),
        ["--unpin"] => unpin(),
        ["--status"] => status(false),
        ["--status", "--json"] => status(true),
        ["--json", "--status"] => status(true),
        ["--now"] => now(),
        ["--offer", program, "--record", record] | ["--record", record, "--offer", program] => {
            offer(program, record)
        }
        _ => notice::report(notice::Outcome::Usage),
    }
}

fn set_mode(value: &str) -> ExitCode {
    match policy::set_mode(value) {
        Ok(mode) => notice::report(notice::Outcome::ModeSet(&mode)),
        Err(policy::ModeError::BadUsage(message)) => {
            notice::report(notice::Outcome::BadUsage(&message))
        }
        Err(policy::ModeError::Failed(message)) => {
            notice::report(notice::Outcome::Failed(&message))
        }
    }
}

fn pin() -> ExitCode {
    match policy::pin() {
        Ok(version) => notice::report(notice::Outcome::Pinned(&version)),
        Err(message) => notice::report(notice::Outcome::Failed(&message)),
    }
}

fn unpin() -> ExitCode {
    policy::engine_home()
        .and_then(|engine| end_pin(&engine))
        .unwrap_or_else(|message| notice::report(notice::Outcome::Failed(&message)))
}

/// Brings back the mode from before the pin and reports it, then hands on what waited through the
/// pin and reports that. Where no pin ended, what waits is left alone.
fn end_pin(engine: &Path) -> Result<ExitCode, String> {
    let unpinned = policy::unpin(engine)?;
    let told = notice::report(notice::Outcome::Unpinned(&unpinned.mode));
    let Some(held) = unpinned.held else {
        return Ok(told);
    };
    let handed = hand_on_waiting(engine, &held).map_err(|error| error.to_string())?;
    Ok(match handed {
        None => told,
        Some((policy::Selection::Automatic, meta)) => {
            notice::report(notice::Outcome::InstalledWaiting(&meta))
        }
        Some((policy::Selection::OnPress, meta)) => {
            notice::report(notice::Outcome::DeferredRelease(&meta))
        }
    })
}

fn status(as_json: bool) -> ExitCode {
    let engine = match policy::engine_home() {
        Ok(engine) => engine,
        Err(message) => return notice::report(notice::Outcome::Failed(&message)),
    };
    let (path, mode) = match policy::read_for_status(&engine) {
        Ok(found) => found,
        Err(message) => return notice::report(notice::Outcome::Failed(&message)),
    };
    let waiting = match read_waiting(&engine.join(WAITING_DIR)) {
        Ok(waiting) => waiting,
        Err(error) => return notice::report(notice::Outcome::Failed(&error.to_string())),
    };
    notice::report(notice::Outcome::Status {
        path: &path,
        mode: &mode,
        waiting: waiting.as_ref(),
        as_json,
    })
}

fn now() -> ExitCode {
    let engine = match policy::engine_home() {
        Ok(engine) => engine,
        Err(message) => return notice::report(notice::Outcome::Failed(&message)),
    };
    if let Err(message) = policy::select(&engine) {
        return notice::report(notice::Outcome::Failed(&message));
    }
    match press(&engine) {
        Ok(Some(meta)) => notice::report(notice::Outcome::InstalledWaiting(&meta)),
        Ok(None) => notice::report(notice::Outcome::NoWaitingUpdate),
        Err(error) => notice::report(notice::Outcome::Failed(&error.to_string())),
    }
}

/// Offers the program file `program` as the stored update mode says, when it hashes to what the
/// release record file `record_file` names, and reports what came of it. A file that does not is
/// refused before anything in the engine home is touched.
fn offer(program: &str, record_file: &str) -> ExitCode {
    let release = match record::verified(Path::new(program), Path::new(record_file)) {
        Ok(release) => release,
        Err(message) => return notice::report(notice::Outcome::Failed(&message)),
    };
    match offer_release(&release) {
        Ok(OfferOutcome::Installed {
            version, changes, ..
        }) => {
            let meta = WaitingMetadata::new(version, changes, None);
            notice::report(notice::Outcome::InstalledRelease(&meta))
        }
        Ok(OfferOutcome::Waiting {
            version, changes, ..
        }) => {
            let meta = WaitingMetadata::new(version, changes, None);
            notice::report(notice::Outcome::DeferredRelease(&meta))
        }
        Err(error) => notice::report(notice::Outcome::Failed(&error.to_string())),
    }
}

/// Offers this idle installation `executable`, a release of `version` already selected and
/// trusted, as the stored update mode says. Absent or `automatic`: it becomes the command
/// `$HOME/.oneiron/bin/oneiron` (a whole copy staged in that folder and renamed over the
/// command), and no update is left waiting. Where it replaces a command, it is run once in its
/// place: when that run fails or hangs, the command it replaced is put back and the error says
/// so. `on-press`: a user-only copy waits in `$HOME/.oneiron/update-waiting`, in place of any
/// update that waited before, until `host update --now` installs it by the same rule; it is not
/// run before. A pin, a damaged mode file and one that cannot be read refuse it and change
/// nothing. The mode file is never written, and `executable` is only read.
pub fn offer_verified(version: &str, executable: &Path) -> io::Result<()> {
    let source = ReleaseSource::Path(executable.to_path_buf());
    offer_inner(version, &source, &[], false).map(|_| ())
}

/// Offers this idle installation a [`VerifiedRelease`], keeping its release identity, executable
/// bytes, and supplied change metadata atomically paired through `automatic` placement, deferred
/// `on-press` waiting state, waiting replacement, and `host update --now`. A pin refuses it and
/// keeps nothing of it: the host still holds the release, and offers it again after `--unpin`.
pub fn offer_release(release: &VerifiedRelease) -> io::Result<OfferOutcome> {
    offer_inner(&release.version, &release.source, &release.changes, true)
}

fn offer_inner(
    version: &str,
    source: &ReleaseSource,
    changes: &[String],
    require_non_empty_version: bool,
) -> io::Result<OfferOutcome> {
    let engine = policy::engine_home().map_err(io::Error::other)?;
    let selection = policy::select(&engine).map_err(io::Error::other)?;
    if require_non_empty_version && version.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "release version cannot be empty",
        ));
    }
    let reader = place::open_source(source)?;
    match selection {
        policy::Selection::Automatic => {
            let placed = place::install(&engine, reader)?;
            let meta = WaitingMetadata::new(version.to_string(), changes.to_vec(), None);
            stayed(&meta, placed)?;
            let notice = notice::render(notice::Outcome::InstalledRelease(&meta)).text;
            Ok(OfferOutcome::Installed {
                version: meta.version,
                changes: meta.changes,
                notice,
            })
        }
        policy::Selection::OnPress => {
            place::stage_waiting(&engine, reader, |hash| {
                waiting_metadata_json(version, changes, hash)
            })?;
            let meta = WaitingMetadata::new(version.to_string(), changes.to_vec(), None);
            let notice = notice::render(notice::Outcome::DeferredRelease(&meta)).text;
            Ok(OfferOutcome::Waiting {
                version: meta.version,
                changes: meta.changes,
                notice,
            })
        }
    }
}

fn press(engine: &Path) -> io::Result<Option<WaitingMetadata>> {
    if !place::inspect_dir(engine)? {
        return Ok(None);
    }
    // Lock the stable directory, not either command (both names change during a press).
    // Read the waiting slot only under the lock, and keep it through any restart.
    let installation = std::fs::File::open(engine)?;
    installation.lock()?;
    let dir = engine.join(WAITING_DIR);
    let Some(meta) = read_waiting(&dir)? else {
        return Ok(None);
    };
    install_waiting(engine, &meta)?;
    Ok(Some(meta))
}

fn install_waiting(engine: &Path, meta: &WaitingMetadata) -> io::Result<()> {
    let placed = place::install_waiting(engine, meta.executable_hash.as_deref())?;
    stayed(meta, placed)
}

/// The release that waited through a pin to version `held`, and the mode it now goes by:
/// `automatic` installs it and `on-press` keeps it waiting for `--now`. Where the installed version
/// is not the one the pin held, `automatic` refuses it, and it waits on.
fn hand_on_waiting(
    engine: &Path,
    held: &str,
) -> io::Result<Option<(policy::Selection, WaitingMetadata)>> {
    let selection = policy::select(engine).map_err(io::Error::other)?;
    let Some(meta) = read_waiting(&engine.join(WAITING_DIR))? else {
        return Ok(None);
    };
    if selection == policy::Selection::Automatic {
        policy::check_installed(held).map_err(|cause| {
            let version = &meta.version;
            io::Error::other(format!(
                "waiting update {version} was held back: the pin held version {held}, but {cause}; \
                 `host update --now` installs it"
            ))
        })?;
        install_waiting(engine, &meta)?;
    }
    Ok(Some((selection, meta)))
}

/// A release that was rolled back is an error, and its message is the notice.
fn stayed(meta: &WaitingMetadata, placed: place::Placed) -> io::Result<()> {
    match placed {
        place::Placed::Installed => Ok(()),
        place::Placed::RolledBack(why) => {
            let outcome = notice::Outcome::RolledBack { meta, why: &why };
            Err(io::Error::other(notice::render(outcome).text))
        }
    }
}

fn waiting_metadata_json(version: &str, changes: &[String], executable_hash: &str) -> String {
    let value = if changes.is_empty() {
        json!({
            "version": version,
            "executable_hash": executable_hash,
        })
    } else {
        json!({
            "version": version,
            "changes": changes,
            "executable_hash": executable_hash,
        })
    };
    format!("{value}\n")
}

/// Reads and verifies the waiting release metadata in `dir`, or returns `Ok(None)` when no copy
/// waits there. A symlink or non-directory at `dir`, an unsafe file at `oneiron` or
/// `version.json`, unparseable metadata, or a byte hash mismatch is an error, never "no update
/// waiting".
fn read_waiting(dir: &Path) -> io::Result<Option<WaitingMetadata>> {
    if !place::inspect_dir(dir)? {
        return Ok(None);
    }
    let command = dir.join(COMMAND);
    if !place::inspect_regular_or_absent(&command, "cannot read waiting update")? {
        return Ok(None);
    }
    let path = dir.join(WAITING_VERSION);
    place::inspect_regular_file(&path, "cannot read waiting update version")?;
    let bytes = std::fs::read(&path)
        .map_err(|error| place::at(&path, "cannot read waiting update version", error))?;
    let meta = parse_waiting_metadata(&bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("cannot parse waiting update version {}", path.display()),
        )
    })?;
    if let Some(expected) = meta.executable_hash.as_deref() {
        let actual = place::hash_file(&command, "cannot read waiting update")?;
        if actual != expected {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "waiting update bytes at {} do not match waiting metadata",
                    command.display()
                ),
            ));
        }
    }
    Ok(Some(meta))
}

fn parse_waiting_metadata(bytes: &[u8]) -> Result<WaitingMetadata, String> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("invalid JSON: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "waiting metadata is not a JSON object".to_string())?;
    let version = object
        .get("version")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing or non-string version".to_string())?
        .to_string();
    let changes = parse_waiting_changes(object)?;
    let executable_hash = parse_waiting_hash(object)?;
    Ok(WaitingMetadata::new(version, changes, executable_hash))
}

fn parse_waiting_changes(object: &Map<String, Value>) -> Result<Vec<String>, String> {
    let Some(raw) = object.get("changes") else {
        return Ok(Vec::new());
    };
    if raw.is_null() {
        return Ok(Vec::new());
    }
    let items = raw
        .as_array()
        .ok_or_else(|| "changes is not a JSON array".to_string())?;
    items
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| "changes entry is not a string".to_string())
        })
        .collect()
}

fn parse_waiting_hash(object: &Map<String, Value>) -> Result<Option<String>, String> {
    let Some(raw) = object.get("executable_hash") else {
        return Ok(None);
    };
    let hash = raw
        .as_str()
        .filter(|text| !text.is_empty())
        .ok_or_else(|| "executable_hash must be a non-empty string".to_string())?;
    Ok(Some(hash.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_never_reports_installed_on_deferred_or_failed_outcomes() {
        let meta = WaitingMetadata::new(
            "2.0.0-b".to_string(),
            vec!["fix staging".to_string(), "pair metadata".to_string()],
            None,
        );

        let deferred = notice::render(notice::Outcome::DeferredRelease(&meta));
        assert!(!deferred.is_error);
        assert_eq!(deferred.exit, 0);
        assert!(!deferred.text.contains("installed"), "{}", deferred.text);
        assert!(deferred.text.contains("waiting update: 2.0.0-b"));
        assert!(deferred.text.contains("- fix staging"));
        assert!(deferred.text.contains("- pair metadata"));

        let failed = notice::render(notice::Outcome::Failed("update is pinned to version 0.0.1"));
        assert!(failed.is_error);
        assert_eq!(failed.exit, 1);
        assert!(!failed.text.contains("installed"), "{}", failed.text);
        assert!(failed.text.contains("pinned"));

        let installed = notice::render(notice::Outcome::InstalledWaiting(&meta));
        assert!(!installed.is_error);
        assert_eq!(installed.exit, 0);
        assert!(installed.text.contains("installed waiting update: 2.0.0-b"));
        assert!(installed.text.contains("- fix staging"));
        assert!(installed.text.contains("- pair metadata"));
    }

    #[test]
    fn a_rolled_back_notice_is_a_failure_that_names_the_restored_engine() {
        let meta = WaitingMetadata::new("2.0.0-b".to_string(), Vec::new(), None);
        let why = "its first run ended with exit status: 3";
        let rolled_back = notice::render(notice::Outcome::RolledBack { meta: &meta, why });
        assert!(rolled_back.is_error);
        assert_eq!(rolled_back.exit, 1);
        assert_eq!(
            rolled_back.text,
            "update 2.0.0-b was rolled back: its first run ended with exit status: 3; \
             the previous engine was restored"
        );
        assert!(!rolled_back.text.contains("installed"));
    }

    #[test]
    fn waiting_metadata_round_trips_and_rejects_damaged_fields() {
        let json_text = waiting_metadata_json(
            "3.1.0",
            &["first change".to_string(), "second change".to_string()],
            "abcd",
        );
        let parsed = parse_waiting_metadata(json_text.as_bytes()).unwrap();
        assert_eq!(parsed.version, "3.1.0");
        assert_eq!(parsed.changes, vec!["first change", "second change"]);
        assert_eq!(parsed.executable_hash.as_deref(), Some("abcd"));

        let legacy = parse_waiting_metadata(br#"{"version":"1.0.0"}"#).unwrap();
        assert_eq!(legacy.version, "1.0.0");
        assert!(legacy.changes.is_empty());
        assert_eq!(legacy.executable_hash, None);

        assert!(parse_waiting_metadata(br#"{"version":"1.0.0","changes":"bad"}"#).is_err());
        assert!(parse_waiting_metadata(br#"{"version":"1.0.0","changes":[123]}"#).is_err());
        assert!(parse_waiting_metadata(br#"{"version":"1.0.0","executable_hash":""}"#).is_err());
    }

    #[test]
    fn policy_select_distinguishes_absent_modes_pin_damaged_and_unreadable() {
        let dir = tempfile::tempdir().unwrap();
        let engine = dir.path().join(".oneiron");
        assert_eq!(
            policy::select(&engine).unwrap(),
            policy::Selection::Automatic
        );

        std::fs::create_dir_all(&engine).unwrap();
        let mode_file = engine.join(policy::MODE_FILE);
        std::fs::write(&mode_file, b"{\"mode\":\"on-press\"}\n").unwrap();
        assert_eq!(policy::select(&engine).unwrap(), policy::Selection::OnPress);

        std::fs::write(
            &mode_file,
            b"{\"mode\":\"pinned\",\"pinned_version\":\"0.0.1\",\"before_pin\":\"on-press\"}\n",
        )
        .unwrap();
        let err = policy::select(&engine).unwrap_err();
        assert!(err.contains("pinned to version 0.0.1"), "{err}");

        std::fs::write(&mode_file, b"{ bad json").unwrap();
        let err = policy::select(&engine).unwrap_err();
        assert!(err.contains("cannot parse"), "{err}");
    }
}
