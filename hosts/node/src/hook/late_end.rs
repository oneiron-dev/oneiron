//! THE END GIVES UP IN TIME (row hook-end-gives-up-in-time-and-says-so): a slow or hung door no
//! longer holds a harness at its turn's end. The door calls of an end obey ONE deadline, the
//! start's own setting ([`stream::LIMIT`]) read as a start reads it, else [`stream::DEFAULT_MS`].
//! NO TURN IS DROPPED FOR IT (row limits-not-set-in-agent-packs): a room read that is late is gone
//! on without, and the post that keeps the turn is told however late it is; its answer is waited
//! for as long again ([`EndLimit::keep`]). An end whose turn the door did not confirm exits 0, as
//! every end does, says so and why in its one line on the standard error ([`NOT_KEPT_IN_TIME`]),
//! and leaves ONE mark in the seat's key folder ([`END_NOT_KEPT`]). The seat's next start says that
//! mark's line and takes the mark away. An end in time says what it always said and leaves no mark.
use super::end_notice::EndPost;
use super::{Handed, Hook, one_line, resumed, said, seconds_of, stream, utc_text};
use crate::door;
use host_door_client::{AnswerWait, Deadline};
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
/// What an end says of a post of its turn that no answer confirmed: it may stand.
pub(super) const UNCONFIRMED: &str =
    "talk.turn.post not confirmed: read the room before sending again";

/// The time an end has at the door, and what the end says when it keeps no turn. While this is
/// held, each door call on the thread obeys the deadline, its proof and its retries with it.
pub(super) struct EndLimit<'a> {
    hook: &'a Hook,
    session: Option<&'a str>,
    /// Whether a start runs this end to close a killed session. That start says itself what was not
    /// closed, and a later one tries again: the seat gets no mark of it.
    closing: bool,
    ms: u64,
    until: Instant,
    /// The deadline as the door calls of this thread are held to it; none while the turn is posted.
    held: Option<Deadline>,
}

impl<'a> EndLimit<'a> {
    /// Counted from now, when the turn is in hand: a harness slow to hand it over takes none of the
    /// door's time.
    pub(super) fn enter(hook: &'a Hook, handed: &Handed, session: Option<&'a str>) -> Self {
        let now = Deadline::now();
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
            until,
            held: Some(Deadline::enter(until)),
        }
    }

    /// Does `post`, which keeps the turn itself: told whatever the time, for a turn is never dropped
    /// for a deadline. The door goes on with a post it was told, so its answer alone has an end: as
    /// long again as the deadline gave, past it or past a later telling. The harness may end this
    /// hook while a slow door still works, so an end that is late already leaves its mark first,
    /// and takes it away once the turn is kept.
    pub(super) fn keep(&mut self, post: impl FnOnce() -> EndPost) -> EndPost {
        let late = self.passed() && !self.closing;
        let marked = late
            .then(|| self.mark(&self.why(UNCONFIRMED, true)))
            .flatten();
        self.held = None;
        let posted = {
            let _again = AnswerWait::enter(self.until, Duration::from_millis(self.ms));
            post()
        };
        self.held = Some(Deadline::enter(self.until));
        if let (EndPost::Kept(_), Some(line)) = (&posted, marked)
            && let Some(folder) = self.hook.folder.as_deref()
        {
            clear(folder, &line);
        }
        posted
    }

    /// Whether the deadline has passed: nothing more is sent to the door, save the turn itself.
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
        let why = self.why(line, told);
        let next = if !self.closing && self.mark(&why).is_some() {
            "; the seat's next start says so"
        } else {
            ""
        };
        said(&format!("{NOT_KEPT_IN_TIME}: the turn was {why}{next}"))
    }

    /// `line` as an end that ran out of time says it.
    fn why(&self, line: &str, told: bool) -> String {
        format!(
            "{}: timeout: the door did not answer in time (the deadline is {} ms, {}): {}",
            if told { "not kept in time" } else { "not kept" },
            self.ms,
            stream::LIMIT,
            one_line(line, 400)
        )
    }

    /// The line by which the seat's key folder now marks this end, in place of an end it marked
    /// before; none when the folder does not take it.
    fn mark(&self, why: &str) -> Option<String> {
        let whose = self.session.map(|id| format!("session {id}, "));
        let line = format!(
            "{LAST_END}{why} ({}at {})",
            whose.unwrap_or_default(),
            utc_text(seconds_of(SystemTime::now()))
        );
        let folder = self.hook.folder.as_deref()?;
        keep(folder, &line).then_some(line)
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

// Renaming the mark changes its inode. Lock the stable directory so a start
// cannot compare one end and unlink a newer one, even across processes.
fn change_mark(folder: &Path, change: impl FnOnce(&Path) -> bool) -> bool {
    let Ok(guard) = fs::File::open(folder) else {
        return false;
    };
    guard.lock().is_ok() && change(&folder.join(END_NOT_KEPT))
}

fn write_mark(file: &Path, line: &str) -> bool {
    let staged = file.with_extension(format!("{}.part", std::process::id()));
    let kept = fs::write(&staged, format!("{line}\n")).and_then(|()| fs::rename(&staged, file));
    if kept.is_err() {
        let _ = fs::remove_file(&staged);
    }
    kept.is_ok()
}

fn keep(folder: &Path, line: &str) -> bool {
    change_mark(folder, |file| write_mark(file, line))
}

/// The line a late end left for the seat's next start, while its mark stands.
pub(super) fn marked(folder: &Path) -> Option<String> {
    let text = fs::read_to_string(folder.join(END_NOT_KEPT)).ok()?;
    Some(one_line(&text, 2_000)).filter(|line| !line.is_empty())
}

/// Takes the mark of `line` away: of two starts at once one does, and the mark of an end since then
/// stays.
pub(super) fn clear(folder: &Path, line: &str) -> bool {
    change_mark(folder, |file| {
        marked(folder).as_deref() == Some(line) && fs::remove_file(file).is_ok()
    })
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
            change_mark(folder, |file| {
                matches!(file.try_exists(), Ok(false)) && write_mark(file, &line)
            });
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
