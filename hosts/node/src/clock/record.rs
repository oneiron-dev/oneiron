//! One clock controller per (vault, whole world). The protected root belongs to the host,
//! never to the lead. Only this process's live intent can authorize a run; the durable
//! history is evidence for recovery and limits, not a work queue.

use core_base::fingerprint::file_hash;
use core_base::{Id, Purpose};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::{self, DirBuilder, File};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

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
    dir: PathBuf,
    lock: File,
    journal: Journal,
    phase: Phase,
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

impl Store {
    pub(crate) fn open(root: &Path, vault: &str, world: &str) -> Result<Self> {
        require(!vault.is_empty() && !world.is_empty())?;
        let key = Id::of(
            Purpose::new("clock.slot"),
            &[vault.as_bytes(), world.as_bytes()],
        );
        let dir = root.join(key.to_hex());
        // The directory is both the stable lock inode and the establishment marker. Only
        // its creator may initialize; losing the published file never resets a budget.
        let fresh = match DirBuilder::new().mode(0o700).create(&dir) {
            Ok(()) => true,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
            Err(e) => return Err(e),
        };
        let lock = File::open(&dir)?;
        lock.try_lock()?;
        let journal = if fresh {
            File::open(root)?.sync_all()?;
            Journal {
                vault: vault.into(),
                world: world.into(),
                events: Vec::new(),
                checksum: [0; 32],
            }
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

    pub(crate) fn slot(&self) -> Result<File> {
        self.lock.try_clone()
    }

    pub(crate) fn events(&self) -> &[Value] {
        &self.journal.events
    }

    fn last(&self) -> &Value {
        self.events().last().unwrap_or(&Value::Null)
    }

    fn check(&mut self) -> Result<()> {
        // Never repair missing or damaged evidence from an in-memory copy. After an I/O
        // error (including a failed directory sync), require a fresh open and recovery.
        require(self.phase != Phase::Failed)?;
        let phase = std::mem::replace(&mut self.phase, Phase::Failed);
        require(fs::read(self.dir.join("events.json"))? == serde_json::to_vec(&self.journal)?)?;
        self.phase = phase;
        Ok(())
    }

    fn publish(&mut self) -> Result<()> {
        self.journal.checksum = file_hash(&serde_json::to_vec(self.events())?);
        let next = self.dir.join("events.next");
        let mut file = File::options()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&next)?;
        file.write_all(&serde_json::to_vec(&self.journal)?)?;
        file.sync_all()?;
        fs::rename(next, self.dir.join("events.json"))?;
        self.lock.sync_all()
    }

    fn append(&mut self, event: Value, phase: Phase) -> Result<()> {
        self.phase = Phase::Failed;
        self.journal.events.push(event);
        if let Err(e) = self.publish() {
            self.journal.events.pop();
            return Err(e);
        }
        self.phase = phase;
        Ok(())
    }

    pub(crate) fn admit(&mut self, req: &Request, now: Time) -> Result<Decision> {
        self.check()?;
        require(self.phase == Phase::Ready && !now.boot_id.is_empty())?;
        let mut event = serde_json::to_value(req)?;
        event["boot_id"] = json!(now.boot_id);
        event["elapsed_ms"] = json!(now.elapsed_ms);
        event["wall_ms"] = json!(now.wall_ms);
        if let Some(block) = self.block(req, &now)? {
            block.describe(&mut event);
            if !same_block(self.last(), &event) {
                self.append(event, Phase::Ready)?;
            }
            return Ok(block.rule);
        }
        require(!req.session.is_empty() && !req.call.is_empty() && req.prior_takes < u64::MAX)?;
        let replay = self.events().iter().any(|e| {
            e["kind"] == "intent" && (e["session"] == req.session || e["call"] == req.call)
        });
        require(!replay)?;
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
        self.check()?;
        require(self.phase == Phase::Won && self.last()["session"] == session)?;
        let intent = &self.events()[self.events().len() - 2];
        require(intent["boot_id"] == now.boot_id)?;
        require(now.elapsed_ms >= intent["elapsed_ms"].as_u64().ok_or_else(invalid)?)?;
        let mut start = self.last().clone();
        start["kind"] = json!("start");
        start["boot_id"] = json!(now.boot_id);
        start["elapsed_ms"] = json!(now.elapsed_ms);
        start["wall_ms"] = json!(now.wall_ms);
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
        self.check()?;
        require(self.last()["session"] == session && !outcome.is_empty())?;
        let no_run = code.is_none() && signal.is_none() && elapsed_ms.is_none();
        require(match outcome {
            "no-take" => self.phase == Phase::Taking && no_run,
            "stopped-before-run" => self.phase == Phase::Won && no_run,
            "success" => {
                self.phase == Phase::Started
                    && code == Some(0)
                    && signal.is_none()
                    && elapsed_ms.is_some()
            }
            _ => self.phase == Phase::Started && !(code.is_some() && signal.is_some()),
        })?;
        let end = json!({"kind":"end", "session":session, "outcome":outcome,
            "code":code, "signal":signal, "elapsed_ms":elapsed_ms});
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
            "code":null, "signal":null, "elapsed_ms":null});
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
            "call":pending["call"], "prior_takes":prior, "observed_takes":takes,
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
