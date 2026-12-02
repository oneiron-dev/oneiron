//! A person's clips and labels: keep, drop, correct, list; and the vocabulary as it stands.

use super::{AsrBody, adapters_of, answer, draft, hotword_score, hotwords, in_force, person, place_of, row_of, rows_of};
use crate::forms::{ClipCorrectArgs, ClipCorrected, ClipDropped, ClipKeepArgs, ClipKept, ClipRef, ClipSeen, ClipsListed, Hotword, Vocabulary};
use crate::rows::{self, ClipRow, LabelBy, LabelRow};
use crate::{keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// The longest media type and microphone tag a clip row holds, in bytes.
const TAG_BYTES: usize = 64;

/// The longest label a clip holds, in bytes: a ceiling that keeps the measure (words compared two by two) bounded,
/// set far above a dictated clip's words. A person's correction over it is refused; a teacher's is not kept.
pub(crate) const LABEL_BYTES: usize = 16_384;

/// A microphone's tag: 1 to 64 bytes of lower-case letters, digits, `-` and `_` (a tag, never a sentence).
fn tag_admitted(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= TAG_BYTES && tag.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// The most bytes of sound one clip holds: 8 MiB (two minutes of 16 kHz 16-bit mono is under 4 MiB).
pub(crate) const CLIP_BYTES_MAX: usize = 8 * 1024 * 1024;

/// The longest a clip plays, in milliseconds: two minutes, longer than one dictated utterance.
pub(crate) const CLIP_MS_MAX: u64 = 120_000;

/// A clip's length in milliseconds, read from its own bytes: a RIFF/WAVE sound's `fmt ` chunk gives its bytes a
/// second, and its `data` chunk, held whole, its size. A sound of another kind cannot be read here.
pub(crate) fn wav_length_ms(audio: &[u8]) -> Option<u64> {
    if audio.get(0..4)? != b"RIFF" || audio.get(8..12)? != b"WAVE" {
        return None;
    }
    let (mut at, mut byte_rate) = (12usize, None);
    while let Some(head) = audio.get(at..at.checked_add(8)?) {
        let size = u32::from_le_bytes(head[4..8].try_into().ok()?) as usize;
        let body = audio.get(at + 8..(at + 8).checked_add(size)?)?;
        match &head[0..4] {
            b"fmt " => byte_rate = Some(u32::from_le_bytes(body.get(8..12)?.try_into().ok()?)).filter(|r| *r > 0),
            b"data" => return Some(size as u64 * 1_000 / u64::from(byte_rate?)),
            _ => {}
        }
        // A chunk of odd size is padded to an even one.
        at += 8 + size + (size & 1);
    }
    None
}

/// A clip is kept only when it holds sound within the bounds, its own header says how long it plays, and it names
/// an audio media type and a tag. The length it answers is the header's.
pub(crate) fn clip_admitted(args: &ClipKeepArgs) -> Result<u64, &'static str> {
    if args.audio.is_empty() || args.audio.len() > CLIP_BYTES_MAX {
        return Err("a clip holds 1 byte to 8 MiB of sound (CLIP_BYTES_MAX)");
    }
    if !args.media_type.starts_with("audio/") || args.media_type.len() > TAG_BYTES {
        return Err("a clip's media type is an audio type of at most 64 bytes");
    }
    if !tag_admitted(&args.microphone) {
        return Err("a microphone's tag is 1 to 64 bytes of a-z, 0-9, - and _");
    }
    let length_ms = wav_length_ms(&args.audio).ok_or("a clip is a RIFF/WAVE sound whose header gives its rate and whose data it holds whole")?;
    if length_ms == 0 || length_ms > CLIP_MS_MAX {
        return Err("a clip plays more than 0 ms and at most two minutes (CLIP_MS_MAX)");
    }
    Ok(length_ms)
}

impl AsrBody {
    pub(super) fn clip_keep(&self, cx: &ActContext, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let args: ClipKeepArgs = self.args(&verbs::CLIP_KEEP, cx, input)?;
        let person = person(cx)?;
        // Nothing of the person's speech is kept while their own Setting is off.
        if !self.flag(cx, &keys::RETAIN_AUDIO) {
            return Err(Refusal::new(words::AUDIO_NOT_RETAINED, "asr.retain_audio is off for this person: nothing of their speech is kept"));
        }
        let length_ms = clip_admitted(&args).map_err(|why| Refusal::new(words::BAD_CLIP, why))?;
        // The id is a fingerprint of the person and the act that kept it, never of the sound.
        let clip = Id::of(rows::CLIP_PURPOSE, &[&person.to_stored(), &cx.act.to_stored()]);
        let audio = core.stage_blob(&args.audio)?;
        let split = rows::split_of(&clip);
        let bytes = args.audio.len() as u64;
        let row = ClipRow { clip, media_type: args.media_type, microphone: args.microphone, length_ms, split, splits_version: rows::SPLITS_VERSION, audio, bytes, kept_at: cx.at };
        let key = rows::clip_key(person, clip);
        let batch = Batch::new().put(draft(key.clone(), kinds::CLIP, cx.place, &row)).use_blob(key, audio);
        Ok(answer(&ClipKept { clip, split, bytes }, batch))
    }

    pub(super) fn clip_drop(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let ClipRef { clip } = self.args(&verbs::CLIP_DROP, cx, input)?;
        let person = person(cx)?;
        let key = rows::clip_key(person, clip);
        row_of::<ClipRow>(view, &key, cx).ok_or_else(|| Refusal::new(words::NO_SUCH_CLIP, "no clip of that id stands for this person here"))?;
        let label = rows::label_key(person, clip);
        let mut batch = Batch::new().delete(key);
        let mut deleted = 1;
        if row_of::<LabelRow>(view, &label, cx).is_some() {
            batch = batch.delete(label);
            deleted += 1;
        }
        Ok(answer(&ClipDropped { clip, rows: deleted }, batch))
    }

    pub(super) fn clip_correct(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let ClipCorrectArgs { clip, text } = self.args(&verbs::CLIP_CORRECT, cx, input)?;
        let person = person(cx)?;
        if text.len() > LABEL_BYTES {
            return Err(Refusal::new(words::BAD_CLIP, "a label is at most 16,384 bytes (LABEL_BYTES)"));
        }
        let clip_key = rows::clip_key(person, clip);
        row_of::<ClipRow>(view, &clip_key, cx).ok_or_else(|| Refusal::new(words::NO_SUCH_CLIP, "no clip of that id stands for this person here"))?;
        let key = rows::label_key(person, clip);
        // The label stands where its clip stands.
        let at = place_of(view, &clip_key, cx.place);
        let replaced = row_of::<LabelRow>(view, &key, cx).map(|l| l.by);
        let row = LabelRow { clip, text, by: LabelBy::Person, at: cx.at };
        Ok(answer(&ClipCorrected { clip, replaced }, Batch::new().put(draft(key, kinds::LABEL, at, &row))))
    }

    pub(super) fn clips_list(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::CLIPS_LIST, cx, input)?;
        let person = person(cx)?;
        let labels = rows_of::<LabelRow>(view, &kinds::LABEL, person, "label", cx);
        let mut listed = ClipsListed::default();
        for (_, _, clip) in rows_of::<ClipRow>(view, &kinds::CLIP, person, "clip", cx) {
            let label = labels.iter().find(|(_, _, l)| l.clip == clip.clip).map(|(_, _, l)| (l.by, l.text.clone()));
            listed.unlabelled += u32::from(label.is_none());
            listed.clips.push(ClipSeen { clip: clip.clip, microphone: clip.microphone, length_ms: clip.length_ms, split: clip.split, label });
        }
        Ok(answer(&listed, Batch::new()))
    }

    pub(super) fn vocabulary_read(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::VOCABULARY_READ, cx, input)?;
        let person = person(cx)?;
        let tuned = in_force(&adapters_of(view, person, cx)).is_some();
        let hotwords = hotwords(view).into_iter().map(|(text, key)| Hotword { text, from_row: hex(&key) }).collect();
        let score = hotword_score(&self.setting(cx, &keys::HOTWORDS_SCORE), tuned);
        Ok(answer(&Vocabulary { hotwords, score }, Batch::new()))
    }
}

/// Lower-case hex of `bytes`.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
