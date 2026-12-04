// PORTED FROM crates/oneiron/src/voice_cascade/media/mod.rs @ fc850abbb26
//! The answers of the two nested speech calls, read (lines 272 to 325): a
//! `model.speak` answer's audio as one frame of 16-bit mono samples at the
//! rate its own header says, and a `model.transcribe` answer's text parts as
//! the utterance's words, or an endpoint when it said nothing. The WAV
//! reader is the old `crates/oneiron-model/src/llm/media/wav.rs` (lines 1
//! to 80), whose clip both calls carry.

use serde::{Deserialize, Serialize};

/// The largest spoken clip read, in bytes. A ceiling set high (one clause
/// is at most `voice.clause.max_bytes` of text): a larger one is refused
/// (`SpokenRefusal::ClipTooLarge`).
pub const MAX_SPOKEN_CLIP_BYTES: usize = 256 << 20;

/// Why a spoken answer was refused: the output of that clause failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpokenRefusal {
    /// The answer held no audio part.
    NoAudio,
    /// The audio is not a mono 16-bit PCM WAV clip.
    NotMonoPcm16Wav,
    /// The clip holds no whole sample.
    NoWholeSamples,
    /// Larger than [`MAX_SPOKEN_CLIP_BYTES`].
    ClipTooLarge,
}

/// One WAV clip's format and its sample bytes, borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavClip<'a> {
    /// 1 for integer PCM, 3 for float, 0xFFFE for an extensible header.
    pub format: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub byte_rate: u32,
    pub bits_per_sample: u16,
    pub data: &'a [u8],
}

impl<'a> WavClip<'a> {
    /// Reads `bytes` as a RIFF/WAVE clip; `None` for anything else. A
    /// streamed clip's unknown `data` length runs to the end of the bytes.
    /// Each chunk moves the walk on by at least its 8-byte head.
    #[must_use]
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
            return None;
        }
        let half = |at: usize| -> Option<u16> { Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)) };
        let word = |at: usize| -> Option<u32> { Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?)) };
        let mut at = 12;
        let mut format = None;
        while at + 8 <= bytes.len() {
            let size = usize::try_from(word(at + 4)?).ok()?;
            let body = at + 8;
            match &bytes[at..at + 4] {
                b"fmt " => {
                    format = Some((half(body)?, half(body + 2)?, word(body + 4)?, word(body + 8)?, half(body + 14)?));
                }
                b"data" => {
                    let (format, channels, sample_rate, byte_rate, bits_per_sample) = format?;
                    if channels == 0 || sample_rate == 0 || byte_rate == 0 {
                        return None;
                    }
                    let end = body.saturating_add(size).min(bytes.len());
                    return Some(Self { format, channels, sample_rate, byte_rate, bits_per_sample, data: &bytes[body..end] });
                }
                _ => {}
            }
            at = body.checked_add(size)?.checked_add(size % 2)?;
        }
        None
    }

    /// How long the clip plays, in milliseconds, rounded up.
    #[must_use]
    pub fn duration_ms(&self) -> u64 {
        (self.data.len() as u64 * 1_000).div_ceil(u64::from(self.byte_rate))
    }

    /// Whether its samples are 16-bit integer PCM.
    #[must_use]
    pub fn is_pcm16(&self) -> bool {
        matches!(self.format, 1 | 0xFFFE) && self.bits_per_sample == 16
    }
}

/// A clause's sound: mono samples at their rate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpokenSound {
    pub sample_rate: u32,
    pub samples: Vec<i16>,
}

/// The sound of a speech answer, from the bytes of its first audio part
/// (`None` when it held none).
///
/// # Errors
/// Every [`SpokenRefusal`].
pub fn spoken_sound(audio: Option<&[u8]>) -> Result<SpokenSound, SpokenRefusal> {
    let bytes = audio.ok_or(SpokenRefusal::NoAudio)?;
    if bytes.len() > MAX_SPOKEN_CLIP_BYTES {
        return Err(SpokenRefusal::ClipTooLarge);
    }
    let clip = WavClip::parse(bytes)
        .filter(|clip| clip.is_pcm16() && clip.channels == 1)
        .ok_or(SpokenRefusal::NotMonoPcm16Wav)?;
    if clip.data.is_empty() || clip.data.len() % 2 != 0 {
        return Err(SpokenRefusal::NoWholeSamples);
    }
    let samples = clip.data.chunks_exact(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
    Ok(SpokenSound { sample_rate: clip.sample_rate, samples })
}

/// What a hearing call's answer says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeardWords {
    /// The utterance's words: its final.
    Final(String),
    /// It said nothing: an endpoint.
    Endpoint,
}

/// A transcription's text parts, each trimmed, the empty ones dropped,
/// joined by one space.
#[must_use]
pub fn heard_words<'a>(texts: impl IntoIterator<Item = &'a str>) -> HeardWords {
    let text = texts.into_iter().map(str::trim).filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ");
    if text.is_empty() { HeardWords::Endpoint } else { HeardWords::Final(text) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pcm::pcm16_wav;

    #[test]
    fn a_spoken_answer_is_mono_pcm16_at_its_own_rate() {
        let wav = pcm16_wav(24_000, 1, &[1, 0, 0xFF, 0xFF]).expect("fits");
        assert_eq!(spoken_sound(Some(&wav)), Ok(SpokenSound { sample_rate: 24_000, samples: vec![1, -1] }));
        assert_eq!(spoken_sound(None), Err(SpokenRefusal::NoAudio));
        let stereo = pcm16_wav(24_000, 2, &[1, 0, 2, 0]).expect("fits");
        assert_eq!(spoken_sound(Some(&stereo)), Err(SpokenRefusal::NotMonoPcm16Wav));
        assert_eq!(spoken_sound(Some(b"not a clip")), Err(SpokenRefusal::NotMonoPcm16Wav));
        let empty = pcm16_wav(24_000, 1, &[]).expect("fits");
        assert_eq!(spoken_sound(Some(&empty)), Err(SpokenRefusal::NoWholeSamples));
        let odd = pcm16_wav(24_000, 1, &[1, 2, 3]).expect("fits");
        assert_eq!(spoken_sound(Some(&odd)), Err(SpokenRefusal::NoWholeSamples));
    }

    #[test]
    fn the_wav_reader_skips_other_chunks_and_runs_a_streamed_length_to_the_end() {
        let mut wav = pcm16_wav(16_000, 1, &[5, 0, 6, 0]).expect("fits");
        // A LIST chunk of odd size, padded, before fmt.
        let list = [b"LIST".as_slice(), &3_u32.to_le_bytes(), &[9, 9, 9, 0]].concat();
        wav.splice(12..12, list);
        let clip = WavClip::parse(&wav).expect("reads");
        assert_eq!((clip.sample_rate, clip.data), (16_000, [5_u8, 0, 6, 0].as_slice()));
        assert_eq!(clip.duration_ms(), 1);
        let at = wav.len() - 8;
        wav[at..at + 4].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(WavClip::parse(&wav).expect("reads").data, &[5, 0, 6, 0]);
        assert_eq!(WavClip::parse(&wav[..20]), None, "no data chunk");
    }

    #[test]
    fn a_transcription_that_said_nothing_is_an_endpoint() {
        assert_eq!(heard_words([" Hello ", "", "there "]), HeardWords::Final("Hello there".to_owned()));
        assert_eq!(heard_words([" ", ""]), HeardWords::Endpoint);
    }
}
