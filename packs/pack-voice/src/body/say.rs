//! `voice.say`, and the two steps a reply of a call shares with it: the agent's own voice and one speech call.

use super::{At, Inner, done, held, refused};
use crate::called::{
    Bind, CallAnswered, CallKind, OffersAsked, OffersShown, Role, VoiceFor, VoiceGiven, call_of,
    first_audio, names, text_message,
};
use crate::forms::{Said, SayAsked, SoundPart, VoiceWanted};
use crate::heard::MAX_HEARD_CLAUSES;
use crate::speakable::pieces;
use crate::speech_answer::{SpokenSound, spoken_sound};
use crate::words;
use base64::Engine;
use core_pack_api::Answer;
use core_pack_api::base::register::{Name, Refusal};

/// The agent's own voice, bound: the provider's own id of it, and the provider it belongs to. The id names that
/// voice at that provider alone: at another it names nothing, or someone else's voice.
pub(super) struct BoundVoice {
    id: String,
    provider: Name,
}

fn voice_not_bound(why: String) -> Refusal {
    Refusal::new(words::VOICE_NOT_BOUND, format!("{why}; nothing is said in another voice"))
}

impl At<'_> {
    /// A text as sound, in parts: one speech call for each piece of at most `voice.clause.max_bytes`, in order,
    /// and none is refused for its length. The answer is the sound; nothing is written. With
    /// `voice.transcripts.keep` off it is refused, as a part of a call is.
    pub(super) fn say(&self, asked: SayAsked) -> Result<Answer, Refusal> {
        // The kept answer of the speech call would hold the clip of this text: the rule of a call.
        self.served_only_while_kept()?;
        let max_bytes = self.settings().clause_max_bytes()?;
        let pieces = pieces(&asked.text, max_bytes);
        if pieces.is_empty() {
            return Err(Refusal::new(words::TEXT_EMPTY, "the text holds no word to say"));
        }
        // A ceiling set high, in code: each piece is one nested call. A longer text is said with a second call.
        if pieces.len() > MAX_HEARD_CLAUSES {
            return Err(Refusal::new(words::PART_REFUSED, format!("the text is more than {MAX_HEARD_CLAUSES} pieces of {} bytes (MAX_HEARD_CLAUSES); say it with more than one call", crate::keys::CLAUSE_MAX_BYTES)));
        }
        let voice = self.voice_of(asked.voice.as_ref())?;
        let mut parts = Vec::with_capacity(pieces.len());
        for (clause, piece) in (0_u64..).zip(pieces) {
            parts.push(sound_part(clause, &self.speak(piece, voice.as_ref())?));
        }
        Ok(done(&Said { parts }))
    }

    /// The provider's own id of the agent's voice; `None` when no voice was asked for, or the pack `agent-voices`
    /// is not installed: then the speech offer's own voice speaks. A voice that WAS asked for and cannot be bound
    /// (withdrawn, evicted or stale: `agentvoice.no_voice`; or handed out as clips, which the hub's speech call
    /// cannot carry) refuses: nothing is said in another voice (the old render bound the voice before the first
    /// word, and a refusal there stopped the reply).
    pub(super) fn voice_of(&self, wanted: Option<&VoiceWanted>) -> Result<Option<BoundVoice>, Refusal> {
        let Some(wanted) = wanted else { return Ok(None) };
        // NAMES[agent-voices]: a voice made at the provider (`clip_each_call: false`); no generated pack.
        let asked = VoiceFor { voice: wanted.label.clone(), provider: wanted.provider.clone(), clip_each_call: false, register: None, include_generated: false };
        match self.call::<_, VoiceGiven>(&names::VOICE_FOR, &asked)? {
            Inner::Done(VoiceGiven::Target { provider_voice_id }) => Ok(Some(BoundVoice { id: provider_voice_id, provider: wanted.provider.clone() })),
            Inner::Done(VoiceGiven::Clips { .. }) => Err(Refusal::new(words::CALL_REFUSED, format!("{} handed the voice out as clips to send with each call; the speech call of the hub carries none, so this voice cannot speak yet", names::VOICE_FOR))),
            Inner::Held(waits) => Err(held(&names::VOICE_FOR, &waits)),
            Inner::Refused(refusal) if is_absent(&refusal) => Ok(None),
            Inner::Refused(refusal) => Err(refused(&names::VOICE_FOR, &refusal)),
        }
    }

    /// Whether an offer of the voice's own provider can speak now: asked of the hub before a reply is made, so that
    /// a voice that cannot speak stops the reply before any word of it is made (old `voice_cascade/media/tts.rs`:
    /// only a target bound now was sent to). Where that offer stands in the role is the hub's walk's to say.
    pub(super) fn voice_can_speak(&self, voice: &BoundVoice) -> Result<(), Refusal> {
        let asked = OffersAsked { bind: Bind::Role(names::ROLE_SPEAK.to_string()), kind: CallKind::Speak };
        let shown: OffersShown = self.call_or_refuse(&names::MODEL_OFFERS, &asked)?;
        let provider = voice.provider.as_str();
        if shown.able.iter().any(|offer| offer.provider == provider) {
            return Ok(());
        }
        Err(voice_not_bound(format!("no offer of the voice's provider {provider} can speak now")))
    }

    /// One speech call: `text` in, its sound out. A bound voice is written `<provider>/<voice>`: the hub's walk
    /// asks only the offers of that provider, wherever they stand in the role, hands its filler the voice's id
    /// alone, and never fails over to another provider; where none of them can speak, the call ends
    /// `model.voice_not_served` with nothing sent (the hub's names page, its blocks [5c1af07a] and [38ad12ef]).
    pub(super) fn speak(&self, text: &str, voice: Option<&BoundVoice>) -> Result<SpokenSound, Refusal> {
        // NAMES[model-routing]: `model.speak.unkept`, bound by the role the old code bound speech by. Off the
        // record: the Gate keeps no answer of it, so the clip stands in no kept answer.
        let mut asked = call_of(
            Bind::Role(names::ROLE_SPEAK.to_string()),
            vec![text_message(Role::User, text)],
        );
        asked.voice = voice.map(|voice| format!("{}/{}", voice.provider, voice.id));
        let answered: CallAnswered = self.call_or_refuse(&names::MODEL_SPEAK_UNKEPT, &asked)?;
        let no_sound = |why: String| Refusal::new(words::SOUND_REFUSED, format!("the answer of {} holds no sound to hand out: {why}", names::MODEL_SPEAK_UNKEPT));
        let audio = match first_audio(&answered) {
            Some(data) => Some(base64::engine::general_purpose::STANDARD.decode(data).map_err(|_| no_sound("its audio part is not standard base64".into()))?),
            None => None,
        };
        spoken_sound(audio.as_deref()).map_err(|why| no_sound(format!("{why:?}")))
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
