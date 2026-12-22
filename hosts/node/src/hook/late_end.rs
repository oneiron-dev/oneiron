//! THE END GIVES UP IN TIME (row hook-end-gives-up-in-time-and-says-so): a slow or hung door no
//! longer holds a harness at its turn's end. Every door call of an end obeys ONE deadline, the
//! start's own setting ([`stream::LIMIT`]) read as a start reads it, else [`stream::DEFAULT_MS`].
//! An end that runs out of it exits 0, as every end does, says in its one line on the standard
//! error that the turn was not kept and why ([`NOT_KEPT_IN_TIME`]), and leaves ONE mark in the
//! seat's key folder ([`END_NOT_KEPT`]). The seat's next start says that mark's line and takes the
//! mark away. An end in time says what it always said and leaves no mark.
use super::{Handed, Hook, one_line, resumed, said, seconds_of, stream, utc_text};
use crate::door;
use host_door_client::Deadline;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime};

/// The word an end says when the door did not let it keep its turn in time.
pub const NOT_KEPT_IN_TIME: &str = "hook.turn_not_kept_in_time";
/// The file, in a key folder, that marks the seat's last end as not kept in time. It holds the ONE
/// line the seat's next start says, with no word of the turn.
pub const END_NOT_KEPT: &str = "end-not-kept";
/// The first words of that line.
const LAST_END: &str = "the last turn's end was ";

/// The time an end has at the door, and what the end says when it keeps no turn. While this is
/// held, each door call on the thread obeys the deadline, its proof and its retries with it.
pub(super) struct EndLimit<'a> {
    hook: &'a Hook,
    session: Option<&'a str>,
    /// Whether a start runs this end to close a killed session. That start says itself what was not
    /// closed, and a later one tries again: the seat gets no mark of it.
    closing: bool,
    ms: u64,
    _held: Deadline,
}

impl<'a> EndLimit<'a> {
    /// Counted from now, when the turn is in hand: a harness slow to hand it over takes none of the
    /// door's time.
    pub(super) fn enter(hook: &'a Hook, handed: &Handed, session: Option<&'a str>) -> Self {
        let now = Instant::now();
        let initial = now + Duration::from_millis(stream::DEFAULT_MS);
        let ms = {
            let _initial = Deadline::enter(initial);
            stream::deadline_ms(setting(hook).as_ref())
        };
        let until = now
            .checked_add(Duration::from_millis(ms))
            .unwrap_or(initial);
        Self {
            hook,
            session,
            closing: resumed::is_killed_closing(handed),
            ms,
            _held: Deadline::enter(until),
        }
    }

    /// Whether the deadline has passed: nothing more is sent to the door.
    pub(super) fn passed(&self) -> bool {
        Deadline::remaining() == Some(Duration::ZERO)
    }

    /// The end that keeps no turn, `line` what it says of that. In time it says `line` alone, as
    /// ever. When the time ran out (or, under a longer deadline, the path went silent) it says so
    /// around `line`, and marks it for the next start. `told`: the turn's post may have left, with
    /// no answer, so the turn may stand yet.
    pub(super) fn unkept(&self, line: &str, told: bool) -> ExitCode {
        if !self.passed() && !self.hook.silent.get() {
            return said(line);
        }
        let why = format!(
            "{}: timeout: the door did not answer in time (the deadline is {} ms, {}): {}",
            if told { "not kept in time" } else { "not kept" },
            self.ms,
            stream::LIMIT,
            one_line(line, 400)
        );
        let next = if !self.closing && self.mark(&why) {
            "; the seat's next start says so"
        } else {
            ""
        };
        said(&format!("{NOT_KEPT_IN_TIME}: the turn was {why}{next}"))
    }

    /// Whether the seat's key folder now marks this end, in place of an end it marked before.
    fn mark(&self, why: &str) -> bool {
        let whose = self.session.map(|id| format!("session {id}, "));
        let line = format!(
            "{LAST_END}{why} ({}at {})",
            whose.unwrap_or_default(),
            utc_text(seconds_of(SystemTime::now()))
        );
        let folder = self.hook.folder.as_deref();
        folder.is_some_and(|folder| keep(folder, &line))
    }
}

/// The setting's answer, asked as a start asks it: one call under a fresh name, with its proof.
fn setting(hook: &Hook) -> Option<Value> {
    let key = json!(stream::LIMIT).to_string();
    let told = hook.told(1).ok()?.pop()?;
    let asked = hook.params("setting.read", &key, Some(&told));
    let answer = door::ask_calls(&hook.door, &[asked]).ok()?.pop()?;
    let mut read = hook.answered("setting.read", &key, &told, answer).ok()?;
    read.get_mut("output").map(Value::take)
}

/// Writes the mark whole or not at all.
fn keep(folder: &Path, line: &str) -> bool {
    let file = folder.join(END_NOT_KEPT);
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    let kept = fs::write(&staged, format!("{line}\n")).and_then(|()| fs::rename(&staged, &file));
    if kept.is_err() {
        let _ = fs::remove_file(&staged);
    }
    kept.is_ok()
}

/// The line a late end left for the seat's next start, while its mark stands.
pub(super) fn marked(folder: &Path) -> Option<String> {
    let text = fs::read_to_string(folder.join(END_NOT_KEPT)).ok()?;
    Some(one_line(&text, 2_000)).filter(|line| !line.is_empty())
}

/// Takes the mark of `line` away: of two starts at once one does, and the mark of an end since then
/// stays.
pub(super) fn clear(folder: &Path, line: &str) -> bool {
    marked(folder).as_deref() == Some(line) && fs::remove_file(folder.join(END_NOT_KEPT)).is_ok()
}

impl Hook {
    /// Says on the standard output, once, the line a late end left for this start.
    pub(super) fn say_last_end(&self) {
        use std::io::Write;
        if let Some(folder) = self.folder.as_deref()
            && let Some(line) = marked(folder)
            && clear(folder, &line)
            && writeln!(std::io::stdout(), "{line}").is_err()
        {
            keep(folder, &line);
        }
    }

    /// The start that shows nothing, `line` why: what a late end left for it is said all the same.
    pub(super) fn start_failed(&self, line: &str) -> ExitCode {
        self.say_last_end();
        said(line)
    }
}

#[cfg(test)]
mod tests;
