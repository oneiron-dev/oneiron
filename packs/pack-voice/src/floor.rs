// PORTED FROM crates/oneiron/src/voice_cascade/session.rs @ fc850abbb26
//! Who holds the floor of a live call, and what a cut does to the reply
//! (session.rs lines 28 to 37, 66 to 70, 159 to 227, 272 to 333, 375 to
//! 394, 435 to 478, 626 to 654, 660 to 863, 865 to 909, 984 to 1027).
//!
//! One floor: the first sustained speech takes it. A cut retires the reply:
//! its epoch moves, so late parts of it are dropped wherever they arrive
//! (VOICE-I3); the [`StopPlan`] says what to drop and cut, in order. A
//! listener's sound changes nothing (VOICE-I5). The state is a plain value
//! the spine keeps between the parts of the act; every moment is an
//! argument, in milliseconds of the host's steady clock.

use serde::{Deserialize, Serialize};

use crate::listen_words::{ListenWords, has_words};
use crate::stop_plan::{StopPlan, StopReason};

/// The bounds of `voice.cut.hold`, the old `barge_in_hold` refusal
/// (session.rs lines 201 to 208): a value outside them is refused.
pub const CUT_HOLD_MIN_MS: u64 = 100;
/// See [`CUT_HOLD_MIN_MS`].
pub const CUT_HOLD_MAX_MS: u64 = 150;

/// The two holds, read from `voice.cut.hold` and `voice.cut.sustained`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FloorHolds {
    cut_hold_ms: u64,
    sustained_ms: u64,
}

impl FloorHolds {
    /// Speech held `cut_hold_ms` over the agent's output is a pending cut
    /// (FIX 4899): it stops the output at `sustained_ms`, or once its words
    /// are not a listener's sound.
    ///
    /// # Errors
    /// [`FloorRefusal::CutHoldOutOfRange`] outside 100 to 150 ms.
    pub fn new(cut_hold_ms: u64, sustained_ms: u64) -> Result<Self, FloorRefusal> {
        if !(CUT_HOLD_MIN_MS..=CUT_HOLD_MAX_MS).contains(&cut_hold_ms) {
            return Err(FloorRefusal::CutHoldOutOfRange);
        }
        Ok(Self { cut_hold_ms, sustained_ms })
    }
}

/// Why the floor refused a part. Each names what the spine did wrong or
/// what ran out; none is the person's doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FloorRefusal {
    /// `voice.cut.hold` outside 100 to 150 ms.
    CutHoldOutOfRange,
    /// A speech observation earlier than the one before it.
    TimeMovedBackwards,
    /// The call ended.
    Ended,
    /// A reply is still live: finish or cut it before the next one.
    ReplyStillLive,
    /// The reply's text or a verdict is still coming at the drain.
    ReplyStillPending,
    /// No reply number is left.
    EpochExhausted,
    /// No audience revision is left.
    AudienceRevisionExhausted,
    /// The audience could not be read when a reply was to start.
    AudienceUnreadable,
}

/// The kind of words a hearing call handed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordsKind {
    /// Words still changing.
    Partial,
    /// The utterance's last words.
    Final,
    /// Any other event of the hearing call (an endpoint, an error, a close).
    Other,
}

/// What the person's words did to the floor (FIX 4899).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FloorWords {
    /// Prepare the words as usual.
    Prepare,
    /// The words took the floor: run the plan before another chunk is
    /// played, then prepare them.
    Cut(StopPlan),
    /// A listener's sound, final, while the agent held the floor: close its
    /// utterance; it starts no reply and is not queued for later.
    ListenerSound,
}

/// How the audience read at this moment compares with the last read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudienceRead {
    /// The first read of the call: no output was made for an earlier one.
    First,
    /// The same people as the last read.
    Same,
    /// Other people than the last read.
    Different,
    /// The roster could not be read; counts as a change.
    Unreadable,
}

/// What a roster change or an entry did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterChange {
    /// The revision replies and prepared recall are made at from now on.
    pub audience_revision: u64,
    /// Whether the audience is taken as changed.
    pub changed: bool,
    /// The cut of a live reply: run it before another chunk is played.
    pub stop: Option<StopPlan>,
}

/// The live reply, as far as the floor sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct LiveReply {
    epoch: u64,
    text_done: bool,
    sound_open: bool,
    /// The player drained after the text was done: the agent no longer
    /// holds the floor, though a verdict still out keeps the reply.
    drained: bool,
}

/// The floor of one call. Kept by the spine between parts; starts empty.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Floor {
    epoch: u64,
    reply: Option<LiveReply>,
    ended: bool,
    speech_started_ms: Option<u64>,
    /// This run of speech already cut once.
    speech_latched: bool,
    /// A run passed the cut hold while the agent held the floor, and
    /// neither a cut nor its words settled it yet (FIX 4899).
    cut_pending: bool,
    last_observation_ms: Option<u64>,
    audience_read: bool,
    audience_revision: u64,
}

impl Floor {
    /// Whether the call ended.
    #[must_use]
    pub fn is_ended(&self) -> bool {
        self.ended
    }

    /// The revision a reply or a prepared recall is made at now.
    #[must_use]
    pub fn audience_revision(&self) -> u64 {
        self.audience_revision
    }

    /// Whether the audience was read and is held: when it is not, the next
    /// read is [`AudienceRead::First`].
    #[must_use]
    pub fn audience_was_read(&self) -> bool {
        self.audience_read
    }

    /// The live reply's number, if one is live.
    #[must_use]
    pub fn live_reply(&self) -> Option<u64> {
        self.reply.map(|reply| reply.epoch)
    }

    /// Starts the next reply, after a final or for an opening line said by
    /// the agent, with the audience read for it. Returns its number.
    ///
    /// # Errors
    /// [`FloorRefusal::Ended`], [`FloorRefusal::ReplyStillLive`] (a final
    /// is never taken while a reply is live: no silent replacement
    /// mislabelled as a cut), [`FloorRefusal::EpochExhausted`],
    /// [`FloorRefusal::AudienceUnreadable`],
    /// [`FloorRefusal::AudienceRevisionExhausted`].
    pub fn start_reply(&mut self, audience: AudienceRead) -> Result<u64, FloorRefusal> {
        if self.ended {
            return Err(FloorRefusal::Ended);
        }
        if self.reply.is_some() {
            return Err(FloorRefusal::ReplyStillLive);
        }
        let next = self.epoch.checked_add(1).ok_or(FloorRefusal::EpochExhausted)?;
        if audience == AudienceRead::Unreadable {
            return Err(FloorRefusal::AudienceUnreadable);
        }
        self.observe_audience(audience)?;
        self.epoch = next;
        self.reply = Some(LiveReply { epoch: next, text_done: false, sound_open: true, drained: false });
        Ok(next)
    }

    /// Whether a part of the reply's text for `epoch` goes on: only the
    /// live reply's, before its text is done, while its sound is open.
    #[must_use]
    pub fn admits_reply_text(&self, epoch: u64) -> bool {
        !self.ended
            && self.reply.is_some_and(|reply| reply.epoch == epoch && !reply.text_done && reply.sound_open)
    }

    /// The reply's text is done, whole, broken off or failed (FIX 7808): no
    /// clause follows. `false` for a reply that is not the live one.
    pub fn reply_text_done(&mut self, epoch: u64) -> bool {
        match self.reply.as_mut() {
            Some(reply) if !self.ended && reply.epoch == epoch && !reply.text_done => {
                reply.text_done = true;
                true
            }
            _ => false,
        }
    }

    /// Whether a chunk of sound made for reply `epoch` may be played: the
    /// call is live, the reply is the live one and its sound is open.
    /// Checked when a chunk is queued and again right before it is played;
    /// who may hear it is the spine's check beside this one.
    #[must_use]
    pub fn admits_sound(&self, epoch: u64) -> bool {
        !self.ended
            && self.reply.is_some_and(|reply| reply.sound_open && reply.epoch == epoch && epoch == self.epoch)
    }

    /// A voice-activity observation at `now_ms`. `speaking` says the person
    /// spoke all the time since the last one; any silence resets the hold.
    /// One cut per run of speech; time going back is refused. Speech held
    /// past the cut hold while the agent holds the floor is a pending cut
    /// (FIX 4899); it cuts once held to the sustained hold, or once its
    /// words are not a listener's sound ([`Self::observe_words`]). A run
    /// that ends in silence stops nothing. Idle speech, or speech after the
    /// player drained, does not spend the run's cut.
    ///
    /// # Errors
    /// [`FloorRefusal::Ended`], [`FloorRefusal::TimeMovedBackwards`].
    pub fn observe_speech(
        &mut self,
        now_ms: u64,
        speaking: bool,
        holds: FloorHolds,
    ) -> Result<Option<StopPlan>, FloorRefusal> {
        if self.ended {
            return Err(FloorRefusal::Ended);
        }
        if self.last_observation_ms.is_some_and(|last| now_ms < last) {
            return Err(FloorRefusal::TimeMovedBackwards);
        }
        self.last_observation_ms = Some(now_ms);
        if !speaking {
            self.speech_started_ms = None;
            self.speech_latched = false;
            return Ok(None);
        }
        let started = *self.speech_started_ms.get_or_insert(now_ms);
        let held = now_ms - started;
        if self.speech_latched || held < holds.cut_hold_ms || !self.agent_holds_floor() {
            return Ok(None);
        }
        self.cut_pending = true;
        if held < holds.sustained_ms {
            return Ok(None);
        }
        Ok(Some(self.cut_by_speaker()))
    }

    /// The person's words, before the spine prepares them (FIX 4899). Words
    /// that are not a listener's sound, heard while a cut is pending, take
    /// the floor. A partial that can still become a listener's sound ("I"
    /// of "I see") is undecided. A listener's sound, final, while the agent
    /// holds the floor starts no reply. Words with no cut pending, words of
    /// an utterance not open, and every word once the player drained are
    /// prepared as usual; a final after the drain is an answer, and when a
    /// verdict still out keeps the drained reply, the final cuts it.
    pub fn observe_words(
        &mut self,
        kind: WordsKind,
        text: &str,
        utterance_open: bool,
        listen: &ListenWords,
    ) -> FloorWords {
        if self.ended || kind == WordsKind::Other || !utterance_open {
            return FloorWords::Prepare;
        }
        if !self.agent_holds_floor() {
            return if kind == WordsKind::Final && self.reply.is_some() {
                FloorWords::Cut(self.cut_by_speaker())
            } else {
                FloorWords::Prepare
            };
        }
        if !has_words(text) {
            return FloorWords::Prepare;
        }
        if kind == WordsKind::Partial && listen.may_become_listener_sound(text) {
            return FloorWords::Prepare;
        }
        if !listen.is_listener_sound(text) {
            return if self.cut_pending {
                FloorWords::Cut(self.cut_by_speaker())
            } else {
                FloorWords::Prepare
            };
        }
        self.cut_pending = false;
        FloorWords::ListenerSound
    }

    /// The player drained reply `epoch`. After its text was done this ends
    /// the agent's hold on the floor (FIX 4899); the reply ends here unless
    /// a verdict is still out. `Ok(false)` for a reply that is not live.
    ///
    /// # Errors
    /// [`FloorRefusal::ReplyStillPending`] while the text or a verdict is
    /// still coming; the floor is released all the same once the text is.
    pub fn playout_drained(&mut self, epoch: u64, verdicts_out: bool) -> Result<bool, FloorRefusal> {
        let Some(reply) = self.reply.as_mut().filter(|reply| reply.epoch == epoch) else {
            return Ok(false);
        };
        if reply.text_done {
            reply.drained = true;
            self.cut_pending = false;
        }
        if !reply.text_done || verdicts_out {
            return Err(FloorRefusal::ReplyStillPending);
        }
        self.reply = None;
        self.cut_pending = false;
        Ok(true)
    }

    /// The output of reply `epoch` could not go on (a clause not spoken, a
    /// verdict that could not run, a part refused): it stops. `None` for a
    /// reply that is not live.
    pub fn output_failed(&mut self, epoch: u64) -> Option<StopPlan> {
        (!self.ended && self.live_reply() == Some(epoch)).then(|| self.stop(StopReason::OutputFailed, true))
    }

    /// A verdict said stop for reply `epoch`. `cancel_reply` false lets the
    /// model call drain while its sound stays closed. `None` for a reply
    /// that is not live.
    pub fn verdict_stops(&mut self, epoch: u64, cancel_reply: bool) -> Option<StopPlan> {
        (!self.ended && self.live_reply() == Some(epoch)).then(|| self.stop(StopReason::Verdict, cancel_reply))
    }

    /// The roster was read again because someone joined, left or was
    /// named. A change moves the audience revision and cuts a live reply.
    ///
    /// # Errors
    /// [`FloorRefusal::Ended`], [`FloorRefusal::AudienceRevisionExhausted`].
    pub fn roster_refreshed(&mut self, audience: AudienceRead) -> Result<RosterChange, FloorRefusal> {
        if self.ended {
            return Err(FloorRefusal::Ended);
        }
        let changed = self.observe_audience(audience)?;
        let stop = (changed && self.reply.is_some()).then(|| self.stop(StopReason::RosterChanged, true));
        Ok(RosterChange { audience_revision: self.audience_revision, changed, stop })
    }

    /// Someone entered the place (FIX 1389): everything made before was
    /// made for an audience without them, so the revision moves even when
    /// the people read the same, and a live reply stops before the next
    /// chunk. Nothing runs again on its own.
    ///
    /// # Errors
    /// [`FloorRefusal::Ended`], [`FloorRefusal::AudienceRevisionExhausted`].
    pub fn someone_entered(&mut self, audience: AudienceRead) -> Result<RosterChange, FloorRefusal> {
        if self.ended {
            return Err(FloorRefusal::Ended);
        }
        if !self.observe_audience(audience)? {
            self.move_audience_revision()?;
        }
        let stop = self.reply.is_some().then(|| self.stop(StopReason::RosterChanged, true));
        Ok(RosterChange { audience_revision: self.audience_revision, changed: true, stop })
    }

    /// The call ends: the plan tells the player the call ended, never a
    /// false cut. Again is harmless and gives the plan again.
    pub fn end(&mut self) -> StopPlan {
        let plan = self.stop(StopReason::Ended, true);
        self.ended = true;
        self.speech_started_ms = None;
        self.speech_latched = false;
        self.last_observation_ms = None;
        plan
    }

    /// A reply is live and the player has not drained it.
    fn agent_holds_floor(&self) -> bool {
        self.reply.is_some_and(|reply| !reply.drained)
    }

    /// The person took the floor: one cut per run of speech.
    fn cut_by_speaker(&mut self) -> StopPlan {
        let plan = self.stop(StopReason::Speaker, true);
        self.speech_latched = self.speech_started_ms.is_some();
        plan
    }

    /// Retires the live reply's number; saturation never reuses one, since
    /// the sound is closed here and the next start needs a checked step.
    fn stop(&mut self, reason: StopReason, cancel_reply: bool) -> StopPlan {
        self.cut_pending = false;
        let epoch = self.live_reply();
        if epoch.is_some() {
            self.epoch = self.epoch.saturating_add(1);
        }
        if cancel_reply {
            self.reply = None;
        } else if let Some(reply) = self.reply.as_mut() {
            reply.sound_open = false;
        }
        StopPlan::new(epoch, reason, cancel_reply)
    }

    /// The first read moves nothing; a different or unreadable one moves
    /// the revision.
    fn observe_audience(&mut self, audience: AudienceRead) -> Result<bool, FloorRefusal> {
        let changed = match audience {
            AudienceRead::Different | AudienceRead::Unreadable => true,
            AudienceRead::First | AudienceRead::Same => false,
        };
        if changed {
            self.move_audience_revision()?;
        }
        self.audience_read = audience != AudienceRead::Unreadable;
        Ok(changed)
    }

    fn move_audience_revision(&mut self) -> Result<(), FloorRefusal> {
        self.audience_revision =
            self.audience_revision.checked_add(1).ok_or(FloorRefusal::AudienceRevisionExhausted)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn holds() -> FloorHolds {
        FloorHolds::new(120, 600).expect("defaults")
    }

    fn speaking(floor: &mut Floor, at: u64) -> Option<StopPlan> {
        floor.observe_speech(at, true, holds()).expect("observed")
    }

    #[test]
    fn the_cut_hold_is_kept_inside_100_to_150_ms() {
        assert_eq!(FloorHolds::new(99, 600), Err(FloorRefusal::CutHoldOutOfRange));
        assert_eq!(FloorHolds::new(151, 600), Err(FloorRefusal::CutHoldOutOfRange));
        assert!(FloorHolds::new(100, 600).is_ok() && FloorHolds::new(150, 600).is_ok());
    }

    #[test]
    fn fix_4899_sustained_speech_cuts_and_a_short_run_does_not() {
        let mut floor = Floor::default();
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        assert!(speaking(&mut floor, 0).is_none());
        assert!(speaking(&mut floor, 599).is_none(), "pending, not yet sustained");
        let plan = speaking(&mut floor, 600).expect("sustained speech cuts");
        assert_eq!(plan.epoch(), Some(epoch));
        assert_eq!(plan.reason(), StopReason::Speaker);
        assert!(!floor.admits_sound(epoch), "late sound of the retired reply is dropped (VOICE-I3)");
        assert!(!floor.admits_reply_text(epoch));
        assert!(speaking(&mut floor, 900).is_none(), "one cut per run of speech");
        let mut floor = Floor::default();
        floor.start_reply(AudienceRead::First).expect("starts");
        assert!(speaking(&mut floor, 0).is_none());
        assert!(speaking(&mut floor, 300).is_none());
        assert!(floor.observe_speech(310, false, holds()).expect("silence").is_none());
        assert!(floor.live_reply().is_some(), "a run that ends in silence stops nothing");
    }

    #[test]
    fn idle_speech_does_not_spend_the_cut_of_its_run() {
        let mut floor = Floor::default();
        for at in [0, 119, 120, 400] {
            assert!(speaking(&mut floor, at).is_none());
        }
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        assert!(speaking(&mut floor, 599).is_none());
        let plan = speaking(&mut floor, 600).expect("the same run cuts the new reply");
        assert_eq!(plan.epoch(), Some(epoch));
    }

    #[test]
    fn fix_4899_words_settle_a_pending_cut() {
        let listen = ListenWords::shipped();
        let mut floor = Floor::default();
        floor.start_reply(AudienceRead::First).expect("starts");
        assert!(speaking(&mut floor, 0).is_none());
        assert!(speaking(&mut floor, 130).is_none(), "pending");
        assert_eq!(floor.observe_words(WordsKind::Partial, "i", true, &listen), FloorWords::Prepare);
        assert!(matches!(floor.observe_words(WordsKind::Partial, "wait stop", true, &listen), FloorWords::Cut(_)));

        let mut floor = Floor::default();
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        assert!(speaking(&mut floor, 0).is_none());
        assert!(speaking(&mut floor, 130).is_none());
        assert_eq!(floor.observe_words(WordsKind::Final, "mm-hmm", true, &listen), FloorWords::ListenerSound);
        // The old rule, kept: the run's speech still cuts once sustained, whatever
        // it says (session.rs lines 33 to 37). The brief's sentence 3 reads
        // otherwise; that choice is the spine's (PORTED.md, LEAD.md).
        assert!(speaking(&mut floor, 599).is_none());
        assert!(speaking(&mut floor, 600).is_some_and(|plan| plan.epoch() == Some(epoch)));
    }

    #[test]
    fn words_with_no_pending_cut_are_prepared_and_a_final_is_refused_while_a_reply_is_live() {
        let listen = ListenWords::shipped();
        let mut floor = Floor::default();
        floor.start_reply(AudienceRead::First).expect("starts");
        assert_eq!(floor.observe_words(WordsKind::Partial, "wait stop", true, &listen), FloorWords::Prepare);
        assert_eq!(floor.observe_words(WordsKind::Final, "wait", false, &listen), FloorWords::Prepare);
        assert_eq!(floor.start_reply(AudienceRead::Same), Err(FloorRefusal::ReplyStillLive));
    }

    #[test]
    fn fix_4899_a_drain_after_the_text_releases_the_floor() {
        let listen = ListenWords::shipped();
        let mut floor = Floor::default();
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        assert_eq!(floor.playout_drained(epoch, false), Err(FloorRefusal::ReplyStillPending));
        assert!(floor.reply_text_done(epoch));
        assert_eq!(floor.playout_drained(epoch, true), Err(FloorRefusal::ReplyStillPending));
        assert!(speaking(&mut floor, 0).is_none());
        assert!(speaking(&mut floor, 700).is_none(), "speech after the drain does not cut");
        assert!(matches!(floor.observe_words(WordsKind::Final, "yeah", true, &listen), FloorWords::Cut(_)), "a final after the drain is an answer and releases the kept reply");
        assert_eq!(floor.live_reply(), None);
        let next = floor.start_reply(AudienceRead::Same).expect("next reply");
        assert!(floor.reply_text_done(next));
        assert_eq!(floor.playout_drained(next, false), Ok(true));
        assert_eq!(floor.playout_drained(next, false), Ok(false));
    }

    #[test]
    fn time_going_back_and_an_ended_call_are_refused() {
        let mut floor = Floor::default();
        assert!(speaking(&mut floor, 10).is_none());
        assert_eq!(floor.observe_speech(9, true, holds()), Err(FloorRefusal::TimeMovedBackwards));
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        let plan = floor.end();
        assert_eq!((plan.epoch(), plan.reason()), (Some(epoch), StopReason::Ended));
        assert_eq!(floor.end().epoch(), None, "ending again is harmless");
        assert_eq!(floor.start_reply(AudienceRead::Same), Err(FloorRefusal::Ended));
        assert_eq!(floor.observe_speech(20, true, holds()), Err(FloorRefusal::Ended));
    }

    #[test]
    fn a_verdict_without_cancel_closes_the_sound_and_keeps_the_reply() {
        let mut floor = Floor::default();
        let epoch = floor.start_reply(AudienceRead::First).expect("starts");
        let plan = floor.verdict_stops(epoch, false).expect("live");
        assert_eq!(plan.reason(), StopReason::Verdict);
        assert_eq!(floor.live_reply(), Some(epoch));
        assert!(!floor.admits_sound(epoch) && !floor.admits_reply_text(epoch));
        assert!(floor.verdict_stops(epoch + 7, true).is_none());
        assert!(floor.output_failed(epoch).is_some());
        assert!(floor.output_failed(epoch).is_none());
    }

    #[test]
    fn fix_1389_an_entry_moves_the_revision_and_cuts_a_live_reply() {
        let mut floor = Floor::default();
        floor.start_reply(AudienceRead::First).expect("starts");
        assert_eq!(floor.audience_revision(), 0);
        let change = floor.someone_entered(AudienceRead::Same).expect("entered");
        assert_eq!((change.audience_revision, change.changed), (1, true));
        assert_eq!(change.stop.map(|plan| plan.reason()), Some(StopReason::RosterChanged));
        let same = floor.roster_refreshed(AudienceRead::Same).expect("read");
        assert_eq!((same.audience_revision, same.changed, same.stop), (1, false, None));
        let gone = floor.roster_refreshed(AudienceRead::Unreadable).expect("read");
        assert_eq!((gone.audience_revision, gone.changed), (2, true));
        assert_eq!(floor.start_reply(AudienceRead::Unreadable), Err(FloorRefusal::AudienceUnreadable));
    }

    #[test]
    fn the_state_is_a_plain_value_the_spine_carries() {
        let mut floor = Floor::default();
        floor.start_reply(AudienceRead::First).expect("starts");
        let bytes = postcard::to_allocvec(&floor).expect("encodes");
        let back: Floor = postcard::from_bytes(&bytes).expect("decodes");
        assert_eq!(back, floor);
    }
}
