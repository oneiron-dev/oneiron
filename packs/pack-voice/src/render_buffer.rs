// PORTED FROM crates/oneiron/src/voice_cascade/media/tts.rs @ fc850abbb26
//! The clause buffer of one reply's render (lines 50 to 200, without the
//! binding of a voice, which is `agent-voices`'): text arrives in parts and
//! is sent on as clauses, each a nested `model.speak` (split by
//! `speakable::pieces` under `voice.clause.max_bytes`, never refused). A
//! clause the spine could not send stays in the buffer for the next try; a
//! cut or a withdrawn voice clears it and cancels what is queued. One reply
//! a buffer. A plain value the spine carries.

use serde::{Deserialize, Serialize};

/// Why the buffer refused a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderRefusal {
    /// A second start: a buffer renders one reply.
    OneReplyOnly,
    /// A step for another reply than the buffer's.
    UnmatchedReply,
    /// Text or a flush after the end or a cut.
    InputClosed,
    /// An empty part of text.
    EmptyText,
    /// No clause number is left.
    SubmissionExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum RenderPhase {
    Fresh,
    Open,
    Ended,
    /// The cut is decided; the cancel is not sent yet. Closed whatever
    /// happens to it.
    CancelPending,
    Cancelled,
}

/// One clause to render: its number in the reply and its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Clause {
    pub submission: u64,
    pub text: String,
}

/// The render's buffer for one reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenderBuffer {
    epoch: Option<u64>,
    phase: RenderPhase,
    buffer: String,
    next_submission: u64,
}

impl Default for RenderBuffer {
    fn default() -> Self {
        Self { epoch: None, phase: RenderPhase::Fresh, buffer: String::new(), next_submission: 0 }
    }
}

impl RenderBuffer {
    /// Opens the buffer for reply `epoch`. The voice is bound before the
    /// first word (`agent-voices`), before this.
    ///
    /// # Errors
    /// [`RenderRefusal::OneReplyOnly`].
    pub fn start(&mut self, epoch: u64) -> Result<(), RenderRefusal> {
        if self.phase != RenderPhase::Fresh {
            return Err(RenderRefusal::OneReplyOnly);
        }
        self.epoch = Some(epoch);
        self.phase = RenderPhase::Open;
        Ok(())
    }

    /// A part of the reply's text. A long clause is split at the send,
    /// never refused.
    ///
    /// # Errors
    /// [`RenderRefusal::UnmatchedReply`], [`RenderRefusal::InputClosed`],
    /// [`RenderRefusal::EmptyText`].
    pub fn text(&mut self, epoch: u64, text: &str) -> Result<(), RenderRefusal> {
        self.check_open(epoch)?;
        if text.is_empty() {
            return Err(RenderRefusal::EmptyText);
        }
        self.buffer.push_str(text);
        Ok(())
    }

    /// The clause to send now, if text waits; the buffer keeps it until
    /// [`Self::clause_sent`]. A flush after the end is harmless.
    ///
    /// # Errors
    /// [`RenderRefusal::UnmatchedReply`], [`RenderRefusal::InputClosed`],
    /// [`RenderRefusal::SubmissionExhausted`].
    pub fn flush(&self, epoch: u64) -> Result<Option<Clause>, RenderRefusal> {
        self.check_reply(epoch)?;
        if self.phase == RenderPhase::Ended {
            return Ok(None);
        }
        self.check_open(epoch)?;
        if self.buffer.is_empty() {
            return Ok(None);
        }
        self.next_submission.checked_add(1).ok_or(RenderRefusal::SubmissionExhausted)?;
        Ok(Some(Clause { submission: self.next_submission, text: self.buffer.clone() }))
    }

    /// The clause `submission` left: its text leaves the buffer.
    pub fn clause_sent(&mut self, submission: u64) {
        if self.phase == RenderPhase::Open && submission == self.next_submission && !self.buffer.is_empty() {
            self.next_submission = self.next_submission.saturating_add(1);
            self.buffer.clear();
        }
    }

    /// The reply's text is done: the last clause to send, if text waits
    /// (send it, then end again); with nothing waiting the buffer ends.
    ///
    /// # Errors
    /// As [`Self::flush`].
    pub fn end(&mut self, epoch: u64) -> Result<Option<Clause>, RenderRefusal> {
        let last = self.flush(epoch)?;
        if last.is_none() {
            self.phase = RenderPhase::Ended;
        }
        Ok(last)
    }

    /// A cut of reply `epoch`: the buffer closes and clears, and `true`
    /// says to cancel what is queued; report it with [`Self::cancel_sent`].
    /// A cut before the start names its reply; a second cut is harmless.
    ///
    /// # Errors
    /// [`RenderRefusal::UnmatchedReply`].
    pub fn cancel(&mut self, epoch: u64) -> Result<bool, RenderRefusal> {
        if self.phase == RenderPhase::Fresh {
            self.epoch = Some(epoch);
        }
        self.check_reply(epoch)?;
        if self.phase == RenderPhase::Cancelled {
            return Ok(false);
        }
        self.phase = RenderPhase::CancelPending;
        self.buffer.clear();
        Ok(true)
    }

    /// The voice was withdrawn, evicted or stale at a send: the buffer
    /// closes as for a cut. `true` says to cancel what is queued.
    pub fn voice_withdrawn(&mut self) -> bool {
        if self.phase == RenderPhase::Cancelled {
            return false;
        }
        self.phase = RenderPhase::CancelPending;
        self.buffer.clear();
        true
    }

    /// The cancel left; a cancel that failed stays to be tried again.
    pub fn cancel_sent(&mut self) {
        if self.phase == RenderPhase::CancelPending {
            self.phase = RenderPhase::Cancelled;
        }
    }

    fn check_reply(&self, epoch: u64) -> Result<(), RenderRefusal> {
        if self.epoch != Some(epoch) {
            return Err(RenderRefusal::UnmatchedReply);
        }
        Ok(())
    }

    fn check_open(&self, epoch: u64) -> Result<(), RenderRefusal> {
        self.check_reply(epoch)?;
        if self.phase != RenderPhase::Open {
            return Err(RenderRefusal::InputClosed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_sent_on_as_clauses_and_an_unsent_clause_is_kept() {
        let mut render = RenderBuffer::default();
        render.start(7).expect("opens");
        assert_eq!(render.start(7), Err(RenderRefusal::OneReplyOnly));
        render.text(7, "Hello ").expect("taken");
        render.text(7, "there.").expect("taken");
        let clause = render.flush(7).expect("flush").expect("waits");
        assert_eq!((clause.submission, clause.text.as_str()), (0, "Hello there."));
        // Not sent: the next flush gives the same clause, with what came since.
        render.text(7, " More.").expect("taken");
        assert_eq!(render.flush(7).expect("flush").map(|c| c.text), Some("Hello there. More.".to_owned()));
        render.clause_sent(0);
        assert_eq!(render.flush(7), Ok(None));
        render.text(7, "Last.").expect("taken");
        let last = render.end(7).expect("ends").expect("the last clause");
        assert_eq!(last.submission, 1);
        render.clause_sent(1);
        assert_eq!(render.end(7), Ok(None));
        assert_eq!(render.flush(7), Ok(None), "a flush after the end is harmless");
        assert_eq!(render.text(7, "late"), Err(RenderRefusal::InputClosed));
    }

    #[test]
    fn a_cut_clears_and_closes_and_another_reply_is_refused() {
        let mut render = RenderBuffer::default();
        render.start(2).expect("opens");
        assert_eq!(render.text(3, "x"), Err(RenderRefusal::UnmatchedReply));
        assert_eq!(render.text(2, ""), Err(RenderRefusal::EmptyText));
        render.text(2, "Never said.").expect("taken");
        assert_eq!(render.cancel(2), Ok(true));
        assert_eq!(render.flush(2), Err(RenderRefusal::InputClosed));
        assert_eq!(render.cancel(2), Ok(true), "a cancel that did not leave is tried again");
        render.cancel_sent();
        assert_eq!(render.cancel(2), Ok(false));
        assert_eq!(render.cancel(9), Err(RenderRefusal::UnmatchedReply));
    }

    #[test]
    fn a_withdrawn_voice_cancels_what_is_queued() {
        let mut render = RenderBuffer::default();
        render.start(1).expect("opens");
        render.text(1, "Queued.").expect("taken");
        assert!(render.voice_withdrawn());
        assert_eq!(render.flush(1), Err(RenderRefusal::InputClosed));
        render.cancel_sent();
        assert!(!render.voice_withdrawn());
    }
}
