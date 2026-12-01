// PORTED FROM crates/oneiron-speech/src/tts/hosted.rs @ fc850abbb26
//! The hosted speech and clone codecs. PORT of `crates/oneiron-speech/src/tts/cartesia.rs` (28),
//! `tts/elevenlabs.rs` (17), `tts/hosted.rs` (114), and `crates/oneiron-speech/src/design/` (`cartesia.rs` 77,
//! `elevenlabs.rs` 50, `hosted.rs` 113). The provider's own verification is relayed, never judged here.

use crate::forms::{Clip, Failure, FailureClass, Part, TargetState, WireReply, WireRequest, WireResult};
use base64::Engine;
use core_pack_api::base::fingerprint::{Id, Purpose};
use serde_json::json;
use serde_json::Value;

/// Old `tts/hosted.rs` `PCM_RATE`: hosted speech is PCM at 24,000 Hz.
pub const PCM_RATE: u32 = 24_000;
/// Old `tts/cartesia.rs` `CARTESIA_VERSION`.
pub const CARTESIA_VERSION: &str = "2026-08-14";

/// Old `tts/hosted.rs` `HostedWire`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostedWire {
    OpenAi,
    Cartesia,
    ElevenLabs,
}

/// A voice made at the provider (old `design/hosted.rs` `VendorVoice`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VendorVoice {
    pub provider_voice_id: String,
    pub state: TargetState,
}

/// The purpose of a clone form's multipart boundary.
pub const CLONE_BOUNDARY: Purpose = Purpose::new("model_wire.clone_boundary");
/// The most chunks a reference WAV is read through before it is taken as no PCM16 WAV.
pub const WAV_CHUNKS_MAX: usize = 64;

fn refused(class: FailureClass, detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(class) }
}

/// Old `url_safe`: a provider voice id holds no separator, whitespace or credential.
fn url_safe(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Old `pcm16_wav` of `oneiron-model/src/llm/media/wav.rs`: PCM16 samples as one WAV clip, none past 32 bits.
fn pcm16_wav(sample_rate: u32, channels: u16, samples: &[u8]) -> Option<Vec<u8>> {
    let data = u32::try_from(samples.len()).ok()?;
    let riff = data.checked_add(36)?;
    let block = channels.checked_mul(2)?;
    let byte_rate = sample_rate.checked_mul(u32::from(block))?;
    let mut wav = Vec::with_capacity(samples.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&riff.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&channels.to_le_bytes());
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&byte_rate.to_le_bytes());
    wav.extend_from_slice(&block.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    wav.extend_from_slice(samples);
    Some(wav)
}

/// A PCM16 WAV's rate, channels and samples (old `WavClip::parse` with `is_pcm16`), read through at most
/// [`WAV_CHUNKS_MAX`] chunks.
fn pcm16_clip(bytes: &[u8]) -> Option<(u32, u16, &[u8])> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if bytes.get(0..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut format, mut data) = (12usize, None, None);
    for _ in 0..WAV_CHUNKS_MAX {
        if at + 8 > bytes.len() {
            break;
        }
        let size = usize::try_from(u32_at(at + 4)?).ok()?;
        let body = at + 8;
        let end = body.checked_add(size)?;
        match bytes.get(at..at + 4)? {
            b"fmt " if size >= 16 => format = Some((u16_at(body)?, u16_at(body + 2)?, u32_at(body + 4)?, u16_at(body + 14)?)),
            b"data" => data = Some(bytes.get(body..end.min(bytes.len()))?),
            _ => {}
        }
        at = end.checked_add(size % 2)?;
    }
    let (tag, channels, rate, bits) = format?;
    (tag == 1 && bits == 16).then_some((rate, channels, data?))
}

/// Old Cartesia `joined_wav`: every clip as one PCM16 WAV, joined in order (FIX 1567). None unless there are several
/// and each is a PCM16 WAV of whole frames at one rate and channel count.
fn joined_wav(clips: &[Clip]) -> Option<Vec<u8>> {
    let wavs = clips.iter().map(|clip| pcm16_clip(&clip.audio)).collect::<Option<Vec<_>>>()?;
    let ((rate, channels, _), rest) = wavs.split_first()?;
    let frame = usize::from(*channels) * 2;
    let joins = |(r, c, data): &(u32, u16, &[u8])| r == rate && c == channels && frame > 0 && data.len() % frame == 0;
    if rest.is_empty() || !wavs.iter().all(joins) {
        return None;
    }
    let samples: Vec<u8> = wavs.iter().flat_map(|(_, _, data)| data.iter()).copied().collect();
    pcm16_wav(*rate, *channels, &samples)
}

/// Old `clip_file`: one clip's file name, by its place rather than its register.
fn clip_name(index: usize, media_type: &str) -> String {
    let extension: String = match media_type {
        "audio/mpeg" => "mp3".to_owned(),
        other => other.trim_start_matches("audio/").chars().filter(char::is_ascii_alphanumeric).collect(),
    };
    format!("clip-{index}.{extension}")
}

fn version_headers(wire: HostedWire) -> Vec<(String, String)> {
    match wire {
        HostedWire::Cartesia => vec![("cartesia-version".into(), CARTESIA_VERSION.into())],
        _ => Vec::new(),
    }
}

/// Old `tts/hosted.rs` `build`, with `tts/cartesia.rs` and `tts/elevenlabs.rs` `speech_request`.
pub fn build_speech(wire: HostedWire, wire_model: &str, text: &str, voice: &str) -> WireResult<WireRequest> {
    if text.trim().is_empty() {
        return Err(refused(FailureClass::InvalidRequest, "empty text"));
    }
    // The id may be interpolated into a URL path: no separators, whitespace or credentials.
    if !url_safe(voice) {
        return Err(refused(FailureClass::InvalidRequest, "voice id"));
    }
    let (path, query, body) = match wire {
        HostedWire::Cartesia => ("/tts/bytes".to_owned(), Vec::new(), json!({
            "model_id": wire_model, "transcript": text, "voice": { "mode": "id", "id": voice },
            "output_format": { "container": "raw", "encoding": "pcm_s16le", "sample_rate": PCM_RATE },
        })),
        HostedWire::ElevenLabs => (format!("/v1/text-to-speech/{voice}"), vec![("output_format".to_owned(), format!("pcm_{PCM_RATE}"))], json!({ "model_id": wire_model, "text": text })),
        HostedWire::OpenAi => return Err(refused(FailureClass::Unsupported, "openai hosted speech")),
    };
    let mut headers = version_headers(wire);
    headers.push(("content-type".into(), "application/json".into()));
    Ok(WireRequest { method: "POST".into(), path, query, headers, body: body.to_string().into_bytes() })
}

/// Old `tts/hosted.rs` `parse`: the reply's audio as one `Part::Audio`, a WAV of PCM at [`PCM_RATE`]; an odd last
/// byte is dropped.
pub fn parse_speech(_wire: HostedWire, reply: WireReply<'_>) -> WireResult<Part> {
    if !(200..300).contains(&reply.status) {
        return Err(crate::chat::classify_status(reply));
    }
    let whole = reply.body.len() - reply.body.len() % 2;
    if whole == 0 {
        return Err(Failure::of(FailureClass::Empty));
    }
    let wav = pcm16_wav(PCM_RATE, 1, &reply.body[..whole]).ok_or(Failure::of(FailureClass::Empty))?;
    Ok(Part::Audio { media_type: "audio/wav".into(), data: base64::engine::general_purpose::STANDARD.encode(wav) })
}

/// Old `design/hosted.rs` `clone_form` with the two vendors': the multipart request that makes a voice. Cartesia
/// takes one clip, made of every clip that joins into one (FIX 1567), and must be told its language; ElevenLabs
/// takes them all.
pub fn clone_request(wire: HostedWire, name: &str, language: &str, clips: &[Clip]) -> WireResult<WireRequest> {
    let first = clips.first().ok_or(refused(FailureClass::InvalidRequest, "no clip"))?;
    let (path, texts, files): (&str, Vec<(&str, &str)>, Vec<(&str, String, &str, Vec<u8>)>) = match wire {
        HostedWire::Cartesia => {
            if language.trim().is_empty() {
                return Err(refused(FailureClass::InvalidRequest, "language"));
            }
            let file = match joined_wav(clips) {
                Some(joined) => ("clip", "clip-0.wav".to_owned(), "audio/wav", joined),
                None => ("clip", clip_name(0, &first.media_type), first.media_type.as_str(), first.audio.clone()),
            };
            ("/voices/clone", vec![("name", name), ("language", language)], vec![file])
        }
        HostedWire::ElevenLabs => {
            let files = clips.iter().enumerate().map(|(index, clip)| ("files", clip_name(index, &clip.media_type), clip.media_type.as_str(), clip.audio.clone())).collect();
            ("/v1/voices/add", vec![("name", name)], files)
        }
        HostedWire::OpenAi => return Err(refused(FailureClass::Unsupported, "openai voice clone")),
    };
    let parts: Vec<&[u8]> = files.iter().map(|file| file.3.as_slice()).collect();
    let boundary = format!("oneiron-{}", Id::of(CLONE_BOUNDARY, &parts).to_hex());
    let mut body = Vec::new();
    for (field, value) in texts {
        body.extend_from_slice(format!("--{boundary}\r\ncontent-disposition: form-data; name=\"{field}\"\r\n\r\n{value}\r\n").as_bytes());
    }
    for (field, file_name, media_type, bytes) in &files {
        body.extend_from_slice(format!("--{boundary}\r\ncontent-disposition: form-data; name=\"{field}\"; filename=\"{file_name}\"\r\ncontent-type: {media_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let mut headers = version_headers(wire);
    headers.push(("content-type".into(), format!("multipart/form-data; boundary={boundary}")));
    Ok(WireRequest { method: "POST".into(), path: path.into(), query: Vec::new(), headers, body })
}

/// Old `design/hosted.rs` `cloned_voice`: the id must be safe in a URL path; ElevenLabs holds a voice for its own
/// verification when the reply says `requires_verification` (FIX 1567), relayed as it is.
pub fn cloned_voice(wire: HostedWire, body: &Value) -> WireResult<VendorVoice> {
    let field = match wire {
        HostedWire::Cartesia => "id",
        HostedWire::ElevenLabs => "voice_id",
        HostedWire::OpenAi => return Err(refused(FailureClass::Unsupported, "openai voice clone")),
    };
    let id = body.get(field).and_then(Value::as_str).filter(|id| url_safe(id)).ok_or(Failure::of(FailureClass::Empty))?;
    let awaiting = wire == HostedWire::ElevenLabs && body.get("requires_verification") == Some(&Value::Bool(true));
    Ok(VendorVoice { provider_voice_id: id.to_owned(), state: if awaiting { TargetState::Awaiting } else { TargetState::Verified } })
}

/// Old `design/hosted.rs` `voice_path`: refuses an id that is not URL-safe (old `url_safe`).
pub fn voice_path(wire: HostedWire, provider_voice_id: &str) -> WireResult<String> {
    if !url_safe(provider_voice_id) {
        return Err(refused(FailureClass::InvalidRequest, "voice id"));
    }
    match wire {
        HostedWire::Cartesia => Ok(format!("/voices/{provider_voice_id}")),
        HostedWire::ElevenLabs => Ok(format!("/v1/voices/{provider_voice_id}")),
        HostedWire::OpenAi => Err(refused(FailureClass::Unsupported, "openai voice clone")),
    }
}

/// Old `design/elevenlabs.rs` `is_verified`: verified there now, or needing no verification. Cartesia holds no voice
/// for verification.
pub fn is_verified(wire: HostedWire, body: &Value) -> bool {
    if wire != HostedWire::ElevenLabs {
        return true;
    }
    let verification = &body["voice_verification"];
    verification["is_verified"] == Value::Bool(true) || verification["requires_verification"] == Value::Bool(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(rate: u32, samples: &[u8]) -> Clip {
        Clip { media_type: "audio/wav".into(), audio: pcm16_wav(rate, 1, samples).unwrap(), words: String::new() }
    }

    #[test]
    fn a_speech_request_refuses_an_empty_text_and_a_voice_id_unsafe_in_a_path() {
        assert!(build_speech(HostedWire::Cartesia, "sonic", "  ", "v1").is_err());
        assert!(build_speech(HostedWire::ElevenLabs, "flash", "hi", "../v").is_err());
        let request = build_speech(HostedWire::ElevenLabs, "flash", "hi", "v-1").unwrap();
        assert_eq!((request.path.as_str(), request.query[0].1.as_str()), ("/v1/text-to-speech/v-1", "pcm_24000"));
        let request = build_speech(HostedWire::Cartesia, "sonic", "hi", "v1").unwrap();
        assert_eq!(request.headers[0], ("cartesia-version".into(), CARTESIA_VERSION.into()));
    }

    #[test]
    fn speech_answers_as_a_wav_of_whole_samples_and_an_empty_one_is_refused() {
        let reply = |body: &'static [u8]| WireReply { status: 200, headers: &[], body };
        let Part::Audio { data, .. } = parse_speech(HostedWire::Cartesia, reply(&[1, 2, 3])).unwrap() else { panic!() };
        let wav = base64::engine::general_purpose::STANDARD.decode(data).unwrap();
        assert_eq!((wav.len(), &wav[24..28]), (46, &24_000u32.to_le_bytes()[..]));
        assert_eq!(parse_speech(HostedWire::Cartesia, reply(&[1])).unwrap_err().class, FailureClass::Empty);
    }

    #[test]
    fn cartesia_clones_from_one_joined_clip_and_elevenlabs_from_all_fix_1567() {
        let clips = [wav(16_000, &[1, 2]), wav(16_000, &[3, 4])];
        let request = clone_request(HostedWire::Cartesia, "n", "en", &clips).unwrap();
        let body = String::from_utf8_lossy(&request.body);
        assert_eq!(body.matches("filename=").count(), 1);
        assert!(request.body.windows(4).any(|w| w == [1, 2, 3, 4]));
        // Clips at two rates do not join: the first goes alone.
        let mixed = [wav(16_000, &[1, 2]), wav(24_000, &[3, 4])];
        assert!(!clone_request(HostedWire::Cartesia, "n", "en", &mixed).unwrap().body.windows(4).any(|w| w == [1, 2, 3, 4]));
        assert!(clone_request(HostedWire::Cartesia, "n", " ", &clips).is_err());
        let request = clone_request(HostedWire::ElevenLabs, "n", "", &clips).unwrap();
        assert_eq!(String::from_utf8_lossy(&request.body).matches("filename=").count(), 2);
        assert!(clone_request(HostedWire::ElevenLabs, "n", "", &[]).is_err());
    }

    #[test]
    fn a_voice_held_for_verification_is_relayed_as_awaiting_fix_1567() {
        let voice = cloned_voice(HostedWire::ElevenLabs, &json!({ "voice_id": "v1", "requires_verification": true })).unwrap();
        assert_eq!(voice.state, TargetState::Awaiting);
        assert_eq!(cloned_voice(HostedWire::Cartesia, &json!({ "id": "v2" })).unwrap().state, TargetState::Verified);
        assert!(cloned_voice(HostedWire::Cartesia, &json!({ "id": "a/b" })).is_err());
        assert!(voice_path(HostedWire::ElevenLabs, "a b").is_err());
        assert!(is_verified(HostedWire::ElevenLabs, &json!({ "voice_verification": { "requires_verification": false } })));
        assert!(!is_verified(HostedWire::ElevenLabs, &json!({ "voice_verification": { "is_verified": false } })));
    }
}
