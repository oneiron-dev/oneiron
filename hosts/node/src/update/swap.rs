//! One press, or one automatic offer once the engine is idle, owns the replacement from
//! placement to the new program's first answer, or through the restored program's first
//! answer. The trusted host owns the listener queue.

use crate::door::{
    self, SILENT_AFTER,
    inherited::{self, Run},
};
use serde_json::json;
use std::fs::{File, TryLockError};
use std::io;
use std::os::unix::net::UnixListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

// Reserve time for rollback and A's restart inside a waiting caller's silence budget.
const START: Duration = Duration::from_secs(SILENT_AFTER.as_secs() / 2);
const POLL: Duration = Duration::from_millis(20);
/// In the keys folder: locked by the engine that has it open.
const KEYSTORE_LOCK: &str = "keystore.lock";

pub(super) struct Swap {
    owner: PathBuf,
    listeners: Vec<UnixListener>,
    /// The run of the engine that may have ended for this swap: from before a `stop` is told, and
    /// for a `stop_if_idle` once its vault is closed. Whether it ended is told by its locks alone,
    /// never by the answer to the stop.
    stopped: Option<Run>,
}

impl Swap {
    /// Without a supplied set this is an idle installation, as before.
    pub fn held() -> io::Result<Option<Self>> {
        let listeners = inherited::listeners()?;
        if listeners.is_empty() {
            return Ok(None);
        }
        let mut owners = Vec::new();
        for listener in &listeners {
            let address = listener.local_addr()?;
            if let Some(path) = address.as_pathname()
                && path
                    .parent()
                    .is_some_and(|keys| door::door_in(keys) == path)
            {
                owners.push(path.to_owned());
            }
        }
        let owner = match owners.as_slice() {
            [owner] => owner.clone(),
            _ => door::found_door()
                .filter(|at| owners.contains(at))
                .ok_or_else(|| io::Error::other("no unambiguous supplied Owner's door"))?,
        };
        Ok(Some(Self {
            owner,
            listeners,
            stopped: None,
        }))
    }

    /// True when no engine is open behind the door: one holds its keystore's lock for as long
    /// as it lives. Then nothing is in flight, and there is nothing to swap.
    pub fn is_down(&self) -> io::Result<bool> {
        let lock = match File::open(self.owner.with_file_name(KEYSTORE_LOCK)) {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(true),
            Err(error) => return Err(error),
        };
        match lock.try_lock_shared() {
            Ok(()) => Ok(true),
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// How the serving engine A was started, answered behind any call it has in hand. Check
    /// both sides before telling A to stop: a partial handoff must leave the old process serving.
    pub fn serving(&self) -> io::Result<Run> {
        let mut answer = door::ask(&self.owner, "started_as", &json!({}))?;
        let run: Run = serde_json::from_value(answer["result"].take())?;
        run.check(&self.owner, &self.listeners)?;
        Ok(run)
    }

    /// Tells A to stop if nothing is in flight there, and waits until it closed its vault. `false`
    /// when A did not take the word: something is in flight, or it ends or ended on another's.
    pub fn stop_if_idle(&mut self, run: Run) -> io::Result<bool> {
        let Ok(answer) = door::ask(&self.owner, "stop_if_idle", &json!({})) else {
            return Ok(false);
        };
        let Some(stopping) = answer["result"]["stopping"].as_bool() else {
            let why = format!("the serving engine did not say whether it is idle: {answer}");
            return Err(io::Error::other(why));
        };
        if stopping {
            // A answers every line it took first, however long that takes.
            for lock in locks(&run) {
                File::open(lock)?.lock()?;
            }
            self.stopped = Some(run);
        }
        Ok(stopping)
    }

    /// The replacement is already in place, but recoverable. A is told to stop here, unless it
    /// stopped for the replacement already ([`Swap::stop_if_idle`]).
    pub fn replace(&mut self, command: &Path) -> io::Result<()> {
        if self.stopped.is_none() {
            let run = self.serving()?;
            // A ends even when it refuses the stop, or dies with it in hand: from here a failure
            // may leave nobody serving, and the rollback must start A again.
            // The stop names A: one that A never took waits in the queue for whoever is next.
            let only = json!({"pid": run.pid});
            self.stopped = Some(run);
            let stop = door::ask(&self.owner, "stop", &only)?;
            if stop["result"]["stopping"] != true {
                return Err(io::Error::other(format!("the durable stop failed: {stop}")));
            }
        }
        self.start(command)
    }

    /// Start the placed command, be it the replacement or the restored one. If we
    /// never told the old process to stop, it must not be started a second time; if it was
    /// told and serves on, its locks refuse a second one here.
    pub fn start(&self, command: &Path) -> io::Result<()> {
        let Some(run) = &self.stopped else {
            return Ok(());
        };
        let until = Instant::now() + START;
        // `stop` answers after draining, just before close_durably drops the vault.
        // Do not race the opening of either store against that last close.
        for lock in locks(run) {
            wait_for_close(&lock, until)?;
        }
        let mut next = Command::new(command);
        next.current_dir(&run.cwd).arg("run");
        if run.unit {
            next.arg("--unit");
        }
        next.arg(&run.data)
            .arg(&run.keys)
            .args(&run.options)
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = inherited::spawn(next, &self.listeners)?;
        if let Err(error) = ready(&mut child, self.owner.clone(), until) {
            // Kill a stalled launcher and its children before rollback can open the vault.
            if matches!(child.try_wait(), Ok(None)) {
                // SAFETY: the unreaped child leads its own process group, created above.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                child.wait()?;
            }
            return Err(error);
        }
        Ok(())
    }
}

/// What A holds locked until its vault is closed.
fn locks(run: &Run) -> [PathBuf; 2] {
    let data = run.cwd.join(&run.data);
    [
        data.join("oneiron.writer.lock"),
        run.keys.join(KEYSTORE_LOCK),
    ]
}

fn wait_for_close(path: &Path, until: Instant) -> io::Result<()> {
    let lock = File::open(path)?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => {
                let still = format!(
                    "the engine that was told to stop still holds {}",
                    path.display()
                );
                return Err(io::Error::new(io::ErrorKind::WouldBlock, still));
            }
            Err(e) => return Err(e.into()),
        }
    }
}

/// A successful exec, an open socket and even a successful `id` are not readiness.
/// An actual answer must come from this child. Watch for exit even while the probe
/// waits in the listener queue; no blocking connect/read can extend the deadline.
fn ready(child: &mut Child, owner: PathBuf, until: Instant) -> io::Result<()> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = send.send(door::ask_waiting(
            &owner,
            "started_as",
            &json!({}),
            SILENT_AFTER,
        ));
    });
    loop {
        if let Some(status) = child.try_wait()? {
            return Err(io::Error::other(format!(
                "the serving program ended with {status}"
            )));
        }
        if Instant::now() >= until {
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the serving program did not answer in time and was killed",
            ));
        }
        match receive.recv_timeout(POLL) {
            Ok(answer) => {
                let answer = answer?;
                if answer["result"]["pid"] == child.id() && child.try_wait()?.is_none() {
                    return Ok(());
                }
                return Err(io::Error::other(
                    "the new program did not answer at its door",
                ));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(e) => return Err(io::Error::other(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_door::TestDoor;

    #[test]
    fn stopping_requires_an_acknowledgement_and_both_vault_locks() {
        let idle = Some(json!({"result":{"stopping":true}}));
        let busy = Some(json!({"result":{"stopping":false}}));
        let older = Some(json!({"error":{"code":-32601,"message":"no method"}}));
        for (answer, closes, expected) in [
            (idle, true, Some(true)),
            (busy.clone(), false, Some(false)),
            (busy, true, Some(false)),
            (None, true, Some(false)),
            (None, false, Some(false)),
            (older, false, None),
        ] {
            let home = tempfile::tempdir().unwrap();
            let run = Run {
                pid: 1,
                cwd: home.path().to_owned(),
                unit: false,
                data: "data".into(),
                keys: home.path().join("keys"),
                seats: None,
                options: Vec::new(),
            };
            let [writer, keystore] = locks(&run).map(|at| {
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                let lock = File::create(at).unwrap();
                lock.lock().unwrap();
                lock
            });
            let owner = door::door_in(&run.keys);
            let (sent, called) = mpsc::channel();
            let _door = TestDoor::rpc(&owner, move |method, _| match method {
                "beat" => Some(json!({"result":{"beat":true}})),
                "stop_if_idle" => {
                    sent.send(()).unwrap();
                    answer.clone()
                }
                other => panic!("unexpected call {other}"),
            });
            let mut swap = Swap {
                owner,
                listeners: vec![],
                stopped: None,
            };
            assert!(!swap.is_down().unwrap());
            let (send, done) = mpsc::channel();
            let worker = std::thread::spawn(move || {
                send.send(swap.stop_if_idle(run)).unwrap();
                swap
            });
            called.recv_timeout(START).unwrap();
            if expected == Some(true) {
                // Draining can outlast the next program's entire start budget.
                assert_eq!(
                    done.recv_timeout(START + 10 * POLL).unwrap_err(),
                    mpsc::RecvTimeoutError::Timeout
                );
            }
            if closes {
                drop(writer);
                if expected == Some(true) {
                    assert_eq!(
                        done.recv_timeout(5 * POLL).unwrap_err(),
                        mpsc::RecvTimeoutError::Timeout
                    );
                }
                drop(keystore);
            }
            let result = done.recv_timeout(SILENT_AFTER).unwrap();
            let swap = worker.join().unwrap();
            assert_eq!(swap.is_down().unwrap(), closes);
            assert_eq!(swap.stopped.is_some(), expected == Some(true));
            match expected {
                Some(stops) => assert_eq!(result.unwrap(), stops),
                None => assert!(
                    result
                        .unwrap_err()
                        .to_string()
                        .contains("did not say whether it is idle")
                ),
            }
        }
    }
}
