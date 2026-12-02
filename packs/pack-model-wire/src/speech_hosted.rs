// PORTED FROM crates/oneiron-speech/src/tts/hosted.rs @ fc850abbb26
//! The hosted speech and clone codecs. PORT of `crates/oneiron-speech/src/tts/cartesia.rs` (28),
//! `tts/elevenlabs.rs` (17), `tts/hosted.rs` (114), and `crates/oneiron-speech/src/design/` (`cartesia.rs` 77,
//! `elevenlabs.rs` 50, `hosted.rs` 113). The provider's own verification is relayed, never judged here.

use crate::forms::{Clip, Failure, FailureClass, Part, SlotRequest, TargetState, WireReply, WireRequest, WireResult};
use base64::Engine;
use crate::multipart::{self, Field};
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

/// The most chunks a reference WAV is read through before it is taken as no PCM16 WAV.
pub const WAV_CHUNKS_MAX: usize = 64;

fn refused(class: FailureClass, detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(class) }
}

/// Old `url_safe`: a provider voice id holds no separator, whitespace or credential.
fn url_safe(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The 44 bytes that head a PCM16 WAV of `data` bytes of samples (the head of old `pcm16_wav`), none past 32 bits:
/// the one writer of this header, for a whole clip here and for a stream of renders (`voxcpm2`).
pub(crate) fn pcm16_header(sample_rate: u32, channels: u16, data: u32) -> Option<Vec<u8>> {
    let riff = data.checked_add(36)?;
    let block = channels.checked_mul(2)?;
    let byte_rate = sample_rate.checked_mul(u32::from(block))?;
    let mut wav = Vec::with_capacity(44);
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
    Some(wav)
}

/// Old `pcm16_wav` of `oneiron-model/src/llm/media/wav.rs`: PCM16 samples as one WAV clip, none past 32 bits.
fn pcm16_wav(sample_rate: u32, channels: u16, samples: &[u8]) -> Option<Vec<u8>> {
    let mut wav = pcm16_header(sample_rate, channels, u32::try_from(samples.len()).ok()?)?;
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
    // Old `is_pcm16`: the plain tag or the extensible one (0xFFFE), at 16 bits.
    (matches!(tag, 1 | 0xFFFE) && bits == 16).then_some((rate, channels, data?))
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
// NAMES[model-routing]: the port's usage has no place for the characters spoken; that usage and the caller's
// params beside the fixed fields are not carried yet.
pub fn build_speech(wire: HostedWire, wire_model: &str, text: &str, voice: &str) -> WireResult<WireRequest> {
    if text.trim().is_empty() {
        return Err(refused(FailureClass::InvalidRequest, "empty text"));
    }
    // The id may be interpolated into a URL path: no separators, whitespace or credentials. (The OpenAI protocol
    // names its voice in the body: the old file held it to no such form.)
    if wire != HostedWire::OpenAi && !url_safe(voice) {
        return Err(refused(FailureClass::InvalidRequest, "voice id"));
    }
    let (path, query, body) = match wire {
        HostedWire::Cartesia => ("/tts/bytes".to_owned(), Vec::new(), json!({
            "model_id": wire_model, "transcript": text, "voice": { "mode": "id", "id": voice },
            "output_format": { "container": "raw", "encoding": "pcm_s16le", "sample_rate": PCM_RATE },
        })),
        HostedWire::ElevenLabs => (format!("/v1/text-to-speech/{voice}"), vec![("output_format".to_owned(), format!("pcm_{PCM_RATE}"))], json!({ "model_id": wire_model, "text": text })),
        HostedWire::OpenAi => (OPENAI_SPEECH_PATH.to_owned(), Vec::new(), json!({ "model": wire_model, "input": text, "voice": voice })),
    };
    let mut headers = version_headers(wire);
    headers.push(("content-type".into(), "application/json".into()));
    Ok(WireRequest { method: "POST".into(), path, query, headers, body: body.to_string().into_bytes() })
}

/// The speech path of the OpenAI protocol, under the route's base path.
pub const OPENAI_SPEECH_PATH: &str = "/audio/speech";

/// Old `tts/hosted.rs` `build` and `tts/openai_compat.rs` `prepare_speech`: a Speak call, checked whole before its
/// request is built. Text parts only (any other part is refused, never dropped); the script is the text parts
/// joined by blank lines (old `MediaRequest::text`); ONE voice: the call's typed voice or a raw provider id as the
/// `voice` param, never both (a raw name never stands in for a banked identity). Cartesia and ElevenLabs speak in
/// no default voice; the OpenAI protocol speaks as `alloy` and answers MP3 when the call names neither. The
/// caller's other params ride beside the fixed fields; one that names a fixed field is refused.
pub fn speech_request(wire: HostedWire, request: &SlotRequest) -> WireResult<WireRequest> {
    let invalid = |detail: &str| refused(FailureClass::InvalidRequest, detail);
    let mut texts = Vec::new();
    for part in request.messages.iter().flat_map(|message| &message.parts) {
        let Part::Text { text, .. } = part else { return Err(invalid("part")) };
        texts.push(text.as_str());
    }
    let mut params = crate::wire_common::wire_params(request, &[])?;
    let voice = match (request.voice.as_deref(), params.remove("voice")) {
        (Some(_), Some(_)) => return Err(invalid("voice twice")),
        (Some(id), None) => json!(id),
        (None, Some(raw)) if wire == HostedWire::OpenAi || raw.is_string() => raw,
        (None, None) if wire == HostedWire::OpenAi => json!("alloy"),
        _ => return Err(invalid("voice id")),
    };
    let built = build_speech(wire, &request.model, &texts.join("\n\n"), voice.as_str().unwrap_or("raw"))?;
    let mut body: serde_json::Map<String, Value> = serde_json::from_slice(&built.body).map_err(|_| invalid("body"))?;
    if wire == HostedWire::OpenAi {
        body.insert("voice".into(), voice);
    }
    for (key, value) in params {
        if key.is_empty() || body.contains_key(&key) {
            return Err(invalid("param"));
        }
        body.insert(key, value);
    }
    if wire == HostedWire::OpenAi {
        body.entry("response_format").or_insert_with(|| json!("mp3")).as_str().and_then(audio_type).ok_or_else(|| invalid("response_format"))?;
    }
    Ok(WireRequest { body: Value::Object(body).to_string().into_bytes(), ..built })
}

/// Old `tts/openai_compat.rs` `audio_type`: the media type a speech `response_format` names.
fn audio_type(format: &str) -> Option<&'static str> {
    Some(match format {
        "mp3" => "audio/mpeg",
        "opus" => "audio/opus",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "pcm" => "audio/pcm",
        _ => return None,
    })
}

/// The OpenAI protocol's spoken answer: the encoded audio as it came, of the type the request's format names (MP3
/// when it names none); no bytes is `empty`.
pub fn parse_encoded_speech(request: &SlotRequest, reply: WireReply<'_>) -> WireResult<Part> {
    if !(200..300).contains(&reply.status) {
        return Err(crate::chat::classify_status(reply));
    }
    let format = request.params.get("response_format").and_then(|text| serde_json::from_str::<String>(text).ok());
    let media_type = audio_type(format.as_deref().unwrap_or("mp3")).ok_or(Failure::of(FailureClass::InvalidRequest))?;
    if reply.body.is_empty() {
        return Err(Failure::of(FailureClass::Empty));
    }
    Ok(Part::Audio { media_type: media_type.into(), data: base64::engine::general_purpose::STANDARD.encode(reply.body) })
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
/// takes them all. Both carry `marker` as the voice's `description` (a field of each vendor's clone form): the
/// look finds the voice again by it ([`voices_page`]).
pub fn clone_request(wire: HostedWire, name: &str, language: &str, marker: &str, clips: &[Clip]) -> WireResult<WireRequest> {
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
            ("/voices/clone", vec![("name", name), ("description", marker), ("language", language)], vec![file])
        }
        HostedWire::ElevenLabs => {
            let files = clips.iter().enumerate().map(|(index, clip)| ("files", clip_name(index, &clip.media_type), clip.media_type.as_str(), clip.audio.clone())).collect();
            ("/v1/voices/add", vec![("name", name), ("description", marker)], files)
        }
        HostedWire::OpenAi => return Err(refused(FailureClass::Unsupported, "openai voice clone")),
    };
    let mut fields: Vec<Field<'_>> = texts.iter().map(|(name, value)| Field::Text { name, value }).collect();
    fields.extend(files.iter().map(|(name, file_name, media_type, bytes)| Field::File { name, file_name, media_type, bytes }));
    let form = multipart::write(&fields)?;
    let mut headers = version_headers(wire);
    headers.push(("content-type".into(), form.content_type));
    Ok(WireRequest { method: "POST".into(), path: path.into(), query: Vec::new(), headers, body: form.body })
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

/// The description a make writes on its voice: the make's act id, by which the look finds the voice again.
pub fn act_marker(act: &core_pack_api::base::fingerprint::Id) -> String {
    format!("made by act {}", act.to_hex())
}

/// The voices Cartesia lists in one page (its reference's largest `limit`; its default is 10).
pub const CARTESIA_VOICES_PAGE: u32 = 100;

/// One read of the account's OWN voices, with the vendor's version header (old `design/cartesia.rs`: "Every call
/// names CARTESIA_VERSION"): Cartesia `GET /voices?is_owner=true&limit=100`, the next page after the voice id
/// `after` (`starting_after`); ElevenLabs `GET /v1/voices`, one list.
pub fn look_request(wire: HostedWire, after: Option<&str>) -> WireResult<WireRequest> {
    let (path, mut query) = match wire {
        HostedWire::Cartesia => ("/voices", vec![("is_owner".to_owned(), "true".to_owned()), ("limit".to_owned(), CARTESIA_VOICES_PAGE.to_string())]),
        HostedWire::ElevenLabs => ("/v1/voices", Vec::new()),
        HostedWire::OpenAi => return Err(refused(FailureClass::Unsupported, "openai voice clone")),
    };
    query.extend(after.map(|after| ("starting_after".to_owned(), after.to_owned())));
    Ok(WireRequest { method: "GET".into(), path: path.into(), query, headers: version_headers(wire), body: Vec::new() })
}

/// The DELETE of the provider voice `provider_voice_id`, with the vendor's version header (old `design/cartesia.rs`
/// line 3: every call names it) at old `voice_path`.
pub fn delete_request(wire: HostedWire, provider_voice_id: &str) -> WireResult<WireRequest> {
    Ok(WireRequest { method: "DELETE".into(), path: voice_path(wire, provider_voice_id)?, query: Vec::new(), headers: version_headers(wire), body: Vec::new() })
}

/// One page of a list answer: the voice whose description is `marker`, with its state (ElevenLabs: verified there
/// or held for its verification, read as [`is_verified`]; Cartesia holds none), and else the cursor of the next
/// page: Cartesia's last voice id when its page says `has_more`, none when the list ends there. The list is
/// ElevenLabs' `voices`, or Cartesia's `data` (a bare list in its older versions). A search that finds nothing
/// proves nothing.
pub fn voices_page(wire: HostedWire, body: &Value, marker: &str) -> (Option<VendorVoice>, Option<String>) {
    let Some(list) = body.get("voices").or_else(|| body.get("data")).unwrap_or(body).as_array() else {
        return (None, None);
    };
    let field = if wire == HostedWire::ElevenLabs { "voice_id" } else { "id" };
    if let Some(voice) = list.iter().find(|voice| voice.get("description").and_then(Value::as_str) == Some(marker)) {
        let found = voice.get(field).and_then(Value::as_str).filter(|id| url_safe(id));
        let state = if is_verified(wire, voice) { TargetState::Verified } else { TargetState::Awaiting };
        return (found.map(|id| VendorVoice { provider_voice_id: id.to_owned(), state }), None);
    }
    let more = wire == HostedWire::Cartesia && body.get("has_more") == Some(&Value::Bool(true));
    (None, list.last().and_then(|voice| voice.get(field)).and_then(Value::as_str).filter(|id| more && url_safe(id)).map(str::to_owned))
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
        let request = clone_request(HostedWire::Cartesia, "n", "en", "m", &clips).unwrap();
        let body = String::from_utf8_lossy(&request.body);
        assert_eq!(body.matches("filename=").count(), 1);
        assert!(request.body.windows(4).any(|w| w == [1, 2, 3, 4]));
        // Clips at two rates do not join: the first goes alone.
        let mixed = [wav(16_000, &[1, 2]), wav(24_000, &[3, 4])];
        assert!(!clone_request(HostedWire::Cartesia, "n", "en", "m", &mixed).unwrap().body.windows(4).any(|w| w == [1, 2, 3, 4]));
        assert!(clone_request(HostedWire::Cartesia, "n", " ", "m", &clips).is_err());
        let request = clone_request(HostedWire::ElevenLabs, "n", "", "m", &clips).unwrap();
        assert_eq!(String::from_utf8_lossy(&request.body).matches("filename=").count(), 2);
        assert!(clone_request(HostedWire::ElevenLabs, "n", "", "m", &[]).is_err());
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

    /// Old `WavClip::is_pcm16` (`crates/oneiron-model/src/llm/media/wav.rs`, FIX 1567): a 16-bit clip written with
    /// the extensible header (format tag 0xFFFE) is PCM16 as a plain one is, and joins with it.
    #[test]
    fn a_pcm16_clip_with_the_extensible_header_joins_with_a_plain_one() {
        let plain = wav(24_000, &[1, 0, 2, 0]);
        let mut extensible = Vec::new();
        extensible.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        extensible.extend_from_slice(&40u32.to_le_bytes());
        extensible.extend_from_slice(&0xFFFEu16.to_le_bytes());
        extensible.extend_from_slice(&1u16.to_le_bytes());
        extensible.extend_from_slice(&24_000u32.to_le_bytes());
        extensible.extend_from_slice(&48_000u32.to_le_bytes());
        extensible.extend_from_slice(&2u16.to_le_bytes());
        extensible.extend_from_slice(&16u16.to_le_bytes());
        extensible.extend_from_slice(&[22, 0, 16, 0, 4, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71]);
        extensible.extend_from_slice(b"data");
        extensible.extend_from_slice(&4u32.to_le_bytes());
        extensible.extend_from_slice(&[3, 0, 4, 0]);
        let second = Clip { media_type: "audio/wav".into(), audio: extensible, words: String::new() };
        let joined = joined_wav(&[plain, second]).expect("both are PCM16 at one rate");
        assert_eq!(pcm16_clip(&joined), Some((24_000, 1, &[1u8, 0, 2, 0, 3, 0, 4, 0][..])));
    }
}
