//! One clock controller per (vault, whole world). The protected root belongs to the host,
//! never to the lead. Only this process's live intent can authorize a run; the durable
//! history is evidence for recovery and limits, not a work queue.

use core_base::fingerprint::file_hash;
use core_base::{Id, Purpose};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, DirBuilder, File};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

#[path = "native_record.rs"]
mod native_record;
#[allow(unused_imports)]
pub(crate) use native_record::{NativeState, NativeStep};

#[derive(Serialize)]
pub(crate) struct Request {
    pub(crate) session: String,
    pub(crate) call: String,
    pub(crate) lead: String,
    pub(crate) carrier: String,
    pub(crate) due_token: String,
    pub(crate) reason: String,
    pub(crate) prior_takes: u64,
    pub(crate) gap_s: u64,
    pub(crate) per_hour: u64,
    pub(crate) busy: bool,
}

#[derive(Serialize)]
pub(crate) struct Time {
    pub(crate) elapsed_ms: u64,
    pub(crate) wall_ms: u64,
    pub(crate) boot_id: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct StartEntry {
    pub(crate) requested: Option<String>,
    pub(crate) entry: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) default_reason: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Decision {
    Admit,
    Busy,
    Gap,
    Cap,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    vault: String,
    world: String,
    events: Vec<Value>,
    checksum: [u8; 32],
}

#[derive(Debug, PartialEq)]
enum Phase {
    Ready,
    Taking,
    Won,
    Started,
    Interrupted,
    Failed,
}

#[derive(Debug)]
pub(crate) struct Store {
    pub(super) dir: PathBuf,
    lock: File,
    journal: Journal,
    phase: Phase,
    room: Option<String>,
}

fn invalid() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "invalid clock journal or transition",
    )
}

fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or_else(invalid)
}

fn current_euid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: POSIX geteuid has no preconditions or side effects.
    unsafe { geteuid() }
}

pub(crate) fn create_dir(path: &Path) -> Result<bool> {
    let fresh = match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => true,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    let meta = fs::symlink_metadata(path)?;
    require(meta.is_dir() && meta.uid() == current_euid() && meta.mode() & 0o077 == 0)?;
    if fresh {
        File::open(path.parent().ok_or_else(invalid)?)?.sync_all()?;
    }
    Ok(fresh)
}

// The JSONL representation keeps the original whole-journal checksum on the
// same inode. This also detects losing an exact suffix of complete lines, or
// truncation to zero. Both data and attribute are synced before the one rename.
const HASH: &std::ffi::CStr = c"user.oneiron.clock";

#[cfg(target_os = "linux")]
fn save_checksum(file: &File, hash: &[u8; 32]) -> Result<()> {
    unsafe extern "C" {
        fn fsetxattr(
            fd: i32,
            name: *const std::ffi::c_char,
            value: *const u8,
            n: usize,
            flags: i32,
        ) -> i32;
    }
    // SAFETY: live descriptor, terminated attribute name and 32 readable bytes.
    let rc = unsafe {
        fsetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_ptr(),
            hash.len(),
            0,
        )
    };
    if rc < 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn save_checksum(_file: &File, _hash: &[u8; 32]) -> Result<()> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "clock journal requires Linux",
    ))
}

#[cfg(target_os = "linux")]
fn checksum(file: &File) -> Result<[u8; 32]> {
    unsafe extern "C" {
        fn fgetxattr(fd: i32, name: *const std::ffi::c_char, value: *mut u8, n: usize) -> isize;
    }
    let mut hash = [0; 32];
    // SAFETY: live descriptor and name, with room for the indicated bytes.
    let n = unsafe {
        fgetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_mut_ptr(),
            hash.len(),
        )
    };
    require(n == 32)?;
    Ok(hash)
}

#[cfg(not(target_os = "linux"))]
fn checksum(_file: &File) -> Result<[u8; 32]> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "clock journal requires Linux",
    ))
}

fn private_file(path: &Path) -> Result<File> {
    let meta = fs::symlink_metadata(path)?;
    require(
        meta.is_file()
            && meta.uid() == current_euid()
            && meta.mode() & 0o077 == 0
            && meta.nlink() == 1,
    )?;
    File::open(path)
}

pub(super) fn read_events(dir: &Path, vault: &str, world: &str) -> Result<Vec<Value>> {
    Ok(Journal::lines(dir, vault, world)?.events)
}

impl Journal {
    fn lines(dir: &Path, vault: &str, world: &str) -> Result<Self> {
        use std::io::{BufRead, BufReader};
        let file = private_file(&dir.join("events.jsonl"))?;
        let checksum = checksum(&file)?;
        let mut events = Vec::new();
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        while reader.read_line(&mut line)? != 0 {
            let event: Value = serde_json::from_str(&line)?;
            require(event["vault"] == vault && event["world"] == world)?;
            // The checksum covers values. Also reject changed encoding or a torn final newline.
            require(line.strip_suffix('\n') == Some(serde_json::to_string(&event)?.as_str()))?;
            events.push(event);
            line.clear();
        }
        require(checksum == file_hash(&serde_json::to_vec(&events)?))?;
        Ok(Self {
            vault: vault.into(),
            world: world.into(),
            events,
            checksum,
        })
    }
}

impl Store {
    #[allow(dead_code)]
    pub(crate) fn open(root: &Path, vault: &str, world: &str) -> Result<Self> {
        require(!vault.is_empty() && !world.is_empty())?;
        let key = Id::of(
            Purpose::new("clock.slot"),
            &[vault.as_bytes(), world.as_bytes()],
        );
        let dir = root.join(key.to_hex());
        Self::open_at(dir, vault, world, None)
    }

    #[allow(dead_code)]
    pub(crate) fn open_clock(root: &Path, vault: &str, world: &str, room: &str) -> Result<Self> {
        let dir = root.join(vault).join(world);
        Self::open_at(dir, vault, world, Some(room.into()))
    }

    fn open_at(dir: PathBuf, vault: &str, world: &str, room: Option<String>) -> Result<Self> {
        // The directory is both the stable lock inode and the establishment marker. Only
        // its creator may initialize; losing the published file never resets a budget.
        let fresh = create_dir(&dir)?;
        let lock = File::open(&dir)?;
        lock.try_lock()?;
        let journal = if fresh {
            Journal {
                vault: vault.into(),
                world: world.into(),
                events: Vec::new(),
                checksum: [0; 32],
            }
        } else if room.is_some() {
            Journal::lines(&dir, vault, world)?
        } else {
            let saved: Journal = serde_json::from_slice(&fs::read(dir.join("events.json"))?)?;
            require(saved.vault == vault && saved.world == world)?;
            require(saved.checksum == file_hash(&serde_json::to_vec(&saved.events)?))?;
            saved
        };
        let mut store = Self {
            dir,
            lock,
            journal,
            phase: Phase::Ready,
            room,
        };
        if fresh {
            store.publish()?;
        }
        store.phase = match store.last()["kind"].as_str() {
            None | Some("end" | "refused") => Phase::Ready,
            Some("uncertain") if store.last()["resolved"] == true => Phase::Ready,
            Some("intent" | "won" | "start" | "uncertain") => Phase::Interrupted,
            _ => return Err(invalid()),
        };
        Ok(store)
    }

    fn path(&self) -> PathBuf {
        self.dir.join(if self.room.is_some() {
            "events.jsonl"
        } else {
            "events.json"
        })
    }

    fn encode(&self) -> Result<Vec<u8>> {
        if self.room.is_none() {
            return Ok(serde_json::to_vec(&self.journal)?);
        }
        let mut bytes = Vec::new();
        for event in self.events() {
            serde_json::to_writer(&mut bytes, event)?;
            bytes.push(b'\n');
        }
        Ok(bytes)
    }

    pub(crate) fn slot(&self) -> Result<File> {
        self.lock.try_clone()
    }

    pub(crate) fn events(&self) -> &[Value] {
        &self.journal.events
    }

    fn clock_events(&self) -> impl Iterator<Item = &Value> {
        self.events().iter().rev().filter(|e| e["kind"] != "native")
    }

    fn phases(&self) -> impl Iterator<Item = &Value> {
        // Busy observations and native progress never advance the clock phase.
        self.clock_events().filter(|e| e["kind"] != "refused")
    }

    fn last(&self) -> &Value {
        self.phases().next().unwrap_or(&Value::Null)
    }

    pub(super) fn check(&mut self) -> Result<()> {
        // Never repair missing or damaged evidence from an in-memory copy. After an I/O
        // error (including a failed directory sync), require a fresh open and recovery.
        require(self.phase != Phase::Failed)?;
        let phase = std::mem::replace(&mut self.phase, Phase::Failed);
        if self.room.is_some() {
            let file = private_file(&self.path())?;
            require(checksum(&file)? == self.journal.checksum)?;
        }
        require(fs::read(self.path())? == self.encode()?)?;
        self.phase = phase;
        Ok(())
    }

    fn publish(&mut self) -> Result<()> {
        self.journal.checksum = file_hash(&serde_json::to_vec(self.events())?);
        let next = self.dir.join("events.next");
        if next.symlink_metadata().is_ok() {
            fs::remove_file(&next)?;
        }
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&next)?;
        file.write_all(&self.encode()?)?;
        if self.room.is_some() {
            save_checksum(&file, &self.journal.checksum)?;
        }
        file.sync_all()?;
        fs::rename(next, self.path())?;
        self.lock.sync_all()
    }

    fn stamp(&mut self, event: &mut Value) -> Result<()> {
        if let Some(room) = &self.room {
            event["vault"] = json!(self.journal.vault);
            event["world"] = json!(self.journal.world);
            event["room"] = json!(room);
            if event["kind"] == "refused" {
                event.as_object_mut().unwrap().remove("call");
                event.as_object_mut().unwrap().remove("session");
            } else if event["kind"] != "intent" && event["kind"] != "native" {
                for key in ["call", "lead", "carrier", "room"] {
                    event[key] = self.last()[key].clone();
                }
            }
        }
        Ok(())
    }

    fn append(&mut self, mut event: Value, phase: Phase) -> Result<()> {
        self.phase = Phase::Failed;
        self.stamp(&mut event)?;
        self.journal.events.push(event);
        if let Err(e) = self.publish() {
            self.journal.events.pop();
            return Err(e);
        }
        self.phase = phase;
        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) fn would_admit(&self, req: &Request, now: &Time) -> Result<bool> {
        Ok(self.block(req, now)?.is_none())
    }

    pub(crate) fn admit(&mut self, req: &Request, now: Time) -> Result<Decision> {
        self.admit_with(req, now, None)
    }

    pub(crate) fn admit_with(
        &mut self,
        req: &Request,
        now: Time,
        control: Option<(&str, u64)>,
    ) -> Result<Decision> {
        self.check()?;
        require(self.phase == Phase::Ready || (req.busy && self.phase == Phase::Started))?;
        require(!now.boot_id.is_empty())?;
        let mut event = serde_json::to_value(req)?;
        event["boot_id"] = json!(now.boot_id);
        event["elapsed_ms"] = json!(now.elapsed_ms);
        event["wall_ms"] = json!(now.wall_ms);
        if let Some(block) = self.block(req, &now)? {
            block.describe(&mut event);
            if !same_block(self.clock_events().next().unwrap_or(&Value::Null), &event) {
                let phase = std::mem::replace(&mut self.phase, Phase::Failed);
                self.append(event, phase)?;
            }
            return Ok(block.rule);
        }
        require(!req.session.is_empty() && !req.call.is_empty() && req.prior_takes < u64::MAX)?;
        let replay = self.events().iter().any(|e| {
            (e["kind"] == "intent" && (e["session"] == req.session || e["call"] == req.call))
                || (e["kind"] == "native" && e["step"]["call"] == req.call)
        });
        require(!replay)?;
        if let Some((revision, deadline)) = control {
            event["stop_revision"] = json!(revision);
            event["deadline_s"] = json!(deadline);
        }
        event["kind"] = json!("intent");
        self.append(event, Phase::Taking)?;
        Ok(Decision::Admit)
    }

    pub(crate) fn won(
        &mut self,
        session: &str,
        takes: u64,
        receipt: &str,
        reason: &str,
    ) -> Result<()> {
        self.check()?;
        let intent = self.last();
        require(self.phase == Phase::Taking && intent["session"] == session)?;
        require(takes.checked_sub(1) == intent["prior_takes"].as_u64())?;
        require(!receipt.is_empty() && !reason.is_empty())?;
        require(!self.events().iter().any(|e| e["receipt"] == receipt))?;
        let win = json!({"kind":"won", "session":session, "call":intent["call"],
            "takes":takes, "receipt":receipt, "reason":reason});
        self.append(win, Phase::Won)
    }

    pub(crate) fn start(&mut self, session: &str, now: Time) -> Result<()> {
        self.start_with(session, now, &StartEntry::default())
    }

    pub(crate) fn start_with(
        &mut self,
        session: &str,
        now: Time,
        choice: &StartEntry,
    ) -> Result<()> {
        self.check()?;
        require(self.phase == Phase::Won && self.last()["session"] == session)?;
        require(
            choice
                .default_reason
                .as_deref()
                .is_none_or(|r| matches!(r, "entry-not-listed" | "invalid-entry")),
        )?;
        let intent = self.phases().nth(1).ok_or_else(invalid)?;
        require(intent["boot_id"] == now.boot_id)?;
        require(now.elapsed_ms >= intent["elapsed_ms"].as_u64().ok_or_else(invalid)?)?;
        let mut start = self.last().clone();
        start["kind"] = json!("start");
        start["boot_id"] = json!(now.boot_id);
        start["elapsed_ms"] = json!(now.elapsed_ms);
        start["wall_ms"] = json!(now.wall_ms);
        start["requested"] = json!(choice.requested);
        start["entry"] = json!(choice.entry);
        start["model"] = json!(choice.model);
        start["default_reason"] = json!(choice.default_reason);
        self.append(start, Phase::Started)
    }

    /// Called after cleanup. The caller may attest "success" only after verifying the
    /// kept turn for this session as well as the harness exit.
    pub(crate) fn close(
        &mut self,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
    ) -> Result<()> {
        self.finish(session, outcome, code, signal, elapsed_ms, None)
    }

    pub(crate) fn finish(
        &mut self,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
        turn: Option<&str>,
    ) -> Result<()> {
        self.check()?;
        require(self.last()["session"] == session && !outcome.is_empty())?;
        require(outcome != "complete" || turn.is_some())?;
        let no_run = code.is_none() && signal.is_none() && elapsed_ms.is_none() && turn.is_none();
        require(match outcome {
            "no-take" => self.phase == Phase::Taking && no_run,
            "stopped-before-run" => matches!(self.phase, Phase::Won | Phase::Started) && no_run,
            "success" | "complete" => {
                self.phase == Phase::Started
                    && code == Some(0)
                    && signal.is_none()
                    && elapsed_ms.is_some()
            }
            _ => self.phase == Phase::Started && !(code.is_some() && signal.is_some()),
        })?;
        self.check_native_end(session, outcome, turn)?;
        let end = json!({"kind":"end", "session":session, "outcome":outcome,
            "code":code, "signal":signal, "elapsed_ms":elapsed_ms, "turn":turn});
        self.append(end, Phase::Ready)
    }

    pub(crate) fn recover(&mut self, takes: Option<u64>) -> Result<bool> {
        self.check()?;
        if self.phase == Phase::Ready {
            return Ok(true);
        }
        let last = self.last();
        let session = last["session"].as_str().ok_or_else(invalid)?.to_owned();
        let outcome = match last["kind"].as_str() {
            Some("intent" | "uncertain") => return self.reconcile(takes),
            Some("won") => "stopped-before-run",
            Some("start") => "unknown",
            _ => return Err(invalid()),
        };
        let end = json!({"kind":"end", "session":session, "outcome":outcome,
            "code":null, "signal":null, "elapsed_ms":null, "turn":null});
        self.append(end, Phase::Ready)?;
        Ok(true)
    }

    fn reconcile(&mut self, takes: Option<u64>) -> Result<bool> {
        let pending = self.last();
        let prior = pending["prior_takes"].as_u64().ok_or_else(invalid)?;
        // A newer mark rules out a resend. It says nothing about who won or ran.
        let resolved = takes.is_some_and(|count| count > prior);
        if !resolved && pending["kind"] == "uncertain" {
            return Ok(false);
        }
        let event = json!({"kind":"uncertain", "session":pending["session"],
            "call":pending["call"], "prior_takes":prior, "observed_takes":takes, "takes":takes,
            "resolved":resolved});
        self.append(
            event,
            if resolved {
                Phase::Ready
            } else {
                Phase::Interrupted
            },
        )?;
        Ok(resolved)
    }
}

const HOUR_MS: u64 = 3_600_000;

struct Block {
    rule: Decision,
    observed: u64,
    bound: u64,
    eligible_ms: Option<u64>,
}

impl Block {
    fn describe(&self, event: &mut Value) {
        event["kind"] = json!("refused");
        event["rule"] = json!(self.rule);
        // Gap is in milliseconds, cap counts the proposed start, busy counts occupants.
        event["observed"] = json!(self.observed);
        event["bound"] = json!(self.bound);
        event["eligible_ms"] = json!(self.eligible_ms);
    }
}

fn same_block(old: &Value, new: &Value) -> bool {
    // Poll time, observed value and speculative session/call names are not candidates.
    [
        "kind",
        "lead",
        "prior_takes",
        "due_token",
        "reason",
        "rule",
        "bound",
    ]
    .iter()
    .all(|key| old[*key] == new[*key])
}

impl Store {
    fn block(&self, req: &Request, now: &Time) -> Result<Option<Block>> {
        if req.busy {
            return Ok(Some(Block {
                rule: Decision::Busy,
                observed: 1,
                bound: 0,
                eligible_ms: None,
            }));
        }
        // Never subtract wall clocks. Across boots only this boot's uptime is proved.
        // Treat earlier starts as at boot zero, even if wall time jumped forward.
        let starts = self
            .events()
            .iter()
            .rev()
            .filter(|e| e["kind"] == "start")
            .map(|e| {
                if e["boot_id"] == now.boot_id {
                    e["elapsed_ms"].as_u64().unwrap()
                } else {
                    0
                }
            });
        let gap = req.gap_s.checked_mul(1000).ok_or_else(invalid)?;
        if let Some(last) = starts.clone().next() {
            let age = now.elapsed_ms.saturating_sub(last);
            if age < gap {
                return Ok(Some(Block {
                    rule: Decision::Gap,
                    observed: age,
                    bound: gap,
                    eligible_ms: last.checked_add(gap),
                }));
            }
        }
        let recent: Vec<_> = starts
            .filter(|s| now.elapsed_ms.saturating_sub(*s) < HOUR_MS)
            .collect();
        let proposed = recent.len() as u64 + 1;
        if proposed <= req.per_hour {
            return Ok(None);
        }
        // The cap-th newest must expire, even if a smaller cap was just installed.
        let eligible_ms = req
            .per_hour
            .checked_sub(1)
            .and_then(|i| recent.get(i as usize))
            .and_then(|s| s.checked_add(HOUR_MS));
        Ok(Some(Block {
            rule: Decision::Cap,
            observed: proposed,
            bound: req.per_hour,
            eligible_ms,
        }))
    }
}
