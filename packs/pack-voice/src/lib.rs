//! The pack `voice`: the live spoken exchange. A person speaks with an agent: sound becomes text, the text model
//! answers, the answer becomes sound, and the person may cut in at any moment. The pack decides who holds the
//! floor and what a cut does; it keeps no sound and no word: one small row for each live call, deleted at its end.
//!
//! A host adds it with two calls: [`declaration`] (the data the core carries it by) and [`body`] (the compiled
//! body). Every name the pack declares stands in this file. Its pure modules are ported from the old voice
//! cascade (`PORTED.md` says from where); the body calls them and reaches every other pack by a nested call.
//!
//! `// CHOICE[VOICE-G1]`: the contract has no verb whose input stays open for the length of a call, so
//! [`verbs::SESSION`] takes ONE part of a call and answers the parts that follow from it; the session's state is
//! handed out with the answer and handed in with the next part. Nothing of a call is kept by the process. The
//! state a caller hands back is data: it is taken only when it is the one the pack last handed out to that proved
//! actor at that place, by the call's row ([`kinds::CALL`]).

mod body;
pub mod call_wording;
pub mod called;
pub mod clauses;
mod declaration;
pub mod early_recall;
pub mod extraction_answer;
pub mod floor;
pub mod forms;
pub mod heard;
pub mod listen_words;
pub mod live_words;
pub mod pcm;
pub mod playout;
pub mod render_buffer;
pub mod reply_marks;
pub mod settings;
pub mod speakable;
pub mod speech_answer;
pub mod stop_plan;

#[cfg(test)]
mod spine_tests;
#[cfg(test)]
mod tests;

pub use body::VoiceBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("voice");

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// One part of a live call in, the parts that follow from it out (`// CHOICE[VOICE-G1]`).
    pub const SESSION: Name = Name::new("voice.session");
    /// A text rendered as sound, with no call.
    pub const SAY: Name = Name::new("voice.say");
    /// Which calls are live, and where.
    pub const SESSIONS: Name = Name::new("voice.sessions");
}

/// Its one kind of row: one small row for each live call, which names the state the pack last handed out. No
/// word and no sound; it goes with the person whose call it is and is deleted when the call ends.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub const CALL: Name = Name::new("voice.call");
    /// The core's kind of a person (a human or an agent): a call's row is keyed by the person and goes with them.
    pub const PERSON: Name = Name::new("people.person");
}

/// What its fingerprints are made for.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The id of a call: made from the act that started it.
    pub const CALL: Purpose = Purpose::new("voice.call.id");
    /// The digest of a call's state as it was last handed out.
    pub const CALL_STATE: Purpose = Purpose::new("voice.call.state");
    /// The once-key of one turn of a call: made from the call, the exchange and the turn's place in it.
    pub const TURN: Purpose = Purpose::new("voice.call.turn");
    pub const ALL: &[Purpose] = &[CALL, CALL_STATE, TURN];
}

/// Its Setting keys (all NORMAL). A key is declared when code of this pack reads it: `NOTES.md` lists the keys of
/// the design that come with a later piece.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Speech this long (ms) with a word that is not a listener's sound takes the floor; kept inside 100 to 150.
    pub const CUT_HOLD: Name = Name::new("voice.cut.hold");
    /// Speech this long (ms) takes the floor with no clear word.
    pub const CUT_SUSTAINED: Name = Name::new("voice.cut.sustained");
    /// The sounds that do not take the floor, by language.
    pub const LISTEN_WORDS: Name = Name::new("voice.listen.words");
    /// The most bytes of text one speech call carries; a longer text is spoken as several calls in order.
    pub const CLAUSE_MAX_BYTES: Name = Name::new("voice.clause.max_bytes");
    /// The most seconds of one utterance handed to one hearing call.
    pub const UTTERANCE_MAX_SECONDS: Name = Name::new("voice.utterance.max_seconds");
    /// The deadline (ms) of recall for a reply: at the deadline recall answers what is ready.
    pub const RECALL_DEADLINE: Name = Name::new("voice.recall.deadline");
    /// How many rows recall is asked for: `final` at the end of the speech (`early`, for a try on unfinished words,
    /// is read when recall on unfinished speech is built).
    pub const EARLY_RECALL_ROWS: Name = Name::new("voice.early_recall.rows");
    /// On (the default): the turns of a call are written. Off: nothing of a call may be kept, and until the hub
    /// can hear and speak without keeping an answer such a call is refused. Off is the stricter value: it is what
    /// the body is handed where the Setting cannot be read.
    pub const TRANSCRIPTS_KEEP: Name = Name::new("voice.transcripts.keep");
    /// On (the default): the start of a transcribed call that anyone but the caller hears tells
    /// them so, once ([`crate::forms::PartOut::TranscriptionAnnounced`]). Off: no notice, and
    /// nothing else changes: `voice.transcripts.keep` alone still decides whether a call is
    /// served. Off is the stricter value, as the declaration names it.
    pub const TRANSCRIPTS_ANNOUNCE: Name = Name::new("voice.transcripts.announce");
    /// The marks that end a clause of a reply on its way to speech.
    pub const CLAUSE_PUNCTUATION: Name = Name::new("voice.clause.punctuation");
    /// How many words end a clause at white space.
    pub const CLAUSE_MIN_WORDS: Name = Name::new("voice.clause.min_words");
    // CHOICE[VOICE-mismatch]: the narrowing on a voice that matches nobody is one Bool, `voice.mismatch.narrows`,
    // on by default, NORMAL, at the vault and a project. It is declared with the code that settles a speaker:
    // a switch that changes nothing would be untrue (`NOTES.md`).
}

/// The one effect its writes reach: sound and heard words are handed to the caller. Unguarded; it changes no row.
/// (A write that names no effect is refused at the install.)
pub const EFFECT_SOUND_HANDED_OUT: Name = Name::new("voice.sound_handed_out");

/// The words a done act's receipt ends in: why a reply stopped, or that the call ended.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    pub const CUT_BY_SPEAKER: Name = Name::new("voice.cut_by_speaker");
    pub const CUT_BY_VERDICT: Name = Name::new("voice.cut_by_verdict");
    pub const CUT_ROSTER_CHANGED: Name = Name::new("voice.cut_roster_changed");
    pub const CUT_OUTPUT_FAILED: Name = Name::new("voice.cut_output_failed");
    pub const ENDED: Name = Name::new("voice.ended");
    pub const ALL: &[Name] = &[CUT_BY_SPEAKER, CUT_BY_VERDICT, CUT_ROSTER_CHANGED, CUT_OUTPUT_FAILED, ENDED];
}

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not decode as the verb's input form, or bytes follow the form.
    pub const INPUT_UNREADABLE: Name = Name::new("voice.input_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("voice.no_such_entry");
    /// A text to say that holds no word.
    pub const TEXT_EMPTY: Name = Name::new("voice.text_empty");
    /// A part with no state that is not the start of a call, or a start with a state.
    pub const NOT_STARTED: Name = Name::new("voice.not_started");
    /// The state handed in does not read as the state this pack handed out.
    pub const STATE_UNREADABLE: Name = Name::new("voice.state_unreadable");
    /// A part of a call that has ended.
    pub const CALL_ENDED: Name = Name::new("voice.call_ended");
    /// A Setting of this pack holds a value its reader refuses; the text names the key and the range.
    pub const SETTING_REFUSED: Name = Name::new("voice.setting_refused");
    /// Sound that is not what the call's start named, or a speech answer that holds no sound.
    pub const SOUND_REFUSED: Name = Name::new("voice.sound_refused");
    /// A part that does not fit the call's state (a moment earlier than the last, a ceiling of the ledger).
    pub const PART_REFUSED: Name = Name::new("voice.part_refused");
    /// A nested call was refused; the text names the verb and its word.
    pub const CALL_REFUSED: Name = Name::new("voice.call_refused");
    /// A nested call is done and its answer is not at hand (the act ran again): no sound can be handed out.
    pub const ANSWER_NOT_AT_HAND: Name = Name::new("voice.answer_not_at_hand");
    /// A nested call waits for a person's yes. No act of this pack waits with it (its sound, its words and its
    /// state would be kept with the wait): the act ends refused, and is sent again once the ask is answered.
    pub const INNER_ACT_HELD: Name = Name::new("voice.inner_act_held");
    /// The voice asked for cannot speak now: the offer that would speak, or the offer that served, is not of the
    /// provider the voice belongs to. Nothing is said in another voice.
    pub const VOICE_NOT_BOUND: Name = Name::new("voice.voice_not_bound");
    /// `voice.transcripts.keep` is off for the call, and nothing of such a call may be kept anywhere; the hub's
    /// hearing and speaking calls keep their answers, so the call does not hear and does not speak.
    pub const KEEPING_OFF_NOT_SERVED: Name = Name::new("voice.keeping_off_not_served");
    /// A part that told a stop starts no nested call that can be held (an act that told a stop is answered, and a
    /// held inner act would outlive it with its input): the hearing or the reply left is done by the part sent
    /// next, the same sound again or, for words already heard, an ended sound of no bytes.
    pub const LEFT_FOR_THE_NEXT_PART: Name = Name::new("voice.left_for_the_next_part");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE, NO_SUCH_ENTRY, TEXT_EMPTY, NOT_STARTED, STATE_UNREADABLE, CALL_ENDED, SETTING_REFUSED, SOUND_REFUSED,
        PART_REFUSED, CALL_REFUSED, ANSWER_NOT_AT_HAND, INNER_ACT_HELD, KEEPING_OFF_NOT_SERVED, VOICE_NOT_BOUND, LEFT_FOR_THE_NEXT_PART,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> VoiceBody {
    VoiceBody::new()
}
