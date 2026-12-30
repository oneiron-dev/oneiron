//! Single multi-resident supervisor (`oneiron host clock --all [DIR]`): watches a protected
//! profile directory and runs one `oneiron host clock <profile>` child per valid `*.json` file.

use super::lanes::{self, LANE_KILL_AFTER};
use super::{
    ClockError, ClockResult, check_ancestors, current_euid, profile_io_err, stopping, valid,
};
use core_base::fingerprint::file_hash;
use serde_json::json;
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::thread;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const STOP_POLL: Duration = Duration::from_millis(50);
const SHUTDOWN_GRACE: Duration = Duration::from_secs(60);
const LOCK_FILE: &str = ".supervisor.lock";

pub(super) struct SupervisorLock(File);

impl Drop for SupervisorLock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WantedResident {
    path: PathBuf,
    fingerprint: [u8; 32],
}

#[derive(Default)]
struct Scan {
    wanted: BTreeMap<String, WantedResident>,
    skipped: BTreeMap<String, &'static str>,
}

struct RunningResident {
    child: Child,
    fingerprint: [u8; 32],
    restarts: u32,
    stopping_since: Option<Instant>,
    relaunch: bool,
}

struct WaitingResident {
    restarts: u32,
    at: Instant,
    fingerprint: [u8; 32],
}

#[derive(Default)]
struct TrackedState {
    waiting: BTreeMap<String, WaitingResident>,
    refused: BTreeMap<String, [u8; 32]>,
    skipped: BTreeMap<String, &'static str>,
}

impl TrackedState {
    fn retain_matching(&mut self, wanted: &BTreeMap<String, WantedResident>) {
        self.waiting.retain(|name, wait| {
            wanted
                .get(name)
                .is_some_and(|cur| cur.fingerprint == wait.fingerprint)
        });
        self.refused
            .retain(|name, fp| wanted.get(name).is_some_and(|cur| cur.fingerprint == *fp));
    }

    fn is_refused(&self, name: &str, fingerprint: &[u8; 32]) -> bool {
        self.refused.get(name) == Some(fingerprint)
    }
}

pub(super) fn validate_dir(dir: &Path) -> ClockResult<PathBuf> {
    valid(!dir.as_os_str().is_empty())?;
    let meta = fs::symlink_metadata(dir).map_err(profile_io_err)?;
    valid(!meta.file_type().is_symlink() && meta.is_dir())?;
    valid(meta.uid() == current_euid() && meta.mode() & 0o022 == 0)?;
    let canon = dir.canonicalize().map_err(profile_io_err)?;
    check_ancestors(&canon, ClockError::InvalidProfile)?;
    Ok(canon)
}

pub(super) fn acquire_lock(dir: &Path) -> ClockResult<SupervisorLock> {
    let lock_path = dir.join(LOCK_FILE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&lock_path)
        .map_err(|e| {
            if e.raw_os_error() == Some(libc::ELOOP) {
                ClockError::InvalidProfile
            } else {
                ClockError::Unavailable
            }
        })?;
    let meta = file.metadata().map_err(|_| ClockError::Unavailable)?;
    if !meta.is_file() || meta.uid() != current_euid() {
        return Err(ClockError::InvalidProfile);
    }
    let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
    match file.try_lock() {
        Ok(()) => Ok(SupervisorLock(file)),
        Err(TryLockError::WouldBlock) => Err(ClockError::Busy),
        Err(TryLockError::Error(_)) => Err(ClockError::Unavailable),
    }
}

fn scan_dir(dir: &Path) -> ClockResult<Scan> {
    let euid = current_euid();
    let mut scan = Scan::default();
    let entries = fs::read_dir(dir).map_err(|_| ClockError::Unavailable)?;
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        let path = dir.join(name);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            scan.skipped.insert(name.to_owned(), "symlink");
            continue;
        }
        if !meta.is_file() {
            scan.skipped.insert(name.to_owned(), "not_regular_file");
            continue;
        }
        if meta.uid() != euid {
            scan.skipped.insert(name.to_owned(), "wrong_owner");
            continue;
        }
        if meta.mode() & 0o077 != 0 {
            scan.skipped.insert(name.to_owned(), "unsafe_permissions");
            continue;
        }
        let Ok(bytes) = fs::read(&path) else {
            scan.skipped.insert(name.to_owned(), "unreadable");
            continue;
        };
        scan.wanted.insert(
            name.to_owned(),
            WantedResident {
                path,
                fingerprint: file_hash(&bytes),
            },
        );
    }
    Ok(scan)
}

fn stop_or_kill(res: &mut RunningResident) {
    let since = res.stopping_since.get_or_insert_with(Instant::now);
    if since.elapsed() >= LANE_KILL_AFTER {
        let _ = res.child.kill();
    } else {
        lanes::terminate(&res.child);
    }
}

fn reap_ended(
    running: &mut BTreeMap<String, RunningResident>,
    wanted: &BTreeMap<String, WantedResident>,
    state: &mut TrackedState,
) {
    let mut ended: Vec<(String, ExitStatus)> = Vec::new();
    for (name, res) in running.iter_mut() {
        if let Ok(Some(status)) = res.child.try_wait() {
            ended.push((name.clone(), status));
        }
    }
    for (name, status) in ended {
        let Some(res) = running.remove(&name) else {
            continue;
        };
        if !wanted.contains_key(&name) {
            eprintln!(
                "{}",
                json!({"clock": "resident.ended", "profile": name, "code": status.code()})
            );
        } else if res.relaunch {
            eprintln!(
                "{}",
                json!({"clock": "resident.ended", "profile": name, "code": status.code(), "reloading": true})
            );
            state.waiting.remove(&name);
            state.refused.remove(&name);
        } else if status.code() == Some(2) {
            state.refused.insert(name.clone(), res.fingerprint);
            eprintln!(
                "{}",
                json!({"clock": "resident.refused", "profile": name, "code": 2})
            );
        } else {
            eprintln!(
                "{}",
                json!({"clock": "resident.ended", "profile": name, "code": status.code()})
            );
            state.waiting.insert(
                name,
                WaitingResident {
                    restarts: res.restarts,
                    at: Instant::now(),
                    fingerprint: res.fingerprint,
                },
            );
        }
    }
}

/// Supervises every valid `*.json` resident profile inside `dir` until `SIGTERM`/`SIGINT`.
pub(super) fn serve_all(dir: &Path) -> ClockResult<()> {
    let canon = validate_dir(dir)?;
    let _lock = acquire_lock(&canon)?;
    let program = std::env::current_exe()?;
    let mut running: BTreeMap<String, RunningResident> = BTreeMap::new();
    let mut state = TrackedState::default();

    while !stopping() {
        let scan = scan_dir(&canon)?;
        for (name, reason) in &scan.skipped {
            if state.skipped.get(name) != Some(reason) {
                eprintln!(
                    "{}",
                    json!({"clock": "resident.skipped", "profile": name, "reason": reason})
                );
            }
        }
        state.skipped = scan.skipped;

        // Reap children that already exited before deciding stops and spawns.
        reap_ended(&mut running, &scan.wanted, &mut state);

        // Stop removed residents and reload edited residents.
        for (name, res) in running.iter_mut() {
            match scan.wanted.get(name) {
                Some(w) if w.fingerprint == res.fingerprint => {}
                Some(_) => {
                    if res.stopping_since.is_none() {
                        eprintln!(
                            "{}",
                            json!({"clock": "resident.reloading", "profile": name, "pid": res.child.id()})
                        );
                    }
                    res.relaunch = true;
                    stop_or_kill(res);
                }
                None => {
                    res.relaunch = false;
                    stop_or_kill(res);
                }
            }
        }

        // Clear waiting/refused entries for removed or edited profiles.
        state.retain_matching(&scan.wanted);

        // Spawn newly added, edited-after-reap, or backoff-ready residents.
        for (name, w) in &scan.wanted {
            if running.contains_key(name) || state.is_refused(name, &w.fingerprint) {
                continue;
            }
            let restarts = match state.waiting.get(name) {
                Some(wait) if wait.at.elapsed() < lanes::pause(wait.restarts) => continue,
                Some(wait) => wait.restarts + 1,
                None => 0,
            };
            match lanes::start(&program, &w.path) {
                Ok(child) => {
                    state.waiting.remove(name);
                    eprintln!(
                        "{}",
                        json!({"clock": "resident.started", "profile": name, "pid": child.id()})
                    );
                    running.insert(
                        name.clone(),
                        RunningResident {
                            child,
                            fingerprint: w.fingerprint,
                            restarts,
                            stopping_since: None,
                            relaunch: false,
                        },
                    );
                }
                Err(_) => {
                    state.waiting.insert(
                        name.clone(),
                        WaitingResident {
                            restarts,
                            at: Instant::now(),
                            fingerprint: w.fingerprint,
                        },
                    );
                }
            }
        }

        reap_ended(&mut running, &scan.wanted, &mut state);

        let tick = Instant::now();
        while !stopping() && tick.elapsed() < POLL_INTERVAL {
            thread::sleep(STOP_POLL);
        }
    }

    for res in running.values() {
        lanes::terminate(&res.child);
    }
    let asked = Instant::now();
    while !running.is_empty() && asked.elapsed() < SHUTDOWN_GRACE {
        running.retain(|_, res| !matches!(res.child.try_wait(), Ok(Some(_))));
        if !running.is_empty() {
            thread::sleep(STOP_POLL);
        }
    }
    for res in running.values_mut() {
        let _ = res.child.kill();
        let _ = res.child.wait();
    }
    drop(_lock);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supervisor_directory_validation_lock_and_fingerprint_change() {
        let root = tempfile::Builder::new()
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();

        // Missing directory -> InvalidProfile.
        assert_eq!(
            validate_dir(&root.path().join("missing")),
            Err(ClockError::InvalidProfile)
        );

        // Regular file -> InvalidProfile.
        let file = root.path().join("not-a-dir");
        fs::write(&file, "").unwrap();
        assert_eq!(validate_dir(&file), Err(ClockError::InvalidProfile));

        // Real 0700 directory -> valid.
        let dir = root.path().join("profiles");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let canon = validate_dir(&dir).unwrap();
        assert_eq!(canon, dir.canonicalize().unwrap());

        // Symlink to directory -> InvalidProfile.
        let link = root.path().join("profiles-link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert_eq!(validate_dir(&link), Err(ClockError::InvalidProfile));

        // Group-writable or world-writable directory -> InvalidProfile.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o770)).unwrap();
        assert_eq!(validate_dir(&dir), Err(ClockError::InvalidProfile));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o707)).unwrap();
        assert_eq!(validate_dir(&dir), Err(ClockError::InvalidProfile));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();

        // Exclusive non-blocking flock: second acquisition returns Busy; dropping releases it.
        let lock = acquire_lock(&canon).unwrap();
        let lock_mode = fs::metadata(canon.join(LOCK_FILE))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(lock_mode, 0o600);
        assert!(matches!(acquire_lock(&canon), Err(ClockError::Busy)));
        drop(lock);
        let _lock2 = acquire_lock(&canon).unwrap();

        // Scanning skips dotfiles, non-.json, symlinks, and mode & 0o077 != 0 without disturbing valid files.
        fs::write(canon.join(".tmp.json"), "{}").unwrap();
        fs::write(canon.join("ignored.json.disabled"), "{}").unwrap();
        let valid_path = canon.join("alpha.json");
        fs::write(&valid_path, r#"{"v":1}"#).unwrap();
        fs::set_permissions(&valid_path, fs::Permissions::from_mode(0o600)).unwrap();

        let wide_path = canon.join("wide.json");
        fs::write(&wide_path, "{}").unwrap();
        fs::set_permissions(&wide_path, fs::Permissions::from_mode(0o640)).unwrap();

        let sym_path = canon.join("sym.json");
        std::os::unix::fs::symlink(&valid_path, &sym_path).unwrap();

        let scan1 = scan_dir(&canon).unwrap();
        assert_eq!(scan1.wanted.len(), 1);
        assert!(scan1.wanted.contains_key("alpha.json"));
        assert_eq!(scan1.skipped.get("wide.json"), Some(&"unsafe_permissions"));
        assert_eq!(scan1.skipped.get("sym.json"), Some(&"symlink"));
        assert!(!scan1.skipped.contains_key(".tmp.json"));
        assert!(!scan1.skipped.contains_key("ignored.json.disabled"));

        // Refusal tracks exact fingerprint and clears automatically when file content changes.
        let fp1 = scan1.wanted["alpha.json"].fingerprint;
        let mut state = TrackedState::default();
        state.refused.insert("alpha.json".to_owned(), fp1);
        state.retain_matching(&scan1.wanted);
        assert!(state.is_refused("alpha.json", &fp1));

        fs::write(&valid_path, r#"{"v":2}"#).unwrap();
        fs::set_permissions(&valid_path, fs::Permissions::from_mode(0o600)).unwrap();
        let scan2 = scan_dir(&canon).unwrap();
        let fp2 = scan2.wanted["alpha.json"].fingerprint;
        assert_ne!(fp1, fp2);
        state.retain_matching(&scan2.wanted);
        assert!(!state.is_refused("alpha.json", &fp2));
        assert!(state.refused.is_empty());
    }
}
