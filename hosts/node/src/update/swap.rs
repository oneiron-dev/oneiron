//! One press owns the replacement from placement to the new program's first answer, or
//! through the restored program's first answer. The trusted host owns the listener queue.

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

pub(super) struct Swap {
    owner: PathBuf,
    listeners: Vec<UnixListener>,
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

    /// The replacement is already in place, but recoverable. Check both sides before
    /// telling A to stop: a partial handoff must leave the old process serving.
    pub fn replace(&mut self, command: &Path) -> io::Result<()> {
        let mut answer = door::ask(&self.owner, "started_as", &json!({}))?;
        let run: Run = serde_json::from_value(answer["result"].take())?;
        run.check(&self.owner, &self.listeners)?;
        let stop = door::ask(&self.owner, "stop", &json!({}))?;
        if stop["result"]["stopping"] != true {
            return Err(io::Error::other(format!("the durable stop failed: {stop}")));
        }
        self.stopped = Some(run);
        self.start(command)
    }

    /// Start the placed command, be it the replacement or the restored one. If we
    /// never stopped the old process, it must not be started a second time.
    pub fn start(&self, command: &Path) -> io::Result<()> {
        let Some(run) = &self.stopped else {
            return Ok(());
        };
        let until = Instant::now() + START;
        // `stop` answers after draining, just before close_durably drops the vault.
        // Do not race the opening of either store against that last close.
        wait_for_close(&run.cwd.join(&run.data).join("oneiron.writer.lock"), until)?;
        wait_for_close(&run.keys.join("keystore.lock"), until)?;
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
            // SAFETY: the unreaped child leads its own process group, created above.
            if matches!(child.try_wait(), Ok(None)) {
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

fn wait_for_close(path: &Path, until: Instant) -> io::Result<()> {
    let lock = File::open(path)?;
    loop {
        match lock.try_lock() {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(POLL),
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
