//! An end whose reply is refused (row m3-end-reports-a-refused-reply). Only losing the open turn
//! ([`RACED`], or `talk.link_refused`: the turn is complete or not shown) is a reason to tell the
//! reply again as a turn of its own; a refusal of the work itself is never retried as a smaller
//! recording. When the reply is refused for good, the end says [`NOT_KEPT_WHOLE`] alone on the
//! standard output, and the session's open turn, when one matches, gets ONE fixed line that holds
//! no word of the reply, so the person's next start names the lost turn. A post whose answer never
//! came may stand: it is no refusal, and it is not told again.
use super::{
    Handed, Hook, HookPlacing, NOT_KEPT_WHOLE, POST, RACED, RetryLine, UNREAD, current_seat,
    late_end::EndLimit, live_import, placed_parts_args, said, text_of, whole_text,
};
use crate::door::PATH_SILENT;
use serde_json::Value;
use std::process::ExitCode;

/// Why an end the scan refused keeps nothing: its private material is never posted.
pub(super) const PRIVATE: &str = "the turn contains private material";

/// The word of a continuation the door refuses because the open turn is no longer one to go on
/// with (complete, or not shown): the turn is lost, not the work.
const LINK_REFUSED: &str = "talk.link_refused";

/// The word of the door's refusal in a post's raw answer: an `error` whose `data` names a word, as
/// the door gives every refusal of a call. Nothing of such a post is kept. A path that went silent
/// is no refusal (the post may stand), nor is an answer with a result.
pub(super) fn refusal_word(answer: &Value) -> Option<&str> {
    if answer.get("result").is_some() {
        return None;
    }
    let word = answer.pointer("/error/data/word")?.as_str()?;
    (!word.is_empty() && word != PATH_SILENT).then_some(word)
}

/// Whether a continuation refused with `word` lost its open turn: then, and only then, the reply
/// is told again as a turn of its own. On a thread, `talk.shape_refused` is never retried.
fn lost_the_open_turn(word: &str, target_thread: Option<&str>) -> bool {
    let raced = match target_thread {
        Some(_) => word == "gate.stale",
        None => RACED.contains(&word),
    };
    raced || word == LINK_REFUSED
}

/// Whether `word` is a refusal of a turn placing name (thread, answered message, addressed person,
/// shape, or room standing) rather than of the turn body itself: an end told explicit placing names
/// writes nothing onto any turn when refused so.
pub(super) fn is_placing_refusal(word: &str) -> bool {
    matches!(
        word,
        "talk.link_refused"
            | "talk.shape_refused"
            | "talk.not_in_room"
            | "talk.too_many"
            | "talk.input_unreadable"
            | "grant.missing_power"
            | "gate.bad_args"
            | crate::forms::DOOR_FRAME
    )
}

/// What an end knows of the room's turns when it posts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RoomRead {
    Done,
    /// The door refused the read: it is never told again.
    Refused,
    /// The read ran past the end's deadline: the turn is kept without it.
    Late,
}

/// What became of an end's post, read from the door's raw answer.
pub(super) enum EndPost {
    /// Done: the turn that holds the reply, as the door names it.
    Kept(String),
    /// Refused, with a safe diagnostic: nothing of the post is kept.
    Refused(&'static str),
    /// No answer, or one that is neither: the post may or may not stand. Carries the content-free
    /// digest of a separate turn's exact text so recovery can link it even without `transcript:`.
    Unknown(Option<String>),
}

impl EndPost {
    /// The outcome of a post, from the door's answer as it came (an error: no answer came).
    pub(super) fn from_raw(answer: Result<Value, String>) -> EndPost {
        let Ok(answer) = answer else {
            return EndPost::Unknown(None);
        };
        if let Some(word) = refusal_word(&answer) {
            // Keep only known codes, never free text from an error about the refused work.
            let mut known = RACED.into_iter().chain([
                LINK_REFUSED,
                "talk.not_in_room",
                "talk.too_many",
                "talk.input_unreadable",
                "talk.nothing_to_post",
                "talk.quote_refused",
                "talk.already_answered",
                "talk.stale_head",
                "grant.missing_power",
                "gate.bad_args",
                "secret.content_holds_a_secret",
                "gate.not_available_here",
                crate::forms::DOOR_FRAME,
            ]);
            let reason = known.find(|&code| code == word).unwrap_or("post refused");
            return EndPost::Refused(reason);
        }
        let done = &answer["result"];
        if answer.get("error").is_some() || done["answer"] != "done" {
            return EndPost::Unknown(None);
        }
        match done["output"]["turn"].as_str() {
            Some(turn) if !turn.is_empty() => EndPost::Kept(turn.to_owned()),
            _ => EndPost::Unknown(None),
        }
    }
}

impl Hook {
    /// The end's post after `head`: a continuation of the open turn `open` with the writes since it
    /// (`wrote`), else a turn of its own, as ever. A continuation that lost its open turn is told
    /// again as a turn of its own, which names no writes (they are the open turn's); any other
    /// refusal of it is the end's outcome. A post whose answer never came is not told again.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn post_end(
        &self,
        room: &str,
        head: &Value,
        open: Option<&Value>,
        handed: &Handed,
        wrote: &str,
        read: RoomRead,
        target_thread: Option<&str>,
    ) -> EndPost {
        // A room not read gives no evidence of an open turn we could safely finish.
        let unfinished = handed.unread.is_some() || handed.broken.is_some();
        let end = if unfinished || read != RoomRead::Done {
            "Incomplete"
        } else {
            "Complete"
        };
        let host_ended = handed.host_ended();
        let seat = current_seat();
        let mut wrote = wrote;
        if let Some(open) = open {
            let closing = handed.recording(Some(&whole_text(open)), wrote, &seat);
            let place = self
                .placing
                .continuation(target_thread, head, &open["turn"]);
            let args = placed_parts_args(room, place, &closing, end, host_ended);
            match EndPost::from_raw(self.call_raw(POST, &args)) {
                // Only losing the open turn is a reason to post separately. A refusal
                // of the work itself must not be retried as a smaller recording.
                EndPost::Refused(word) if lost_the_open_turn(word, target_thread) => {
                    eprintln!("oneiron hook: lost the open turn; trying a separate turn: {word}");
                }
                posted => return posted,
            }
            wrote = "";
        }
        // A turn of its own goes after the head (in the thread when named, never on the trunk).
        let parts = handed.recording(None, wrote, &seat);
        let digest = live_import::turn_digest(&parts);
        let line = match target_thread {
            Some(thread) => RetryLine::Thread(thread),
            None => RetryLine::Trunk,
        };
        let args_for =
            |h: &Value| self.new_post_args_in(room, target_thread, h, &parts, end, host_ended);
        let posted = if read == RoomRead::Refused {
            // No head to follow, and a refused read is never told again.
            EndPost::from_raw(self.call_raw(POST, &args_for(head)))
        } else {
            let first = self.call_raw(POST, &args_for(head));
            let (answer, _) = self.post_after_head_raw_on(room, line, first, args_for);
            EndPost::from_raw(answer)
        };
        match posted {
            EndPost::Unknown(_) => EndPost::Unknown(Some(digest)),
            other => other,
        }
    }

    /// The end that keeps nothing, `why` a fixed diagnostic: [`NOT_KEPT_WHOLE`] alone
    /// on the standard output. The open turn of this session, when there is one, gets ONE line,
    /// told once: [`UNREAD`] and a fixed reason, the same for every refused reply, with no word of
    /// the reply and no speaker, so the next start names the lost turn; the turn stays Incomplete.
    /// With it, whether that line stands; when it does not for want of time, `limit` says so. The
    /// standard error never names the reply.
    pub(super) fn refused_end(
        &self,
        room: &str,
        head: &Value,
        open: Option<&Value>,
        why: &'static str,
        limit: &EndLimit<'_>,
        target_thread: Option<&str>,
    ) -> (ExitCode, bool) {
        println!("{NOT_KEPT_WHOLE}");
        let Some(open) = open else {
            let none = format!("{NOT_KEPT_WHOLE}: {why}; no open turn of this session in {room}");
            return (limit.unkept(&none, false), false);
        };
        // 58 characters: a start that reads only a header's first 60 of a message names it whole.
        let notice = [format!("{UNREAD}{NOT_KEPT_WHOLE}")];
        // The fixed host notice carries no user answers or addressees.
        let empty = HookPlacing::default();
        let place = empty.continuation(target_thread, head, &open["turn"]);
        let args = placed_parts_args(room, place, &notice, "Incomplete", true);
        let posted = EndPost::from_raw(self.call_raw(POST, &args));
        let marked = match &posted {
            EndPost::Kept(_) => "its end is marked not kept for the next start",
            EndPost::Refused(_) => "the line that marks its end not kept is refused too",
            EndPost::Unknown(_) => "the line that marks its end not kept is not confirmed",
        };
        let turn = text_of(&open["turn"]);
        let line = format!("{NOT_KEPT_WHOLE}: {why}; turn {turn} in room {room}: {marked}");
        match posted {
            EndPost::Kept(_) => (said(&line), true),
            _ => (limit.unkept(&line, false), false),
        }
    }
}
