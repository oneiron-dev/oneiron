// PORTED FROM crates/oneiron/src/ingest/meeting_audio/packing.rs @ fc850abbb26
//! Silence removal with source-clock maps and packs of `min_ms` to `max_ms` (90–120 seconds by default), cut only
//! at speech boundaries: an utterance that outlasts a pack is a pack whole.

use super::{AudioError, AudioResult, PackBounds, Pcm16, SourceSpan, SpeechPack, SpeechSpan};

/// Keep every speech sample once. Padding meets at silence midpoints, so it
/// neither duplicates audio nor crosses another utterance. Overlapping/touching
/// VAD spans are indivisible: 120s is the packing target, never a cut. An
/// uninterrupted utterance longer than 120s is its own pack, whole, marked
/// `oversize_no_boundary`; no pack is cut inside speech.
///
/// Prefer 90–120s of padded audio. Short tails and boundary-limited short packs
/// are unavoidable for some span sequences; never cut speech only to meet the
/// 90s target. Padding alone never causes an `oversize_no_boundary` exception.
pub fn pack_speech(
    spans: &[SpeechSpan],
    duration_ms: u64,
    bounds: PackBounds,
) -> AudioResult<Vec<SpeechPack>> {
    let PackBounds { pad_ms, min_ms: min_pack_ms, max_ms: max_pack_ms } = bounds;
    if duration_ms == 0 {
        return Err(AudioError::InvalidAudio);
    }
    let mut speech: Vec<SpeechSpan> = Vec::new();
    let mut previous_start = 0;
    for span in spans {
        if span.start_ms >= span.end_ms
            || span.end_ms > duration_ms
            || span.start_ms < previous_start
        {
            return Err(AudioError::InvalidVad);
        }
        previous_start = span.start_ms;
        if let Some(previous) = speech.last_mut()
            && span.start_ms <= previous.end_ms
        {
            previous.end_ms = previous.end_ms.max(span.end_ms);
            continue;
        }
        speech.push(*span);
    }
    if speech.is_empty() {
        return Err(AudioError::NoSpeech);
    }
    let mut padded = Vec::with_capacity(speech.len());
    for (index, span) in speech.iter().enumerate() {
        let left = index.checked_sub(1).map_or(0, |previous| {
            speech[previous].end_ms + (span.start_ms - speech[previous].end_ms) / 2
        });
        let right = speech.get(index + 1).map_or(duration_ms, |next| {
            span.end_ms + (next.start_ms - span.end_ms) / 2
        });
        let mut start = span.start_ms.saturating_sub(pad_ms).max(left);
        let mut end = span.end_ms.saturating_add(pad_ms).min(right);
        if span.end_ms - span.start_ms <= max_pack_ms && end - start > max_pack_ms {
            let trim_right = (end - start - max_pack_ms).min(end - span.end_ms);
            end -= trim_right;
            start += (end - start).saturating_sub(max_pack_ms);
        }
        padded.push((start, end));
    }
    // These intervals do not overlap and lie within duration_ms; their sum fits.
    let mut remaining_ms: u64 = padded.iter().map(|(start, end)| end - start).sum();
    let mut packs = Vec::new();
    let mut pack = empty_pack(1);
    for (span, (start, end)) in speech.iter().zip(padded) {
        let audio_ms = end - start;
        if !pack.source_spans.is_empty()
            && (audio_ms > max_pack_ms.saturating_sub(pack.audio_ms)
                || (pack.audio_ms >= min_pack_ms
                    && remaining_ms > max_pack_ms.saturating_sub(pack.audio_ms)))
        {
            packs.push(pack);
            pack = empty_pack(packs.len() + 1);
        }
        remaining_ms -= audio_ms;
        let pack_start_ms = pack.audio_ms;
        pack.audio_ms += audio_ms;
        pack.speech_ms += span.end_ms - span.start_ms;
        pack.oversize_no_boundary = pack.speech_ms > max_pack_ms;
        pack.source_spans.push(SourceSpan {
            source_start_ms: start,
            source_end_ms: end,
            pack_start_ms,
            pack_end_ms: pack.audio_ms,
        });
    }
    packs.push(pack);
    Ok(packs)
}

fn empty_pack(index: usize) -> SpeechPack {
    SpeechPack {
        pack_id: format!("pack-{index:04}"),
        speech_ms: 0,
        audio_ms: 0,
        oversize_no_boundary: false,
        source_spans: Vec::new(),
    }
}

pub fn packed_audio(audio: &Pcm16, pack: &SpeechPack) -> AudioResult<Pcm16> {
    let mut samples = Vec::new();
    for span in &pack.source_spans {
        let start = sample_index(span.source_start_ms, audio.samples.len())?;
        let end = sample_index(span.source_end_ms, audio.samples.len())?;
        samples.extend_from_slice(
            audio
                .samples
                .get(start..end)
                .ok_or(AudioError::InvalidAudio)?,
        );
    }
    Ok(Pcm16 { samples })
}

fn sample_index(ms: u64, max: usize) -> AudioResult<usize> {
    Ok(
        usize::try_from(ms.checked_mul(16).ok_or(AudioError::InvalidAudio)?)
            .map_err(|_| AudioError::InvalidAudio)?
            .min(max),
    )
}

/// A word crossing removed silence is refused, never stretched across a gap.
/// A seam with contiguous source audio is safe to cross (close VAD boundaries).
pub fn source_times(pack: &SpeechPack, start: u64, end: u64) -> AudioResult<(u64, u64)> {
    if start >= end {
        return Err(AudioError::InvalidWords);
    }
    let Some(index) = pack
        .source_spans
        .iter()
        .position(|span| start >= span.pack_start_ms && start < span.pack_end_ms)
    else {
        return Err(AudioError::InvalidWords);
    };
    let first = &pack.source_spans[index];
    let source_start = first.source_start_ms + (start - first.pack_start_ms);
    for (offset, span) in pack.source_spans[index..].iter().enumerate() {
        if offset > 0 {
            let previous = &pack.source_spans[index + offset - 1];
            if previous.source_end_ms != span.source_start_ms {
                return Err(AudioError::WordCrossesPackSeam);
            }
        }
        if end <= span.pack_end_ms {
            return Ok((
                source_start,
                span.source_start_ms + (end - span.pack_start_ms),
            ));
        }
    }
    Err(AudioError::InvalidWords)
}
