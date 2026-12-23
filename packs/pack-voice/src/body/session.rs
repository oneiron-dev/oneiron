//! `voice.session`: one part of a call in, the parts that follow from it out (`// CHOICE[VOICE-G1]`). The spine
//! over the pure modules: the floor decides, the ledger remembers what was played, and every word and every
//! sound comes from a nested call. Old code: the drivers `voice_cascade/session.rs`, `voice_host/speech.rs`,
//! `voice_host/brain.rs`, `voice_host/record.rs` and `voice_host/media_bridge.rs`, whose rules sit in the modules
//! this file calls.
//!
//! What the state holds travels to the caller and back: the floor, the sound of an utterance that has not ended,
//! the words heard of it so far, the roster, the ledger of the reply that plays and of a stopped reply that waits
//! for the player's acknowledgement, and the turns owed to the pack `talk`.
//!
//! WHAT A CALLER HANDS BACK IS DATA, NEVER TRUTH. The state names its call, the proved actor it was handed to, the
//! place and a sequence number that only grows; the pack keeps one small row for each live call ([`CallRow`]: the
//! call's id, the last sequence, a digest of the last state and whether turns are owed; no word, no sound). A state is taken only when it
//! is the one the row names, handed back by that actor at that place: an older state, a changed one, another
//! caller's or another place's is refused before any field of it is used. The row is put with every part that is
//! done and deleted by the part that ends the call. A caller that goes without an end leaves its row: it is live
//! for a ceiling of the code after its last part (`CALL_ROW_LIVE_MS`), and the next start of that person at that
//! place deletes it, unless the row says that turns of its call are still owed.

use super::say::{is_absent, sound_part};
use super::{At, Inner, done, held, refused};
use crate::clauses::{ClauseCutter, first_sentence};
use crate::called::{
    AskArgs, Bind, CallAnswered, Finish, JudgeArgs, Mark, Message, Part, Reply, Role, TurnEnd,
    TurnPost, TurnPosted, Verdict, WAV, call_of, names, text_message, texts,
};
use crate::floor::{AudienceRead, Floor, FloorRefusal, FloorWords, WordsKind};
use crate::forms::{CallRow, CallStart, PartIn, PartOut, SessionPart, SessionParts, call_is_live, call_key, calls_of, read_exactly, roster_of};
use crate::heard::{HeardBasis, HeardCoverage, HeardLedger, HeardPlayback, heard_note};
use crate::pcm::{CutUtterance, PcmFormat, UtteranceBuffer};
use crate::speakable::pieces;
use crate::speech_answer::{HeardWords, MAX_SPOKEN_CLIP_BYTES, heard_words};
use crate::stop_plan::{StopPlan, StopReason, StopStep};
use crate::{keys, kinds, purposes, receipt_words, words};
use base64::Engine;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, RowKey};
use core_pack_api::{ActInput, Answer, Audience};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Stands for the text of a reply that a verdict cut away, where only its presence is asked about.
const CUT_BY_VERDICT_MARK: char = '\u{2026}';

/// The form of the state, as its first byte says it: a state of another form is not read.
const STATE_FORM: u8 = 4;

fn digest_of(state: &[u8]) -> Id {
    Id::of(purposes::CALL_STATE, &[state])
}

/// Ceilings of what a state handed in may hold, set high: a state is data from the caller, and each entry of these
/// lists is one nested call. A state past one is not a state this pack handed out.
pub const MAX_OWED_TURNS: usize = 1_024;
pub const MAX_HEARD_STRETCHES: usize = 4_096;
/// Stretches of words kept in the state while a reply that is still live keeps them from being answered: a
/// ceiling in code, so the state does not grow with the length of a reply.
pub const MAX_FINALS_KEPT: usize = 16;

/// A call between two parts.
#[derive(Clone, Serialize, Deserialize)]
struct CallState {
    /// The call's id, made from the act that started it.
    session: Id,
    /// The proved actor the state was handed to, and the place of the call: a state is taken back from no other
    /// and nowhere else.
    actor: Id,
    place: Place,
    /// One more with every part that is done: the row names the last.
    sequence: u64,
    start: CallStart,
    started: Moment,
    floor: Floor,
    utterance: UtteranceBuffer,
    /// The words of the utterance's stretches: one for each cut at `voice.utterance.max_seconds`. They stay
    /// until a reply to them is made (or they are a listener's sound): a final whose reply could not be made, or
    /// that met a reply still live, is kept for the next ended sound.
    heard: Vec<String>,
    /// The words in `heard` were told (`Heard`) by a part whose reply was then refused: they are not told twice.
    final_told: bool,
    roster: Vec<Audience>,
    last_at_ms: u64,
    reply: Option<ReplyOut>,
    /// A reply that was stopped, until what the person heard of it settles: on the player's acknowledgement of
    /// the stop (a `Played` of that reply after it), or on the count known when the next reply starts or the
    /// call ends (FIX 4899).
    stopped: Option<ReplyOut>,
    /// What the person heard of the reply before this one, for the next reply's model (FIX 4899).
    heard_note: Option<String>,
    /// Turns not written yet. Both turns of an exchange are written when its reply is over: at its drain, at its
    /// cut, or with the next part that settles.
    owed: VecDeque<OwedTurn>,
}

/// The reply that plays: what was handed to speech, clause by clause, what was written, and what was played.
#[derive(Clone, Serialize, Deserialize)]
struct ReplyOut {
    ledger: HeardLedger,
    /// The clauses judged and not handed out yet, in order: one is spoken and handed out a part, and only while
    /// the roster of that part is the roster the reply was made for.
    pending: VecDeque<String>,
    /// The sentences of the reply that PASSED their verdict, and nothing else: every sentence was judged by the
    /// part that made the reply, before any state was answered ([`At::judged`]).
    written: String,
    /// A rule stopped the sentence that followed `written`: that sentence and everything after it is in no
    /// state, and the reply is stopped when the clauses before it are out.
    cut_by_verdict: bool,
    /// How the reply's model call ended: only a stop completes an answer (FIX 7808).
    stopped_itself: bool,
    played: Option<u64>,
    /// The roster changed when it stopped: what was heard of it is not told to a reply for the new audience.
    audience_moved: bool,
    /// Turns were kept at the moment it was stopped: a turn made while the keeping was off is not written later.
    turn_kept: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct OwedTurn {
    text: String,
    complete: bool,
    /// The key the turn is posted once under ([`once_key`]).
    once: Id,
}

/// Whose turn of an exchange: the person's words, then the agent's reply to them.
#[derive(Clone, Copy)]
enum TurnOf {
    Person = 0,
    Agent = 1,
}

/// The key a turn is posted ONCE under: made from the call, the exchange (the number of its reply) and the turn's
/// place in it. The two turns of an exchange are posted by two nested acts that commit apart, and a part that is
/// refused after one of them is handed in again under a fresh act: the same turn then carries the same key, so
/// the pack `talk` writes it once, and an exchange that was half posted is finished, never doubled.
fn once_key(session: Id, exchange: u64, turn: TurnOf) -> Id {
    Id::of(purposes::TURN, &[session.to_stored().as_slice(), &exchange.to_be_bytes(), &[turn as u8]])
}

/// Whether a part exists to settle the turns owed, or only tries them on its way.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Settling {
    /// The part settles: a first write that is refused refuses the part.
    Settles,
    /// The part must not fail or wait for a turn (a cut): a refused write stays owed.
    Tries,
}

/// What the pack `egress-policy` said of one sentence.
enum Judged {
    Deliver,
    Stop,
    /// That pack is not installed: no rule of it can be in force, and no further sentence is asked about.
    NoRuleCanStand,
}

/// What one part gives out, and the word its receipt ends in.
#[derive(Default)]
struct Run {
    out: Vec<PartOut>,
    word: Option<Name>,
    /// What stands if work after it is refused: the state, the parts and the word at the last moment a stop or
    /// the end of the call had been told and nothing after it was done. A stop to the player and the end of a
    /// call are ANSWERED, whatever the same part fails at afterwards.
    kept: Option<(CallState, usize, Option<Name>)>,
}

impl Run {
    fn tells_a_stop(&self) -> bool {
        self.out.iter().any(|out| matches!(out, PartOut::StopPlaying { .. } | PartOut::Ended))
    }

    /// Keeps what stands now, if a stop or the end of the call was told: work after this may fail.
    fn keep(&mut self, state: &CallState) {
        if self.tells_a_stop() {
            self.kept = Some((state.clone(), self.out.len(), self.word.clone()));
        }
    }

    /// After a stop told in this part, the part starts no nested call that can be held: a part that told a stop
    /// is ANSWERED (`NotDone` beside the stop), so a held inner act would outlive it with its input (VOICE-N3).
    /// The work left (`what`) is refused here, and the part sent next does it. (A turn's post is not stopped: its
    /// hold is taken as the turn written, and its input is the turn.)
    fn holds_nothing_after_a_stop(&self, what: &str) -> Result<(), Refusal> {
        if !self.tells_a_stop() {
            return Ok(());
        }
        Err(Refusal::new(words::LEFT_FOR_THE_NEXT_PART, format!("this part told a stop, and starts no nested call that can be held after it: {what} is left for the part sent next")))
    }
}

fn part_refused(why: impl Into<String>) -> Refusal {
    Refusal::new(words::PART_REFUSED, why)
}

fn floor_refused(refusal: FloorRefusal) -> Refusal {
    match refusal {
        FloorRefusal::Ended => Refusal::new(words::CALL_ENDED, "the call has ended; start a new one"),
        other => part_refused(format!("the floor refused this part: {other:?}")),
    }
}

impl CallState {
    fn read(bytes: &[u8]) -> Result<CallState, Refusal> {
        let unreadable = || Refusal::new(words::STATE_UNREADABLE, "the state handed in is not the state this pack handed out with the part before");
        let state: CallState = match bytes.split_first() {
            Some((&STATE_FORM, rest)) => read_exactly(rest).ok_or_else(unreadable)?,
            _ => return Err(unreadable()),
        };
        if state.owed.len() > MAX_OWED_TURNS || state.heard.len() > MAX_HEARD_STRETCHES {
            return Err(Refusal::new(words::STATE_UNREADABLE, format!("the state handed in holds more than {MAX_OWED_TURNS} turns owed or {MAX_HEARD_STRETCHES} stretches heard (MAX_OWED_TURNS, MAX_HEARD_STRETCHES)")));
        }
        Ok(state)
    }

    fn encode(&self) -> Vec<u8> {
        let mut bytes = vec![STATE_FORM];
        bytes.extend(postcard::to_allocvec(self).expect("plain data"));
        bytes
    }
}

/// The words of a reply the player confirmed as played: none where it reported no count (what was handed out is
/// an upper bound, never a record of words said).
fn confirmed(playback: &HeardPlayback) -> String {
    if playback.basis == HeardBasis::PlayerReport { playback.heard_text() } else { String::new() }
}

fn not_the_state_handed_out() -> Refusal {
    Refusal::new(words::STATE_UNREADABLE, "the state handed in is not the state this pack last handed out for this call to this caller at this place; hand in the state of the part before, once")
}

impl At<'_> {
    pub(super) fn session(&self, asked: SessionPart, audience: &[Audience]) -> Result<Answer, Refusal> {
        let roster = roster_of(audience);
        let mut run = Run::default();
        let (mut state, row_before) = match (&asked.state, &asked.part) {
            (None, PartIn::Start(start)) => {
                let format = PcmFormat::new(start.sample_rate, start.channels)
                    .map_err(|why| Refusal::new(words::SOUND_REFUSED, format!("the start names sound this pack cannot take ({why:?})")))?;
                let mut floor = Floor::default();
                floor.roster_refreshed(AudienceRead::First).map_err(floor_refused)?;
                let session = Id::of(purposes::CALL, &[self.cx.act.to_stored().as_slice()]);
                let state = CallState { session, actor: self.cx.actor.id, place: self.cx.place, sequence: 0, start: start.clone(), started: self.cx.at, floor, utterance: UtteranceBuffer::new(format), heard: Vec::new(), final_told: false, roster: roster.clone(), last_at_ms: asked.at_ms, reply: None, stopped: None, heard_note: None, owed: VecDeque::new() };
                (state, Expected::Absent)
            }
            (None, _) => return Err(Refusal::new(words::NOT_STARTED, "the first part of a call is its start: it carries no state")),
            (Some(_), PartIn::Start(_)) => return Err(Refusal::new(words::NOT_STARTED, "a start carries no state: a call starts once")),
            (Some(bytes), _) => self.state_handed_back(bytes)?,
        };
        // A start clears what this person's earlier calls left at this place: the row of a call whose caller went
        // without an end (it crashed, or never hung up) and that no part has touched for the ceiling. Each is
        // deleted only as this act read it: a part that came back to it in the meantime wins. A row at another
        // place is left: this act was judged at its own place, and deletes nowhere else. A row that says
        // turns are owed is spared, whatever its age: the turns are in the caller's state alone, and without the
        // row the part that writes them (a `HangUp` again, of a call that ended) would be refused and they lost.
        let stale: Vec<(RowKey, Expected)> = if matches!(asked.part, PartIn::Start(_)) {
            let rows = self.view.scan(&kinds::CALL, &calls_of(self.cx.actor.id)).into_iter();
            rows.filter(|(_, row)| row.kind == kinds::CALL && row.place == self.cx.place && !call_is_live(row.stamp.when, self.cx.at) && !row.read_in_form::<CallRow>().is_ok_and(|call| call.turns_owed)).map(|(key, row)| (RowKey::new(kinds::CALL, key), Expected::Version(row.version()))).collect()
        } else {
            Vec::new()
        };
        // An ended call takes one part more: a `HangUp` again, which writes the turns its end could not.
        let ended = state.floor.is_ended();
        if ended && asked.part != PartIn::HangUp {
            return Err(floor_refused(FloorRefusal::Ended));
        }
        if asked.at_ms < state.last_at_ms {
            return Err(part_refused("this part's moment is earlier than the moment of the part before"));
        }
        // Who can hear, as the frame of THIS part names it. Someone who was not there before entered: everything
        // made before was made for an audience without them (FIX 1389), so a live reply stops before another
        // chunk is played, and what the person heard of it is not carried to a reply for the new audience.
        if !ended && roster != state.roster {
            // Both rosters are sorted ([`roster_of`]).
            let entered = roster.iter().any(|listener| state.roster.binary_search(listener).is_err());
            let change = if entered { state.floor.someone_entered(AudienceRead::Different) } else { state.floor.roster_refreshed(AudienceRead::Different) }.map_err(floor_refused)?;
            state.roster = roster;
            if let Some(plan) = change.stop {
                self.stopped(&mut state, plan, &mut run);
            }
            state.heard_note = None;
            if let Some(stopped) = state.stopped.as_mut() {
                stopped.audience_moved = true;
            }
        }
        // The stop of a roster change is told whatever the part's own work does: if that work is refused, the
        // part is answered with the stop and `NotDone`, nothing else of it is taken, and it is sent again.
        run.keep(&state);
        if let Err(refusal) = self.work(&mut state, asked.part, asked.at_ms, &mut run) {
            let Some((kept, parts, word)) = run.kept.take() else { return Err(refusal) };
            state = kept;
            run.out.truncate(parts);
            run.word = word;
            run.out.push(PartOut::NotDone { word: refusal.word, why: refusal.why });
        }
        state.last_at_ms = asked.at_ms;
        state.sequence = state.sequence.checked_add(1).ok_or_else(|| part_refused("the call has had more parts than its sequence counts; start a new call"))?;
        let bytes = state.encode();
        // The call's row names the state handed out now; the part that ends the call deletes it (an end that
        // left turns owed keeps it until a `HangUp` again has written them). The row as this
        // act read it is expected still to stand: of two parts that hand in the same state, one is refused.
        let key = call_key(state.actor, state.session);
        let batch = stale.into_iter().fold(Batch::new().expect(key.clone(), row_before), |batch, (key, as_read)| batch.expect(key.clone(), as_read).delete(key));
        let batch = if state.floor.is_ended() && state.owed.is_empty() {
            batch.delete(key)
        } else {
            // Only an ENDED call is marked as owing turns: a live call owes the person's turn for the whole length
            // of every reply, and a row so marked would outlive a caller who left mid-reply.
            let row = CallRow { session: state.session, sequence: state.sequence, digest: digest_of(&bytes), started: state.started, turns_owed: state.floor.is_ended() && !state.owed.is_empty() };
            batch.put(Draft::in_form(key, kinds::CALL, self.cx.place, &row).map_err(|_| part_refused("the call's row does not encode"))?)
        };
        let answer = Answer { batch, ..done(&SessionParts { state: bytes, parts: run.out }) };
        Ok(match run.word {
            Some(word) => answer.ending_in(word),
            None => answer,
        })
    }

    /// The part's own work, after who can hear was settled. No part waits on an inner act: one that is held ends
    /// the part refused ([`held`]), and it is sent again.
    fn work(&self, state: &mut CallState, part: PartIn, at_ms: u64, run: &mut Run) -> Result<(), Refusal> {
        // A call whose keeping is off does not start, does not hear and does not speak; the parts that stop and
        // end a call are taken.
        if matches!(part, PartIn::Start(_) | PartIn::Sound { .. } | PartIn::More { .. }) {
            self.served_only_while_kept()?;
        }
        match part {
            PartIn::Start(_) => self.announce_transcription(state, run),
            PartIn::Roster => {}
            PartIn::Sound { pcm, stopped } => self.sound(state, &pcm, stopped, at_ms, run)?,
            PartIn::Speaking { speaking, words } => self.speaking(state, speaking, &words, at_ms, run)?,
            PartIn::Played { epoch, samples } => {
                if let Some(reply) = state.reply.as_mut().filter(|reply| reply.ledger.epoch() == epoch) {
                    reply.played = Some(reply.played.unwrap_or(0).max(samples));
                } else if let Some(reply) = state.stopped.as_mut().filter(|reply| reply.ledger.epoch() == epoch) {
                    // The player's acknowledgement of the stop names what it played: the record settles on it.
                    reply.played = Some(reply.played.unwrap_or(0).max(samples));
                    self.settle_stopped(state);
                    self.post_owed(state, Settling::Tries).ok();
                }
            }
            PartIn::Drained { epoch } => self.drained(state, epoch)?,
            PartIn::OutputFailed { epoch } => {
                if let Some(plan) = state.floor.output_failed(epoch) {
                    self.stopped(state, plan, run);
                }
            }
            // The end of the call is told first. Turns its end cannot write stay owed, the call's row stays with
            // them, and a `HangUp` again writes them: the end waits on no turn and is never lost to one.
            PartIn::HangUp => {
                let plan = state.floor.end();
                self.stopped(state, plan, run);
                let unsettled = self.post_owed(state, Settling::Settles).err().or_else(|| (!state.owed.is_empty()).then(|| part_refused("turns of the call are still owed")));
                if let Some(refusal) = unsettled {
                    run.out.push(PartOut::NotDone { word: refusal.word, why: refusal.why });
                }
            }
            // The next clause of the live reply. A roster that changed since the part before has cut the reply
            // before this: then nothing of it is live and no sound is handed out.
            PartIn::More { epoch } => {
                if state.reply.as_ref().is_some_and(|reply| reply.ledger.epoch() == epoch) {
                    self.release(state, run)?;
                }
            }
        }
        Ok(())
    }

    /// The state a caller hands back, taken only as the one the call's row names: the state this pack last handed
    /// out for that call to this proved actor at this place. Nothing of it is used before that is settled. With it,
    /// the row's version as this act read it.
    fn state_handed_back(&self, bytes: &[u8]) -> Result<(CallState, Expected), Refusal> {
        let state = CallState::read(bytes)?;
        if state.actor != self.cx.actor.id || state.place != self.cx.place {
            return Err(not_the_state_handed_out());
        }
        let Some(row) = self.view.get(&call_key(state.actor, state.session)).filter(|row| row.kind == kinds::CALL && row.place == self.cx.place) else {
            return Err(Refusal::new(words::CALL_ENDED, "no call of this state is live for this caller at this place: it has ended; start a new one"));
        };
        let kept: CallRow = row.read_in_form().map_err(|_| not_the_state_handed_out())?;
        if kept.session != state.session || kept.sequence != state.sequence || kept.digest != digest_of(bytes) {
            return Err(not_the_state_handed_out());
        }
        // A call no part touched for the ceiling is gone, as the sweep of a start takes it: it is not resumed. An
        // ended call that owes turns waits for its `HangUp` again however long it takes.
        if !kept.turns_owed && !call_is_live(row.stamp.when, self.cx.at) {
            return Err(Refusal::new(words::CALL_ENDED, "no part of this call came for longer than a live call waits: it has ended; start a new one"));
        }
        Ok((state, Expected::Version(row.version())))
    }

    /// Runs a stop's steps, each whatever the one before did, and settles the record of the reply it stopped:
    /// what was played, not what was written (VOICE-I6).
    fn stopped(&self, state: &mut CallState, plan: StopPlan, run: &mut Run) {
        for step in plan.steps() {
            match step {
                // The model call and the render of the reply ended with the act that made them, and the queue is
                // the caller's player, which drops it on `StopPlaying`. (A cut that reaches a call in flight is
                // the core's need G42.)
                StopStep::DropQueuedSound { .. } | StopStep::CancelReply { .. } | StopStep::CancelRender { .. } => {}
                StopStep::TellPlayerStop { epoch, reason } => {
                    let word = Name::new(reason.word());
                    run.out.push(PartOut::StopPlaying { epoch, word: word.clone() });
                    run.word = Some(word);
                }
                StopStep::TellCallEnded => {
                    run.out.push(PartOut::Ended);
                    run.word = Some(receipt_words::ENDED);
                }
            }
        }
        // An earlier stop that still waits for its acknowledgement settles on the count known.
        self.settle_stopped(state);
        if let Some(reply) = state.reply.take_if(|reply| plan.epoch() == Some(reply.ledger.epoch())) {
            // What the person heard of the stopped reply waits for the player's acknowledgement of the stop. A
            // reply a verdict stopped before it handed out any sound has none to acknowledge, and no
            // acknowledgement follows the end of the call: both settle here.
            let turn_kept = self.keeps_turns();
            let nothing_out = reply.ledger == HeardLedger::new(reply.ledger.epoch());
            state.stopped = Some(ReplyOut { turn_kept, ..reply });
            if matches!(plan.reason(), StopReason::Ended) || (nothing_out && matches!(plan.reason(), StopReason::Verdict)) {
                self.settle_stopped(state);
            }
        }
        // The turns owed are tried at once and the stop waits on none of them: one that is refused stays owed.
        self.post_owed(state, Settling::Tries).ok();
    }

    /// Settles the record of the stopped reply: what was PLAYED, not what was written (VOICE-I6). What was played
    /// is what the player CONFIRMED (a `Played` of that reply): with no count from it nothing of the reply is
    /// recorded as said. (The note for the next reply's model says "at most" of what was handed out then: a bound
    /// told to a model, not a record of words said.)
    fn settle_stopped(&self, state: &mut CallState) {
        let Some(reply) = state.stopped.take() else { return };
        let playback = reply.ledger.playback(reply.played);
        if !reply.audience_moved {
            // The note says whether text went unspoken, which the port reads from the length of what was written
            // alone. A reply a verdict cut wrote more than passed, and no byte of that is kept: one mark stands
            // for it, so the next reply's model is still told that the person did not hear the rest.
            let written = if reply.cut_by_verdict { format!("{}{CUT_BY_VERDICT_MARK}", reply.written) } else { reply.written };
            state.heard_note = heard_note(&playback, Some(&written));
        }
        // CHOICE[VOICE-2]: a reply that was cut is saved as an interrupted turn holding what was played. It is owed
        // only when turns were kept at the moment of the stop and still are.
        let said = confirmed(&playback);
        if !said.is_empty() && reply.turn_kept && self.keeps_turns() {
            state.owed.push_back(OwedTurn { text: said, complete: false, once: once_key(state.session, playback.epoch, TurnOf::Agent) });
        }
    }

    /// Sound the person made. At "I stopped speaking" the utterance is heard by the same part that ends it, and
    /// its words are answered. Speech over the agent's reply is counted for its length, unless its words are only
    /// a listener's sound.
    // CHOICE[VOICE-sustained]: the old session cut on ANY speech held to the sustained hold, whatever it said; the
    // pack's brief says a listener's sound does not take the floor however long. The brief's reading is built
    // here, in the spine: a run whose words so far are only a listener's sound is not counted as speech.
    fn sound(&self, state: &mut CallState, pcm: &[u8], stopped: bool, at_ms: u64, run: &mut Run) -> Result<(), Refusal> {
        let settings = self.settings();
        let holds = settings.floor_holds()?;
        let listen = settings.listen_words()?;
        let sound_refused = |why| Refusal::new(words::SOUND_REFUSED, format!("the sound does not fit the call's start ({why:?})"));
        if pcm.len() > MAX_SPOKEN_CLIP_BYTES {
            return Err(Refusal::new(words::SOUND_REFUSED, format!("one part carries more than {MAX_SPOKEN_CLIP_BYTES} bytes of sound (MAX_SPOKEN_CLIP_BYTES); hand it in in parts")));
        }
        let mut clips: Vec<CutUtterance> = state.utterance.accept_audio(pcm, settings.utterance_max_seconds()?).map_err(sound_refused)?;
        if stopped {
            clips.extend(state.utterance.cut().map_err(sound_refused)?);
        }
        if !clips.is_empty() {
            run.holds_nothing_after_a_stop("the hearing of this sound (send the same sound again)")?;
        }
        let mut told_before = std::mem::take(&mut state.final_told);
        let mut words_known = stopped;
        for clip in clips {
            match self.hear(&clip.wav)? {
                HeardWords::Final(text) => {
                    state.heard.push(text);
                    told_before = false;
                    words_known = true;
                }
                HeardWords::Endpoint => {}
            }
        }
        let heard = state.heard.join(" ");
        // The part describes sound that ended at `at_ms`: the person spoke from its first sample to its last. It
        // counts as speech over the reply only once its words are known and are not a listener's sound: sound
        // that was not heard yet (an utterance handed in in parts, before its end) is not classified, and takes
        // the floor by no hold (VOICE-I5: a listener's sound of any length changes nothing). Speech with no clear
        // word reaches the floor through the caller's own detection, the part `Speaking`.
        if words_known && !heard.is_empty() && !listen.is_listener_sound(&heard) {
            let lasted = state.utterance_format().played_ms(pcm.len() as u64);
            for moment in [at_ms.saturating_sub(lasted).max(state.last_at_ms), at_ms] {
                if let Some(plan) = state.floor.observe_speech(moment, true, holds).map_err(floor_refused)? {
                    self.stopped(state, plan, run);
                }
            }
        }
        if !stopped {
            return Ok(());
        }
        if heard.is_empty() {
            // The utterance said nothing: an endpoint. The run of speech ends and no reply starts.
            state.floor.observe_speech(at_ms, false, holds).map_err(floor_refused)?;
            return Ok(());
        }
        if !told_before {
            run.out.push(PartOut::Heard { text: heard.clone() });
        }
        let taken = state.floor.observe_words(WordsKind::Final, &heard, true, &listen);
        state.floor.observe_speech(at_ms, false, holds).map_err(floor_refused)?;
        match taken {
            // A listener's sound, of any length, changes nothing (VOICE-I5).
            FloorWords::ListenerSound => {
                state.heard.clear();
                return Ok(());
            }
            FloorWords::Cut(plan) => self.stopped(state, plan, run),
            FloorWords::Prepare => {}
        }
        // A stop this part told stands whatever the reply's making does: the sound is taken, its words are told
        // and kept in the state, and a reply that is refused is asked for again with an ended sound of no bytes.
        state.final_told = true;
        run.keep(state);
        state.final_told = false;
        run.holds_nothing_after_a_stop("the reply to the words heard (send an ended sound of no bytes)")?;
        self.answer(state, &heard, run)
    }

    /// The person speaks while the reply plays (the caller's voice detection, with the words heard so far). A
    /// run whose words so far are only a listener's sound is not counted as speech over the reply.
    fn speaking(&self, state: &mut CallState, speaking: bool, heard_so_far: &str, at_ms: u64, run: &mut Run) -> Result<(), Refusal> {
        let settings = self.settings();
        let listen = settings.listen_words()?;
        let counts = speaking && !listen.is_listener_sound(heard_so_far);
        if let Some(plan) = state.floor.observe_speech(at_ms, counts, settings.floor_holds()?).map_err(floor_refused)? {
            self.stopped(state, plan, run);
        }
        if counts && !heard_so_far.is_empty() {
            if let FloorWords::Cut(plan) = state.floor.observe_words(WordsKind::Partial, heard_so_far, true, &listen) {
                self.stopped(state, plan, run);
            }
        }
        Ok(())
    }

    /// One reply to the words heard: the turns owed, the person's turn, the reply's text, then its clauses as
    /// sound. A final is never taken while a reply is live: the words are told, no reply replaces it, and the
    /// words stay in the state for the next ended sound (the old session refused such a final before it consumed
    /// it, `voice_cascade/session.rs`).
    fn answer(&self, state: &mut CallState, heard: &str, run: &mut Run) -> Result<(), Refusal> {
        let epoch = match state.floor.start_reply(AudienceRead::Same) {
            Ok(epoch) => epoch,
            Err(FloorRefusal::ReplyStillLive) => {
                // The words stay for the next ended sound; the oldest go first past the ceiling.
                let over = state.heard.len().saturating_sub(MAX_FINALS_KEPT);
                state.heard.drain(..over);
                return Ok(());
            }
            Err(other) => return Err(floor_refused(other)),
        };
        // A stop that was never acknowledged settles on the count known, and what an earlier cut left owed is
        // written, before anything of this reply is made.
        self.settle_stopped(state);
        self.post_owed(state, Settling::Settles)?;
        // The person's turn is owed once the reply is made, and written with the agent's turn when the reply is
        // over (the old record wrote both rows once the answer had stopped): a reply whose model call fails
        // leaves no turn behind, so the same part handed in again writes none twice.
        let persons_turn = self.keeps_turns().then(|| OwedTurn { text: heard.to_string(), complete: true, once: once_key(state.session, epoch, TurnOf::Person) });
        // The voice is bound before the reply's model is asked, and an offer of its own provider must be able to
        // speak: a voice that cannot be bound stops the reply before any word of it is made. Each clause names it
        // with its provider, so the hub's walk keeps it there.
        if let Some(voice) = self.voice_of(state.start.voice.as_ref())? {
            self.voice_can_speak(&voice)?;
        }
        let found = self.recalled(heard, &state.roster)?;
        // The reply's model is told what the person heard of the reply before, then what recall found, then the
        // transcript (the order of the old reply builder: the turn's context stands before the transcript).
        // NAMES[talk]: the call's earlier turns are read from its thread when the pack `talk` is built.
        let mut messages: Vec<Message> = state
            .heard_note
            .take()
            .iter()
            .map(|note| text_message(Role::System, note))
            .collect();
        messages.extend(found.iter().map(|found| text_message(Role::User, found)));
        messages.push(text_message(Role::User, heard));
        // NAMES[model-routing]: `model.generate.unkept`, bound by the purpose `voice`. Off the record: the Gate
        // keeps no answer of it, so the reply's words stand in no kept answer. The hub serves it only by an offer
        // whose filler has reported that it keeps no answer.
        let asked = call_of(Bind::Purpose(names::PURPOSE_REPLY.to_string()), messages);
        let answered: CallAnswered = self.call_or_refuse(&names::MODEL_GENERATE_UNKEPT, &asked)?;
        // A model call that was CANCELLED made no reply: nothing of it is spoken (old `voice_cascade/stream.rs`
        // sent a cancel on a cancelled or failed stream). A reply cut short by its length is spoken (FIX 7808).
        if answered.finish == Finish::Cancelled {
            return Err(Refusal::new(words::CALL_REFUSED, format!("{} ended cancelled: nothing of a cancelled reply is spoken; send the part again", names::MODEL_GENERATE_UNKEPT)));
        }
        // NOTHING UNJUDGED LEAVES THE BODY, in sound or in state: every sentence of the reply is judged here, before
        // the reply is in a state, and the state takes only what passed.
        let stopped_itself = answered.finish == Finish::Stop;
        let (written, pending, cut_by_verdict) = self.judged(texts(&answered).collect())?;
        state.reply = Some(ReplyOut { ledger: HeardLedger::new(epoch), pending, written, cut_by_verdict, stopped_itself, played: None, audience_moved: false, turn_kept: false });
        state.heard.clear();
        state.owed.extend(persons_turn);
        self.release(state, run)
    }

    /// Judges EVERY sentence of a reply, each whole, and cuts those that passed into clauses: the text that passed,
    /// its clauses in order, and whether a rule stopped the sentence after it.
    // CHOICE[VOICE-3]: the stop on a verdict is a call beside the render, not a hook. What is judged is the SENTENCE,
    // whole, before anything of it is cut, and a reply that ends without a sentence end is judged whole at its end
    // (old `voice_cascade/session.rs`, `complete_sentence`: the host handed over completed sentences, and asked a
    // verdict on each, FIX 7856). A clause of the cadence ends at a comma or after a few words, so a pattern can lie
    // across two clauses; it lies inside one sentence. A verdict "stop" cuts the reply THERE: the stopped sentence
    // and everything after it is dropped in this act, and is asked about no further. The text is cut into clauses in
    // the cadence of the Settings, and a long clause into pieces of at most `voice.clause.max_bytes`, in order; none
    // is refused.
    fn judged(&self, mut written: String) -> Result<(String, VecDeque<String>, bool), Refusal> {
        let (max_bytes, cadence) = (self.settings().clause_max_bytes()?, self.settings().cadence()?);
        let (mut pending, mut judged_to) = (VecDeque::new(), 0);
        while judged_to < written.len() {
            let rest = &written[judged_to..];
            let mut sentence = &rest[..first_sentence(rest)];
            if !sentence.trim().is_empty() {
                // A refusal of the verdict on a LATER sentence stops the reply there, as a verdict stop: the
                // sentences that passed stand, and only a refusal on the first refuses the part (which would hear,
                // and pay for, the reply again).
                let verdict = match self.may_be_said(sentence) {
                    Err(refusal) if refusal.word == words::CALL_REFUSED && !pending.is_empty() => Judged::Stop,
                    verdict => verdict?,
                };
                match verdict {
                    Judged::Deliver => {}
                    Judged::NoRuleCanStand => sentence = rest,
                    Judged::Stop => {
                        written.truncate(judged_to);
                        return Ok((written, pending, true));
                    }
                }
            }
            let mut cutter = ClauseCutter::new(cadence.clone());
            let mut clauses = cutter.text(sentence);
            clauses.extend(cutter.done());
            pending.extend(clauses.iter().flat_map(|clause| pieces(clause, max_bytes)).map(str::to_string));
            judged_to += sentence.len();
        }
        Ok((written, pending, false))
    }

    /// Hands out the next clause of the live reply as sound: ONE clause a part. Who can hear is known for the
    /// moment of a part only (its frame names the roster, and a roster that changed has cut the reply before this
    /// runs), so a clause is spoken and handed out only under the roster the reply was made for, and someone who
    /// joins hears at most the clause that was already with the player (old `voice_host/playout_queue.rs`: every
    /// chunk was checked again right before it was played). A roster the host proves at the moment of playing
    /// is the core's need G119. A reply a verdict cut is stopped when the clauses before the cut are out.
    fn release(&self, state: &mut CallState, run: &mut Run) -> Result<(), Refusal> {
        let Some(reply) = state.reply.as_mut() else { return Ok(()) };
        let epoch = reply.ledger.epoch();
        if let Some(clause) = reply.pending.front() {
            let voice = self.voice_of(state.start.voice.as_ref())?;
            let sound = self.speak(clause, voice.as_ref())?;
            let submission = reply.ledger.clause(clause.clone()).map_err(|why| part_refused(format!("the reply has more clauses than its ledger takes: {why:?}")))?;
            reply.ledger.queued(submission, sound.sample_rate, sound.samples.len() as u64, None);
            reply.pending.pop_front();
            run.out.push(PartOut::Sound { epoch, sound: sound_part(submission, &sound) });
        } else if reply.cut_by_verdict {
            // A reply that handed out nothing is known to have played nothing.
            if reply.ledger == HeardLedger::new(epoch) {
                reply.played = Some(0);
            }
            state.floor.reply_text_done(epoch);
            if let Some(plan) = state.floor.verdict_stops(epoch, true) {
                self.stopped(state, plan, run);
            }
            return Ok(());
        }
        if reply.pending.is_empty() && !reply.cut_by_verdict && state.floor.reply_text_done(epoch) {
            run.out.push(PartOut::ReplyRendered { epoch });
        }
        Ok(())
    }

    /// The player says everything handed out of the reply was played: the agent's hold on the floor ends. Its
    /// turn holds what the player CONFIRMED by its count (`Played`): the whole text when every clause was played
    /// in full (complete only where the model call ended in a stop, FIX 7808), else the clauses confirmed, as an
    /// incomplete turn; with no count, no turn of the agent's.
    fn drained(&self, state: &mut CallState, epoch: u64) -> Result<(), Refusal> {
        match state.floor.playout_drained(epoch, false) {
            Ok(true) => {}
            Ok(false) | Err(FloorRefusal::ReplyStillPending) => return Ok(()),
            Err(other) => return Err(floor_refused(other)),
        }
        let keeps = self.keeps_turns();
        if let Some(reply) = state.reply.take().filter(|_| keeps) {
            let playback = reply.ledger.playback(reply.played);
            let whole = playback.utterances.iter().all(|clause| clause.coverage == HeardCoverage::Full);
            let said = confirmed(&playback);
            if !said.is_empty() {
                let once = once_key(state.session, epoch, TurnOf::Agent);
                state.owed.push_back(if whole { OwedTurn { text: reply.written, complete: reply.stopped_itself, once } } else { OwedTurn { text: said, complete: false, once } });
            }
        }
        state.heard_note = None;
        self.post_owed(state, Settling::Settles)
    }

    /// What recall finds for the words heard, as text for the reply's model; `None` when it found nothing, was
    /// skipped, or the pack `recall-ranking` is not installed. The roster is the audience of the ask: the view of
    /// recall narrows to what each listener may read, so a reply uses no row a listener may not.
    fn recalled(&self, heard: &str, roster: &[Audience]) -> Result<Option<String>, Refusal> {
        // `recall.ask` reads its place from the frame; light effort under the call deadline.
        let settings = self.settings();
        let asked = AskArgs {
            question: heard.to_string(),
            vector: None,
            vector_space: None,
            kinds: Vec::new(),
            seeds: Vec::new(),
            window: None,
            effort: Some(names::RECALL_EFFORT_CALL.to_string()),
            rows: Some(settings.recall_final_rows()),
            reader: None,
            reader_tokens: None,
            deadline_ms: Some(settings.recall_deadline_ms()?),
            form: Some(names::RECALL_FORM_TEXT.to_string()),
            spread_stretches: None,
            plan: None,
            inside: Vec::new(),
            writer_classes: None,
            include_vectors: None,
        };
        let frame = ActInput { place: Some(self.cx.place), audience: roster.to_vec(), args: postcard::to_allocvec(&asked).expect("plain data"), ..ActInput::default() };
        match self.call_framed::<Reply>(&names::RECALL_ASK, frame)? {
            Inner::Done(reply) => Ok(reply.text.filter(|text| !text.trim().is_empty() && !matches!(reply.mark, Mark::Abstained | Mark::Skipped | Mark::Stopped))),
            Inner::Held(waits) => Err(held(&names::RECALL_ASK, &waits)),
            Inner::Refused(refusal) if is_absent(&refusal) => Ok(None),
            Inner::Refused(refusal) => Err(refused(&names::RECALL_ASK, &refusal)),
        }
    }

    /// One hearing call: the clip in, its words out.
    fn hear(&self, wav: &[u8]) -> Result<HeardWords, Refusal> {
        // NAMES[model-routing]: `model.transcribe.unkept` (no kept answer), bound by the role the old code bound hearing by.
        let clip = Part::Audio { media_type: WAV.to_string(), data: base64::engine::general_purpose::STANDARD.encode(wav) };
        let asked = call_of(
            Bind::Role(names::ROLE_HEAR.to_string()),
            vec![Message {
                role: Role::User,
                parts: vec![clip],
            }],
        );
        let answered: CallAnswered =
            self.call_or_refuse(&names::MODEL_TRANSCRIBE_UNKEPT, &asked)?;
        Ok(heard_words(texts(&answered)))
    }

    /// Whether a sentence may be said, by the verdict of the pack `egress-policy`.
    fn may_be_said(&self, text: &str) -> Result<Judged, Refusal> {
        // NAMES[egress-policy]: `egress.judge`. `about` is the row of the turn being rendered, which is the pack
        // `talk`'s and is not written yet: none is handed in, and a rule that routes to help is refused by it.
        match self.call::<_, Verdict>(&names::EGRESS_JUDGE, &JudgeArgs { text: text.to_string(), about: None })? {
            Inner::Done(verdict) => Ok(if verdict.deliver { Judged::Deliver } else { Judged::Stop }),
            Inner::Held(waits) => Err(held(&names::EGRESS_JUDGE, &waits)),
            Inner::Refused(refusal) if is_absent(&refusal) => Ok(Judged::NoRuleCanStand),
            Inner::Refused(refusal) => Err(refused(&names::EGRESS_JUDGE, &refusal)),
        }
    }

    /// ONE RULE FOR BOTH DOORS, a part of a call and `voice.say`. With keeping off NOTHING of what is heard or
    /// said may be kept anywhere this pack can reach. The hub's calls are all asked off the record now, and keep
    /// no answer; no door yet proves that every other inner call of a call (recall, the verdict) keeps nothing of
    /// it either. Until one does, nothing is heard and nothing is spoken with keeping off: the act is refused
    /// before any nested call of it.
    pub(super) fn served_only_while_kept(&self) -> Result<(), Refusal> {
        if self.keeps_turns() {
            return Ok(());
        }
        Err(Refusal::new(
            words::KEEPING_OFF_NOT_SERVED,
            format!("{key} is off, so nothing heard or said may be kept, and this pack does not yet prove that no inner call of a call keeps it: nothing is heard and nothing is spoken. Set {key} on to let it through", key = keys::TRANSCRIPTS_KEEP),
        ))
    }

    /// Whether the turns of this part are kept: `voice.transcripts.keep`, read for this act.
    ///
    /// The old record kept the turns of the Owner's OWN call whatever the switch said, and read the switch for a
    /// room and for a phone call; which of the three a call was, was fixed at its start by the host, for the
    /// call's life (old `voice_host/record.rs`, `keeps_turns`). Nothing proves a call private here: the audience
    /// of a frame is what its caller names, and an empty one proves nobody absent. So no call is taken for the
    /// caller's own: unknown is not private, and a call does not become private when the last guest leaves. The
    /// switch is read for every call, until a host proves who is present (the core's need G119).
    fn keeps_turns(&self) -> bool {
        self.settings().transcripts_keep()
    }

    /// The notice a transcribed call opens with, told once by its start after the keeping let
    /// the call through (`served_only_while_kept`): when the frame's audience, which the Gate
    /// judged, names anyone but the caller and `voice.transcripts.announce` is on. A call that
    /// only its caller hears opens with no notice.
    fn announce_transcription(&self, state: &CallState, run: &mut Run) {
        let caller = Audience::Person(self.cx.actor.id);
        let includes_others = state.roster.iter().any(|listener| *listener != caller);
        if includes_others && self.settings().transcripts_announce() {
            run.out.push(PartOut::TranscriptionAnnounced);
        }
    }

    /// Writes the turns owed through the pack `talk`, oldest first. `voice.transcripts.keep` is read again at each
    /// part, so switching it off during a call stops the keeping from the next turn: off, no turn is written and
    /// what was owed is dropped. (Old `voice_host/record.rs`, `keeps_turns`.)
    ///
    /// Each turn is written once: it is posted under its own once-key ([`once_key`]), so a part that is refused
    /// after a turn of it was posted, and handed in again, posts the same key and nothing twice. A turn whose
    /// write is done, or held for an ask (a held write stays with this act when it ends done, and lands at the
    /// yes), leaves the list. A write that is refused keeps its turn owed. It refuses the part only where the
    /// part settles ([`Settling::Settles`]) and no turn was written by this act yet.
    fn post_owed(&self, state: &mut CallState, settling: Settling) -> Result<(), Refusal> {
        if !self.keeps_turns() {
            state.owed.clear();
            return Ok(());
        }
        let mut written = false;
        while let Some(turn) = state.owed.front() {
            // NAMES-GAP[talk]: `talk.turn.post`, built against section 2 of its brief (`once_for`: the turn); the
            // pack has published no names.
            let post = TurnPost { thread: state.start.thread, head_read: None, answers: None, parts: vec![turn.text.clone()], once_for: Some(turn.once), continues: None, regenerates: None, end: if turn.complete { TurnEnd::Complete } else { TurnEnd::Incomplete } };
            match self.call::<_, TurnPosted>(&names::TALK_TURN_POST, &post)? {
                Inner::Done(_) | Inner::Held(_) => {
                    state.owed.pop_front();
                    written = true;
                }
                Inner::Refused(refusal) if settling == Settling::Settles && !written => return Err(refused(&names::TALK_TURN_POST, &refusal)),
                Inner::Refused(_) => break,
            }
        }
        Ok(())
    }
}

impl CallState {
    /// The format of the call's sound: the utterance buffer's, which passed its constructor when it was made and
    /// again when the state was read.
    fn utterance_format(&self) -> PcmFormat {
        self.utterance.format()
    }
}
