//! The six intake rows of `agentvoice.ref.intake` (PORT of the old bank's `validation.rs`, FIX 10177 and 10220): a
//! new pack is MEASURED against them and kept whole past one; a stored pack is never checked against them again.

use crate::forms::IntakeRow;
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
