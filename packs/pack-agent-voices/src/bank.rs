//! The bank's pure rules (PORT of the old bank's `ref_bank.rs` keys and `ref_bank/validation.rs` integrity,
//! `ref_bank/target_verification.rs`): which row a voice and register are, what makes a pack the row it says it is,
//! and when a provider's answer settles a pointer. No clock, no store: values in, values out.

use crate::forms::{Clip, CloneMade, Origin, RefAdd, RefRow, TargetState};
use crate::{kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;

/// The purpose of a voice's fingerprint: the place it was named at and its label.
pub const PURPOSE_VOICE: Purpose = Purpose::new("agentvoice.voice");
pub const PURPOSE_VOICE_NAME: Name = Name::new("agentvoice.voice");
/// The purpose of the fingerprint of the exact clips a make sent.
pub const PURPOSE_CLIPS: Purpose = Purpose::new("agentvoice.clips");
pub const PURPOSE_CLIPS_NAME: Name = Name::new("agentvoice.clips");

/// Ceilings in code that no Setting lifts (bound what you take in): set high, they keep the process alive and are no
/// policy; the six intake rows below them are today's bounds, and they measure and report. A refusal names the ceiling.
pub const CEILING_CLIPS: usize = 4_096;
pub const CEILING_AUDIO_BYTES: usize = 256 * 1024 * 1024;
pub const CEILING_TEXT_BYTES: usize = 1024 * 1024;
pub const CEILING_LABEL_BYTES: usize = 64 * 1024;

/// The fingerprint of a voice at a place.
pub fn voice_id(place: &Place, voice: &str) -> Id {
    let place = postcard::to_allocvec(place).expect("plain data");
    Id::of(PURPOSE_VOICE, &[&place, voice.as_bytes()])
}

fn under_voice(table: Name, place: &Place, voice: &str, part: &[u8]) -> RowKey {
    let mut key = voice_id(place, voice).to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(part);
    RowKey::new(table, key)
}

/// The row of a voice's pack in one register, in one of the two tables of packs: the voice's fingerprint, then `/`
/// and the register.
pub fn ref_key(table: &Name, place: &Place, voice: &str, register: &str) -> RowKey {
    under_voice(table.clone(), place, voice, register.as_bytes())
}

/// The prefix of every pack of a voice, in either table of packs.
pub fn ref_prefix(place: &Place, voice: &str) -> Vec<u8> {
    under_voice(kinds::REF, place, voice, b"").key
}

/// The table a pack of this origin is kept in.
pub fn table_of(origin: &Origin) -> Name {
    match origin {
        Origin::Captured { .. } => kinds::REF,
        Origin::Designed { .. } | Origin::Generated => kinds::DESIGNED_REF,
    }
}

/// The row of a voice's pointer at one provider, in one of the two tables of pointers.
pub fn target_key(table: &Name, place: &Place, voice: &str, provider: &Name) -> RowKey {
    under_voice(table.clone(), place, voice, provider.as_str().as_bytes())
}

fn invalid(what: &str) -> Refusal {
    Refusal::new(words::REF_INVALID, what.to_owned())
}

fn past_ceiling(what: &str, ceiling: usize) -> Refusal {
    invalid(&format!("{what} is past the ceiling in code of {ceiling}"))
}

/// A provider or label value's integrity: present, no NUL (old `valid_provider_value`), under the ceiling.
fn valid_value(value: &str, what: &str) -> Result<(), Refusal> {
    if value.len() > CEILING_LABEL_BYTES {
        return Err(past_ceiling("a name's bytes", CEILING_LABEL_BYTES));
    }
    if value.trim().is_empty() || value.contains('\0') {
        return Err(invalid(what));
    }
    Ok(())
}

/// A name handed on to the provider (the voice's name there, its language): present, no NUL, under the ceiling.
pub fn check_label(value: &str, what: &str) -> Result<(), Refusal> {
    valid_value(value, &format!("{what} is named, with no NUL, in at most {CEILING_LABEL_BYTES} bytes")).map_err(|refusal| Refusal::new(words::UNREADABLE, refusal.why))
}

/// Whether a new pack is the pack it says it is (old `validate_pack_integrity`): a voice and a register named, an
/// origin whose provenance is named, at least one clip, each clip audio and not empty; and under the ceilings in
/// code. Its size and count against the intake rows are not judged here (FIX 10177, 10220).
pub fn check_pack(pack: &RefAdd) -> Result<(), Refusal> {
    valid_value(&pack.voice, "a voice is named by a label with no NUL")?;
    valid_value(&pack.register, "a register is named, with no NUL")?;
    if let Origin::Designed { vendor } = &pack.origin {
        valid_value(vendor, "a designed voice names its vendor")?;
    }
    if pack.clips.len() > CEILING_CLIPS {
        return Err(past_ceiling("the count of clips", CEILING_CLIPS));
    }
    if pack.clips.is_empty() {
        return Err(invalid("invalid voice reference pack size"));
    }
    let mut audio = 0usize;
    for clip in &pack.clips {
        audio = audio.saturating_add(clip.audio.len());
        if clip.media_type.len() > CEILING_LABEL_BYTES || clip.words.len() > CEILING_TEXT_BYTES {
            return Err(past_ceiling("a clip's media type or words", CEILING_TEXT_BYTES));
        }
        if !clip.media_type.starts_with("audio/") || clip.audio.is_empty() {
            return Err(invalid("invalid voice reference clip"));
        }
    }
    if audio > CEILING_AUDIO_BYTES {
        return Err(past_ceiling("the pack's audio bytes", CEILING_AUDIO_BYTES));
    }
    Ok(())
}

/// The state a filler's answer settles a pointer in (old `validate_target_integrity` and FIX 1567): a voice the
/// provider holds names its id there, present and with no NUL; one it holds for verification is awaiting, not made;
/// an answer that names no id is still making, whatever state it claims.
pub fn settled(made: &CloneMade) -> Result<TargetState, Refusal> {
    match (&made.provider_voice_id, made.state) {
        (None, _) => Ok(TargetState::Making),
        (Some(id), state) if !id.trim().is_empty() && !id.contains('\0') && id.len() <= CEILING_TEXT_BYTES => Ok(state),
        _ => Err(Refusal::new(words::UNREADABLE, "the provider's voice id is empty, holds a NUL or is past the ceiling")),
    }
}

/// The fingerprint of the exact packs a make sends, in the order it sends them (old `ref_bank.rs`: the pointer's digest
/// of its refs): another clip, register or pack gives another fingerprint.
pub fn clips_digest(packs: &[(RowKey, RefRow)]) -> Id {
    let parts: Vec<Vec<u8>> = packs.iter().map(|(key, pack)| postcard::to_allocvec(&(&key.table, &pack.register, &pack.clips)).expect("plain data")).collect();
    let parts: Vec<&[u8]> = parts.iter().map(Vec::as_slice).collect();
    Id::of(PURPOSE_CLIPS, &parts)
}

/// A clip handed with a call is a WAV (`RIFF`, then `WAVE` at byte 8) with its words (old `voice_cascade/media/routes.rs`).
pub fn is_wav_with_words(clip: &Clip) -> bool {
    clip.audio.len() >= 12 && clip.audio.starts_with(b"RIFF") && &clip.audio[8..12] == b"WAVE" && !clip.words.trim().is_empty()
}
