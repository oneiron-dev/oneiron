//! `voice.say`, and the two steps a reply of a call shares with it: the agent's own voice and one speech call.

use super::{At, Inner, Step, done, refused};
use crate::called::{Bind, CallAnswered, CallAsked, Message, Role, VoiceFor, VoiceGiven, names};
use crate::forms::{Said, SayAsked, SoundPart, VoiceWanted};
use crate::heard::MAX_HEARD_CLAUSES;
use crate::speakable::pieces;
use crate::speech_answer::{SpokenSound, spoken_sound};
use crate::words;
use base64::Engine;
use core_pack_api::Answer;
use core_pack_api::base::register::Refusal;

impl At<'_> {
    /// A text as sound, in parts: one speech call for each piece of at most `voice.clause.max_bytes`, in order,
    /// and none is refused for its length. The answer is the sound; nothing is written.
    pub(super) fn say(&self, asked: SayAsked) -> Result<Answer, Refusal> {
        let max_bytes = self.settings().clause_max_bytes()?;
        let pieces = pieces(&asked.text, max_bytes);
        if pieces.is_empty() {
            return Err(Refusal::new(words::TEXT_EMPTY, "the text holds no word to say"));
        }
        // A ceiling set high, in code: each piece is one nested call. A longer text is said with a second call.
        if pieces.len() > MAX_HEARD_CLAUSES {
            return Err(Refusal::new(words::PART_REFUSED, format!("the text is more than {MAX_HEARD_CLAUSES} pieces of {} bytes (MAX_HEARD_CLAUSES); say it with more than one call", crate::keys::CLAUSE_MAX_BYTES)));
        }
        let voice = match self.voice_of(asked.voice.as_ref())? {
            Step::Went(voice) => voice,
            Step::Waits(held) => return Ok(Answer::waiting_on(held)),
        };
        let mut parts = Vec::with_capacity(pieces.len());
        for (clause, piece) in (0_u64..).zip(pieces) {
            match self.speak(piece, voice.as_deref())? {
                Step::Went(sound) => parts.push(sound_part(clause, &sound)),
                Step::Waits(held) => return Ok(Answer::waiting_on(held)),
            }
        }
        Ok(done(&Said { parts }))
    }

    /// The provider's own id of the agent's voice; `None` when no voice was asked for, or the pack `agent-voices`
    /// is not installed: then the speech offer's own voice speaks. A voice that WAS asked for and cannot be bound
    /// (withdrawn, evicted or stale: `agentvoice.no_voice`; or handed out as clips, which the hub's speech call
    /// cannot carry) refuses: nothing is said in another voice (the old render bound the voice before the first
    /// word, and a refusal there stopped the reply).
    pub(super) fn voice_of(&self, wanted: Option<&VoiceWanted>) -> Result<Step<Option<String>>, Refusal> {
        let Some(wanted) = wanted else { return Ok(Step::Went(None)) };
        // NAMES[agent-voices]: a voice made at the provider (`clip_each_call: false`); no generated pack.
        let asked = VoiceFor { voice: wanted.label.clone(), provider: wanted.provider.clone(), clip_each_call: false, register: None, include_generated: false };
        match self.call::<_, VoiceGiven>(&names::VOICE_FOR, &asked)? {
            Inner::Done(VoiceGiven::Target { provider_voice_id }) => Ok(Step::Went(Some(provider_voice_id))),
            Inner::Done(VoiceGiven::Clips { .. }) => Err(Refusal::new(words::CALL_REFUSED, format!("{} handed the voice out as clips to send with each call; the speech call of the hub carries none, so this voice cannot speak yet", names::VOICE_FOR))),
            Inner::Held(held) => Ok(Step::Waits(held)),
            Inner::Refused(refusal) if is_absent(&refusal) => Ok(Step::Went(None)),
            Inner::Refused(refusal) => Err(refused(&names::VOICE_FOR, &refusal)),
        }
    }

    /// One speech call: `text` in, its sound out.
    pub(super) fn speak(&self, text: &str, voice: Option<&str>) -> Result<Step<SpokenSound>, Refusal> {
        // NAMES[model-routing]: `model.speak`, bound by the role the old code bound speech by.
        let mut asked = CallAsked::of(Bind::Role(names::ROLE_SPEAK.to_string()), vec![Message::text(Role::User, text)]);
        asked.voice = voice.map(str::to_string);
        let answered: CallAnswered = match self.call_or_refuse(&names::MODEL_SPEAK, &asked)? {
            Step::Went(answered) => answered,
            Step::Waits(held) => return Ok(Step::Waits(held)),
        };
        let no_sound = |why: String| Refusal::new(words::SOUND_REFUSED, format!("the answer of {} holds no sound to hand out: {why}", names::MODEL_SPEAK));
        let audio = match answered.first_audio() {
            Some(data) => Some(base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| no_sound("its audio part is not standard base64".into()))?),
            None => None,
        };
        spoken_sound(audio.as_deref()).map(Step::Went).map_err(|why| no_sound(format!("{why:?}")))
    }
}

/// True for the Gate's word that the called verb's pack is not installed.
pub(super) fn is_absent(refusal: &Refusal) -> bool {
    matches!(refusal.word.as_str(), "pack.not_installed" | "gate.no_such_verb")
}

/// A stretch of sound as the answer carries it: 16 bits a sample, little-endian.
pub(super) fn sound_part(clause: u64, sound: &SpokenSound) -> SoundPart {
    SoundPart { clause, sample_rate: sound.sample_rate, pcm: sound.samples.iter().flat_map(|sample| sample.to_le_bytes()).collect() }
}
