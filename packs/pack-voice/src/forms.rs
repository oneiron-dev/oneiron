//! The pack's input and output forms: the arguments inside the core's frame (`core_pack_api::ActInput::args`) and
//! the output bytes of each verb, postcard, fields in the order written, variants numbered in the order written.
//! A field is only ever added at the end of a form. The core never reads them. And the stored form of the pack's
//! one row ([`CallRow`]).
//!
//! WHO CAN HEAR is not a field of these forms: it is the audience of the frame (`ActInput::audience`), which the
//! Gate judges and narrows the act's view by. A part whose frame names another audience than the part before it
//! is a changed roster. What a frame names is what its caller says: it narrows, and it proves nobody absent, so
//! no call is taken for the caller's own on an empty audience.

use core_pack_api::Audience;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const SESSION_PART: Name = Name::new("voice.form.session_part");
    pub const SESSION_PARTS: Name = Name::new("voice.form.session_parts");
    pub const SAY_ASKED: Name = Name::new("voice.form.say_asked");
    pub const SAID: Name = Name::new("voice.form.said");
    /// `voice.sessions` takes nothing but its frame.
    pub const NOTHING: Name = Name::new("voice.form.nothing");
    pub const SESSIONS_LIVE: Name = Name::new("voice.form.sessions_live");
}

/// The agent's own voice, as the pack `agent-voices` knows it: the voice's label and the provider it is made at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceWanted {
    pub label: String,
    pub provider: Name,
}

/// `voice.say`: the text, and the voice to say it in (`None`: the speech offer's own voice).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SayAsked {
    pub text: String,
    pub voice: Option<VoiceWanted>,
}

/// One stretch of sound: mono, 16 bits a sample, little-endian, at `sample_rate`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SoundPart {
    /// The place of this stretch among the stretches of one text or reply, from 0.
    pub clause: u64,
    pub sample_rate: u32,
    pub pcm: Vec<u8>,
}

/// What `voice.say` answers: the sound in parts, in order. The Gate keeps no answer of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Said {
    pub parts: Vec<SoundPart>,
}

/// `voice.session`: one part of a call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionPart {
    /// `None` with [`PartIn::Start`] alone. Every later part hands in [`SessionParts::state`] of the part before
    /// it, byte for byte.
    pub state: Option<Vec<u8>>,
    /// The moment this part describes, in milliseconds of the caller's steady clock. Only differences are read
    /// (how long speech has lasted); a moment earlier than the part before is refused.
    pub at_ms: u64,
    pub part: PartIn,
}

/// What a call's start names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallStart {
    /// The sound the caller will hand in: samples a second and channels, 16 bits a sample, little-endian.
    pub sample_rate: u32,
    pub channels: u16,
    /// The language spoken (BCP 47, `en`): which listener's sounds count.
    pub language: String,
    /// The thread of `talk` the call belongs to (`None`: the home thread of the call's place).
    pub thread: Option<Id>,
    pub voice: Option<VoiceWanted>,
}

/// One part of a call, from the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartIn {
    /// The call starts.
    Start(CallStart),
    /// Sound the person made. `stopped`: "I stopped speaking" after it; the utterance is heard and answered.
    Sound { pcm: Vec<u8>, stopped: bool },
    /// The person speaks (or no longer does) while the agent's reply plays; `words`: what has been heard of it so
    /// far, empty when nothing has.
    Speaking { speaking: bool, words: String },
    /// What was played of the reply `epoch`: this many samples of its sound in all, counted from its first.
    Played { epoch: u64, samples: u64 },
    /// Everything handed out of the reply `epoch` was played.
    Drained { epoch: u64 },
    /// Who can hear changed: the frame's audience is the roster now.
    Roster,
    /// The player failed; nothing more of the reply `epoch` can be played.
    OutputFailed { epoch: u64 },
    /// "I hang up."
    HangUp,
    /// The player can take the next clause of the reply `epoch`. A reply's sound is handed out ONE clause a part:
    /// the first with the part that made the reply, each next one with a `More`, whose frame names who can hear
    /// NOW. A `More` whose roster differs from the roster before it cuts the reply and hands out no sound.
    More { epoch: u64 },
}

/// One part of a call, to the caller.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PartOut {
    /// The words of the utterance, as heard.
    Heard { text: String },
    /// One clause of the reply `epoch` as sound. Play it only while no [`PartOut::StopPlaying`] of that reply has
    /// arrived; ask for the next clause with [`PartIn::More`] until [`PartOut::ReplyRendered`].
    Sound { epoch: u64, sound: SoundPart },
    /// No more sound of the reply `epoch` follows.
    ReplyRendered { epoch: u64 },
    /// Stop playing the reply `epoch` now and drop what is queued of it; `word` says why (a receipt word).
    StopPlaying { epoch: u64, word: Name },
    /// The call has ended.
    Ended,
    /// Work of this part that came AFTER the parts above was refused with `word` (`why` says more). What stands
    /// above (a stop, the end of the call, the words heard) was told first and is kept; nothing after it was
    /// done. Send again, with the state of this answer: after `Heard`, a `Sound` part with no sound and `stopped`
    /// (the words are kept in the state and answered then); after `Ended`, a `HangUp` (the turns still owed are
    /// written then); else the same part.
    NotDone { word: Name, why: String },
    /// The call is transcribed and someone other than the caller hears it: tell them so. Handed
    /// out once, by the start of such a call while `voice.transcripts.announce` is on; no later
    /// part hands it out.
    TranscriptionAnnounced,
}

/// What `voice.session` answers: the parts that follow from the part handed in, and the state for the next part.
/// The Gate keeps no answer of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionParts {
    pub state: Vec<u8>,
    pub parts: Vec<PartOut>,
}

/// One live call, as `voice.sessions` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallLive {
    pub place: Place,
    pub started: Moment,
}

/// What `voice.sessions` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SessionsLive {
    pub calls: Vec<CallLive>,
}

/// The one row of a live call, in the stored form by name: which state the pack last handed out. No word and no
/// sound. Keyed by the person whose call it is and the call's id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallRow {
    pub session: Id,
    /// The sequence of the state last handed out: one more with every part that is done.
    pub sequence: u64,
    /// The digest of that state's bytes.
    pub digest: Id,
    /// The moment the call started, for `voice.sessions`. A row put before the form had it reads the zero moment.
    #[serde(default, skip_serializing_if = "is_unset")]
    pub started: Moment,
    /// Turns of the call are owed and not written yet: a flag, and no word of them. The start that clears stale
    /// rows spares such a row, so the part that writes its turns (a `HangUp` again, of a call that ended) is still
    /// taken.
    #[serde(default, skip_serializing_if = "is_false")]
    pub turns_owed: bool,
}

fn is_false(flag: &bool) -> bool {
    !*flag
}

fn is_unset(moment: &Moment) -> bool {
    *moment == Moment::default()
}

/// A call is LIVE while a part of it was done within this long (its row is put again by every part): a ceiling in
/// code, set high, a day. A row older than it is of a call whose caller is gone without an end (it crashed, or
/// never hung up): `voice.sessions` does not list it, and the next start of that person at that place deletes it,
/// unless it says that turns are owed.
pub const CALL_ROW_LIVE_MS: u64 = 24 * 60 * 60 * 1_000;

/// Whether a call's row last put at `put` is of a live call at `now`.
pub fn call_is_live(put: Moment, now: Moment) -> bool {
    now.0.saturating_sub(put.0) <= CALL_ROW_LIVE_MS
}

/// The start of the keys of one person's calls.
pub fn calls_of(person: Id) -> Vec<u8> {
    [person.to_stored().as_slice(), b"/call/"].concat()
}

/// The key of a call's row: the stored id of the person whose call it is, then `/call/` and the call's id, so the
/// row goes with that person.
pub fn call_key(person: Id, session: Id) -> RowKey {
    RowKey::new(crate::kinds::CALL, [calls_of(person).as_slice(), session.to_stored().as_slice()].concat())
}

/// Reads `bytes` as exactly one `T`: bytes after the form are refused, as bytes that do not decode are.
pub fn read_exactly<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, rest)) if rest.is_empty() => Some(value),
        _ => None,
    }
}

/// The roster of a part, as the frame's audience gives it, in one order.
pub fn roster_of(audience: &[Audience]) -> Vec<Audience> {
    let mut roster = audience.to_vec();
    roster.sort();
    roster.dedup();
    roster
}
