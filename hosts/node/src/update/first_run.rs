//! A replacement's first run: one bounded command that only an engine that starts can answer.
//! Decides neither policy nor placement.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// `<program> id` prints one line and exits. It opens no vault and leaves the engine home alone.
const QUESTION: &str = "id";
/// How long a first run may take before it counts as hung.
const BOUND: Duration = Duration::from_secs(10);
/// How often a first run that has not ended is looked at.
const POLL: Duration = Duration::from_millis(20);

/// Proof that a command answered its first run: only [`ask`] makes one.
pub(super) struct Answered(());

/// The first run of a live replacement must answer on the very door it replaces.
pub(super) fn ask(
    command: &Path,
    swap: Option<&mut super::swap::Swap>,
) -> Result<Answered, String> {
    match swap {
        Some(swap) => swap
            .replace(command)
            .map(|()| Answered(()))
            .map_err(|e| e.to_string()),
        None => idle(command),
    }
}

/// Runs `command` once and waits at most [`BOUND`] for it to exit with success. One that does
/// not start, fails or hangs gives the reason instead; a hung one is killed and reaped first.
fn idle(command: &Path) -> Result<Answered, String> {
    let mut child = Command::new(command)
        .arg(QUESTION)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("it did not start: {error}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(Answered(())),
            Ok(Some(status)) => return Err(format!("its first run ended with {status}")),
            Ok(None) if started.elapsed() < BOUND => std::thread::sleep(POLL),
            Ok(None) => {
                stop(child);
                let bound = BOUND.as_secs();
                return Err(format!(
                    "its first run gave no answer in {bound} s and was killed"
                ));
            }
            Err(error) => {
                stop(child);
                return Err(format!("its first run cannot be followed: {error}"));
            }
        }
    }
}

fn stop(mut child: Child) {
    let _ = child.kill();
    let _ = child.wait();
}
