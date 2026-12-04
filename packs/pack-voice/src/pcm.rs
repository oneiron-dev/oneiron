// PORTED FROM crates/oneiron/src/voice_cascade/media/asr.rs @ fc850abbb26
//! The person's sound as the spine hands it in: 16-bit little-endian PCM,
//! interleaved channels. An utterance is cut by the same call that hears it
//! (asr.rs lines 10 to 102): audio past `voice.utterance.max_seconds` is not
//! refused but cut there, on a whole frame, and the rest starts the next;
//! a trailing half sample waits for the bytes that complete it. With it the
//! meter of one stretch of live hearing (media/stream.rs lines 10 to 90,
//! `voice.stream.max_audio_ms`: a longer call takes the next hold,
//! `// CHOICE[VOICE-stream]`) and the WAV clip of
//! `crates/oneiron-model/src/llm/media/wav.rs` (lines 80 to 108), the
//! `Audio { media_type: "audio/wav" }` part of `model.transcribe`.

use serde::{Deserialize, Serialize};

/// The media type of [`pcm16_wav`]'s clip.
pub const WAV_MEDIA_TYPE: &str = "audio/wav";

/// Why a sound step was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcmRefusal {
    /// A rate outside 8,000 to 192,000 Hz, or other than 1 or 2 channels.
    UnsupportedFormat,
    /// Sound handed in after the utterance buffer ended.
    AudioAfterEnd,
    /// No utterance number is left.
    SubmissionExhausted,
    /// The utterance is too long for one WAV clip's 32-bit length.
    UtteranceTooLong,
    /// The stretch of live hearing reached `voice.stream.max_audio_ms`:
    /// end it and open the next on a fresh hold.
    StreamBoundReached,
    /// The stretch's byte count overflowed.
    StreamExhausted,
}

/// The shape of the sound: its rate and its channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PcmFormatRead")]
pub struct PcmFormat {
    sample_rate: u32,
    channels: u16,
}

/// A format as it is read: it becomes a [`PcmFormat`] only through [`PcmFormat::new`], so a format a caller
/// hands back (inside a call's state) is one the constructor would have made, or it does not read.
#[derive(Deserialize)]
struct PcmFormatRead {
    sample_rate: u32,
    channels: u16,
}

impl TryFrom<PcmFormatRead> for PcmFormat {
    type Error = &'static str;
    fn try_from(read: PcmFormatRead) -> Result<Self, Self::Error> {
        PcmFormat::new(read.sample_rate, read.channels).map_err(|_| "a format of sound this pack does not take")
    }
}

impl PcmFormat {
    /// # Errors
    /// [`PcmRefusal::UnsupportedFormat`].
    pub fn new(sample_rate: u32, channels: u16) -> Result<Self, PcmRefusal> {
        if !(8_000..=192_000).contains(&sample_rate) || !(1..=2).contains(&channels) {
            return Err(PcmRefusal::UnsupportedFormat);
        }
        Ok(Self { sample_rate, channels })
    }

    #[must_use]
    pub fn sample_rate(self) -> u32 {
        self.sample_rate
    }

    #[must_use]
    pub fn channels(self) -> u16 {
        self.channels
    }

    /// Bytes of one frame: one 16-bit sample of each channel.
    fn block(self) -> usize {
        usize::from(self.channels) * 2
    }

    fn bytes_per_second(self) -> u64 {
        u64::from(self.sample_rate) * u64::from(self.channels) * 2
    }

    /// The whole milliseconds `bytes` play for, rounded up.
    #[must_use]
    pub fn played_ms(self, bytes: u64) -> u64 {
        bytes.saturating_mul(1_000).div_ceil(self.bytes_per_second().max(1))
    }
}

/// One utterance cut for a hearing call: its number and its WAV clip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutUtterance {
    pub submission: u64,
    pub wav: Vec<u8>,
}

/// The sound of the utterance being heard. A plain value the spine carries;
/// a clip it could not send is the spine's to keep for the next try.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UtteranceBuffer {
    format: PcmFormat,
    buffer: Vec<u8>,
    next_submission: u64,
    ended: bool,
}

impl UtteranceBuffer {
    #[must_use]
    pub fn new(format: PcmFormat) -> Self {
        Self { format, buffer: Vec::new(), next_submission: 0, ended: false }
    }

    /// The format of the sound this buffer takes: the one it was made with.
    #[must_use]
    pub fn format(&self) -> PcmFormat {
        self.format
    }

    fn max_bytes(&self, max_seconds: u32) -> usize {
        usize::try_from(self.format.bytes_per_second() * u64::from(max_seconds)).unwrap_or(usize::MAX)
    }

    /// Takes `pcm`. Each time the utterance would pass `max_seconds`
    /// (`voice.utterance.max_seconds`) it is cut there on a whole frame and
    /// handed back; the rest starts the next utterance.
    ///
    /// # Errors
    /// [`PcmRefusal::AudioAfterEnd`], and the refusals of [`Self::cut`].
    pub fn accept_audio(&mut self, mut pcm: &[u8], max_seconds: u32) -> Result<Vec<CutUtterance>, PcmRefusal> {
        if self.ended {
            return Err(PcmRefusal::AudioAfterEnd);
        }
        let block = self.format.block();
        // At least one frame an utterance, so a cut always makes progress.
        let max = self.max_bytes(max_seconds).max(block);
        let mut cuts = Vec::new();
        while self.buffer.len() + pcm.len() > max {
            let room = max.saturating_sub(self.buffer.len());
            let (head, rest) = pcm.split_at(room - room % block);
            self.buffer.extend_from_slice(head);
            cuts.extend(self.cut()?);
            pcm = rest;
        }
        self.buffer.extend_from_slice(pcm);
        Ok(cuts)
    }

    /// What was heard since the last cut, as one clip: the spine's turn
    /// detector marks an utterance's end here. An empty cut gives nothing.
    ///
    /// # Errors
    /// [`PcmRefusal::SubmissionExhausted`], [`PcmRefusal::UtteranceTooLong`].
    pub fn cut(&mut self) -> Result<Option<CutUtterance>, PcmRefusal> {
        let block = self.format.block();
        let whole = self.buffer.len() - self.buffer.len() % block;
        if whole == 0 {
            return Ok(None);
        }
        let next = self.next_submission.checked_add(1).ok_or(PcmRefusal::SubmissionExhausted)?;
        let wav = pcm16_wav(self.format.sample_rate, self.format.channels, &self.buffer[..whole])
            .ok_or(PcmRefusal::UtteranceTooLong)?;
        let submission = self.next_submission;
        self.next_submission = next;
        self.buffer.drain(..whole);
        Ok(Some(CutUtterance { submission, wav }))
    }

    /// The end of hearing: the last cut, then nothing more is taken. Again
    /// is harmless.
    ///
    /// # Errors
    /// The refusals of [`Self::cut`].
    pub fn end(&mut self) -> Result<Option<CutUtterance>, PcmRefusal> {
        if self.ended {
            return Ok(None);
        }
        let last = self.cut()?;
        self.ended = true;
        self.buffer.clear();
        Ok(last)
    }
}

/// The sound one stretch of live hearing carried, metered before it leaves.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamMeter {
    format: PcmFormat,
    bytes: u64,
}

impl StreamMeter {
    #[must_use]
    pub fn new(format: PcmFormat) -> Self {
        Self { format, bytes: 0 }
    }

    /// The milliseconds carried so far, rounded up.
    #[must_use]
    pub fn carried_ms(&self) -> u64 {
        self.format.played_ms(self.bytes)
    }

    /// The milliseconds the stretch may still carry under `max_audio_ms`.
    #[must_use]
    pub fn remaining_ms(&self, max_audio_ms: u64) -> u64 {
        max_audio_ms.saturating_sub(self.carried_ms())
    }

    /// Admits `len` more bytes. Sound past `max_audio_ms` is never sent:
    /// the stretch ends and the next opens on a fresh hold.
    ///
    /// # Errors
    /// [`PcmRefusal::StreamBoundReached`], [`PcmRefusal::StreamExhausted`].
    pub fn admit(&mut self, len: usize, max_audio_ms: u64) -> Result<(), PcmRefusal> {
        let bytes = self.bytes.checked_add(len as u64).ok_or(PcmRefusal::StreamExhausted)?;
        if self.format.played_ms(bytes) > max_audio_ms {
            return Err(PcmRefusal::StreamBoundReached);
        }
        self.bytes = bytes;
        Ok(())
    }
}

/// Little-endian 16-bit PCM samples, `channels` interleaved at
/// `sample_rate`, as one WAV clip. `None` when the samples overflow a
/// clip's 32-bit length.
#[must_use]
pub fn pcm16_wav(sample_rate: u32, channels: u16, samples: &[u8]) -> Option<Vec<u8>> {
    let data = u32::try_from(samples.len()).ok()?;
    let riff = data.checked_add(36)?;
    let block = channels.checked_mul(2)?;
    let byte_rate = sample_rate.checked_mul(u32::from(block))?;
    let mut wav = Vec::with_capacity(samples.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.extend_from_slice(samples);
    Some(wav)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mono_8k() -> PcmFormat {
        PcmFormat::new(8_000, 1).expect("supported")
    }

    // Reading line 1: a format that is read passes the constructor, so a buffer a caller hands back never holds
    // one that divides by nothing.
    #[test]
    fn a_format_the_constructor_refuses_does_not_read_and_a_buffer_that_holds_one_does_not_either() {
        let read = |rate: u32, channels: u16| postcard::from_bytes::<PcmFormat>(&postcard::to_allocvec(&(rate, channels)).expect("encodes"));
        assert_eq!(read(8_000, 1), Ok(mono_8k()));
        for (rate, channels) in [(8_000, 0), (8_000, 3), (0, 1), (7_999, 1), (192_001, 2)] {
            assert!(read(rate, channels).is_err(), "{rate} Hz, {channels} channels");
        }
        let buffer = postcard::to_allocvec(&((8_000_u32, 0_u16), vec![1_u8, 2, 3], 0_u64, false)).expect("encodes");
        assert!(postcard::from_bytes::<UtteranceBuffer>(&buffer).is_err());
    }

    #[test]
    fn only_8_to_192_khz_and_one_or_two_channels_are_taken() {
        assert_eq!(PcmFormat::new(7_999, 1), Err(PcmRefusal::UnsupportedFormat));
        assert_eq!(PcmFormat::new(192_001, 1), Err(PcmRefusal::UnsupportedFormat));
        assert_eq!(PcmFormat::new(16_000, 3), Err(PcmRefusal::UnsupportedFormat));
        assert_eq!(PcmFormat::new(16_000, 0), Err(PcmRefusal::UnsupportedFormat));
        assert!(PcmFormat::new(192_000, 2).is_ok());
    }

    #[test]
    fn an_utterance_past_the_bound_is_cut_on_a_whole_frame_and_none_is_refused() {
        let mut buffer = UtteranceBuffer::new(PcmFormat::new(8_000, 2).expect("supported"));
        // 1 s at 8 kHz stereo is 32,000 bytes; hand in 2.5 s and a half frame.
        let cuts = buffer.accept_audio(&vec![0_u8; 80_003], 1).expect("taken");
        assert_eq!(cuts.iter().map(|cut| cut.submission).collect::<Vec<_>>(), vec![0, 1]);
        assert!(cuts.iter().all(|cut| cut.wav.len() == 44 + 32_000));
        let last = buffer.end().expect("ends").expect("the rest");
        assert_eq!((last.submission, last.wav.len()), (2, 44 + 16_000), "the trailing half frame is dropped at the end");
        assert_eq!(buffer.accept_audio(&[0, 0], 1), Err(PcmRefusal::AudioAfterEnd));
        assert_eq!(buffer.end(), Ok(None));
    }

    #[test]
    fn a_trailing_half_sample_waits_and_an_empty_cut_gives_nothing() {
        let mut buffer = UtteranceBuffer::new(mono_8k());
        assert!(buffer.accept_audio(&[1], 120).expect("taken").is_empty());
        assert_eq!(buffer.cut(), Ok(None));
        buffer.accept_audio(&[2, 3], 120).expect("taken");
        let cut = buffer.cut().expect("cut").expect("one frame");
        assert_eq!(&cut.wav[44..], &[1, 2]);
    }

    #[test]
    fn the_clip_is_a_wav_header_then_the_samples() {
        let wav = pcm16_wav(16_000, 1, &[1, 2, 3, 4]).expect("fits");
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes([wav[4], wav[5], wav[6], wav[7]]), 40);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes([wav[28], wav[29], wav[30], wav[31]]), 32_000);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(&wav[44..], &[1, 2, 3, 4]);
    }

    #[test]
    fn a_stretch_of_live_hearing_ends_at_its_bound_and_the_refused_sound_is_not_counted() {
        let mut meter = StreamMeter::new(mono_8k());
        // 16,000 bytes a second: 1 byte is 1 ms rounded up.
        meter.admit(1, 1_000).expect("1 ms");
        assert_eq!(meter.carried_ms(), 1);
        meter.admit(15_999, 1_000).expect("to the bound");
        assert_eq!(meter.remaining_ms(1_000), 0);
        assert_eq!(meter.admit(1, 1_000), Err(PcmRefusal::StreamBoundReached));
        assert_eq!(meter.carried_ms(), 1_000);
    }
}
