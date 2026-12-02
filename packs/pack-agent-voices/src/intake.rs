//! The six intake rows of `agentvoice.ref.intake` (PORT of the old bank's `validation.rs`, FIX 10177 and 10220): a
//! new pack is MEASURED against them and kept whole past one; a stored pack is never checked against them again.

use crate::forms::{IntakeRow, Origin, RefAdd, RefAdded};
use core_pack_api::decls::setting::Value;

/// Each row by its name in the Setting's map, with today's default (the old default policy manifest's
/// `voice_ref_limits.vault`).
pub const ROWS: [(IntakeRow, &str, i64); 6] = [
    (IntakeRow::ClipsPerPack, "max_clips_per_pack", 32),
    (IntakeRow::AudioBytesPerPack, "max_audio_bytes_per_pack", 16 * 1024 * 1024),
    (IntakeRow::RegisterBytes, "max_register_bytes", 128),
    (IntakeRow::WordsBytes, "max_transcript_bytes", 16_384),
    (IntakeRow::VendorBytes, "max_design_vendor_bytes", 4_096),
    (IntakeRow::ProviderVoiceIdBytes, "max_vendor_voice_id_bytes", 4_096),
];

/// The key's default: the six rows as a map.
pub fn default_rows() -> Value {
    Value::Map(ROWS.iter().map(|(_, name, value)| ((*name).to_owned(), Value::Int(*value))).collect())
}

/// The six rows in force, in row order. A row missing from the value, or not a number above zero, reads as no row
/// (old `VoiceRefLimits::decode`: a row of 0 or of another type is not a limit).
pub fn in_force(value: Option<&Value>) -> [u64; 6] {
    let map = match value {
        Some(Value::Map(map)) => Some(map),
        _ => None,
    };
    ROWS.map(|(_, name, _)| map.and_then(|map| map.get(name)).and_then(Value::as_int).filter(|n| *n > 0).map_or(u64::MAX, |n| n as u64))
}

/// A new pack measured against the rows: its counts, and each row it goes past, in row order. Kept whole all the same.
pub fn measure(pack: &RefAdd, rows: &[u64; 6]) -> RefAdded {
    let clips = pack.clips.len() as u64;
    let audio_bytes = pack.clips.iter().fold(0u64, |total, clip| total.saturating_add(clip.audio.len() as u64));
    let vendor = match &pack.origin {
        Origin::Designed { vendor } => vendor.len() as u64,
        _ => 0,
    };
    let measured = [
        clips,
        audio_bytes,
        pack.register.len() as u64,
        pack.clips.iter().map(|clip| clip.words.len() as u64).max().unwrap_or(0),
        vendor,
        0, // a pack holds no provider's id: the sixth row is measured where the id arrives (`id_crossed`)
    ];
    let crossed = ROWS.iter().zip(measured).zip(rows).filter(|((_, value), row)| value > row).map(|(((row, _, _), _), _)| *row).collect();
    RefAdded { clips: clips as u32, audio_bytes, crossed }
}

/// The sixth row, measured where a provider's id for a pointer arrives (old `validation.rs`: a new pointer's id measured
/// against `max_vendor_voice_id_bytes`): the row it goes past, if any. The id is kept whole all the same.
pub fn id_crossed(id: Option<&str>, rows: &[u64; 6]) -> Vec<IntakeRow> {
    match id {
        Some(id) if id.len() as u64 > rows[5] => vec![IntakeRow::ProviderVoiceIdBytes],
        _ => Vec::new(),
    }
}
