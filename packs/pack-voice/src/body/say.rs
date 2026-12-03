//! `voice.say`, and the two steps a reply of a call shares with it: the agent's own voice and one speech call.

use super::{At, Inner, done, held, refused};
use crate::called::{Bind, CallAnswered, CallAsked, CallKind, Message, OffersAsked, OffersShown, Role, VoiceFor, VoiceGiven, names};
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

    /// The offers of the voice's own provider that can speak now, where the offer that WOULD speak (the first the
    /// hub's walk tries) is one of them. The hub's walk chooses the offer, and a call cannot name one: so the
    /// choice is asked of the hub before the clause is sent, and a walk that would start at another provider's
    /// offer stops the clause (old `voice_cascade/media/tts.rs`: only a target bound now was sent to, and the
    /// render was revoked when none remained).
    pub(super) fn offers_of_the_voices_provider(&self, voice: &BoundVoice) -> Result<Vec<String>, Refusal> {
        let asked = OffersAsked { bind: Bind::Role(names::ROLE_SPEAK.to_string()), kind: CallKind::Speak };
        let shown: OffersShown = self.call_or_refuse(&names::MODEL_OFFERS, &asked)?;
        let provider = voice.provider.as_str();
        match shown.able.first() {
            Some(first) if first.provider == provider => Ok(shown.able.into_iter().filter(|offer| offer.provider == provider).map(|offer| offer.offer).collect()),
            Some(first) => Err(voice_not_bound(format!("the offer that would speak, {}, is of the provider {}, and the voice belongs to {provider}", first.offer, first.provider))),
            None => Err(voice_not_bound(format!("no offer can speak now, so none of the voice's provider {provider} can"))),
        }
    }

    /// One speech call: `text` in, its sound out. In a bound voice the clause is sent only while the offer that
    /// would speak is of the voice's provider (asked again before EACH clause), and its sound is handed on only
    /// when an offer of that provider served it: a sound another provider's offer made after a failover of the
    /// walk is dropped, and the clause is refused.
    pub(super) fn speak(&self, text: &str, voice: Option<&BoundVoice>) -> Result<SpokenSound, Refusal> {
        let of_the_provider = voice.map(|voice| self.offers_of_the_voices_provider(voice)).transpose()?;
        // NAMES[model-routing]: `model.speak`, bound by the role the old code bound speech by.
        let mut asked = CallAsked::of(Bind::Role(names::ROLE_SPEAK.to_string()), vec![Message::text(Role::User, text)]);
        asked.voice = voice.map(|voice| voice.id.clone());
        let answered: CallAnswered = self.call_or_refuse(&names::MODEL_SPEAK, &asked)?;
        if of_the_provider.is_some_and(|offers| !offers.contains(&answered.served.offer)) {
            return Err(voice_not_bound(format!("the clause was served by the offer {}, which is not of the voice's provider: its sound is dropped", answered.served.offer)));
        }
        let no_sound = |why: String| Refusal::new(words::SOUND_REFUSED, format!("the answer of {} holds no sound to hand out: {why}", names::MODEL_SPEAK));
        let audio = match answered.first_audio() {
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
