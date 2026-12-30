//! The pack's input and output forms, and the forms of its port `asr.runtime`: the arguments inside the core's
//! frame and the output bytes of each verb, postcard. `voice` calls `asr.clip.keep` with these forms; a host that
//! fills `asr.runtime` reads and answers its two forms (NOTES.md, "The names others lean on").

use crate::rows::{AdapterState, LabelBy, Numbers, RunEnd, Split};
use crate::slot_forms::{SlotAnswer, SlotDescribed, SlotRequest, names as slot_form};
use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const CLIP_KEEP_ARGS: Name = Name::new("asr.form.clip_keep_args");
    pub const CLIP_KEPT: Name = Name::new("asr.form.clip_kept");
    pub const CLIP_REF: Name = Name::new("asr.form.clip_ref");
    pub const CLIP_DROPPED: Name = Name::new("asr.form.clip_dropped");
    pub const CLIP_CORRECT_ARGS: Name = Name::new("asr.form.clip_correct_args");
    pub const CLIP_CORRECTED: Name = Name::new("asr.form.clip_corrected");
    pub const NOTHING: Name = Name::new("asr.form.nothing");
    pub const CLIPS_LISTED: Name = Name::new("asr.form.clips_listed");
    pub const VOCABULARY: Name = Name::new("asr.form.vocabulary");
    pub const TUNE_ASKED: Name = Name::new("asr.form.tune_asked");
    pub const ADAPTERS_LISTED: Name = Name::new("asr.form.adapters_listed");
    pub const ADAPTER_REF: Name = Name::new("asr.form.adapter_ref");
    pub const IN_FORCE: Name = Name::new("asr.form.in_force");
    pub const RUN_REF: Name = Name::new("asr.form.run_ref");
    pub const RUN_SEEN: Name = Name::new("asr.form.run_seen");
    pub const JOB_DONE: Name = Name::new("asr.form.job_done");
    pub const DECODE_ASKED: Name = Name::new("asr.form.decode_asked");
    pub const DECODED: Name = Name::new("asr.form.decoded");
    pub const RUNTIME_DESCRIBED: Name = Name::new("asr.form.runtime_described");
}

/// `asr.clip.keep`: one clip of the caller's own speech. The audio is the clip's bytes as the microphone gave them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipKeepArgs {
    pub audio: Vec<u8>,
    /// The audio's media type (`audio/wav`).
    pub media_type: String,
    /// The microphone's tag (`desk`, `phone`): evaluation stays honest across microphones. The clip's length is
    /// read from the sound's own header, never from the caller.
    pub microphone: String,
}

/// What `asr.clip.keep` answers: the clip's id and the split it fell in, or that nothing was kept and why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipKept {
    pub clip: Id,
    pub split: Split,
    pub bytes: u64,
}

/// One clip of the caller's, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipRef {
    pub clip: Id,
}

/// What `asr.clip.drop` answers: the rows it deleted (the clip and its label).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipDropped {
    pub clip: Id,
    pub rows: u32,
}

/// `asr.clip.correct`: the person's own text of one of their clips.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipCorrectArgs {
    pub clip: Id,
    pub text: String,
}

/// What `asr.clip.correct` answers: the clip and who wrote the label it replaced (none: it had none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipCorrected {
    pub clip: Id,
    pub replaced: Option<LabelBy>,
}

/// One clip in the answer of `asr.clips.list`, with its label's text (a read: its answer is kept nowhere).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipSeen {
    pub clip: Id,
    pub microphone: String,
    pub length_ms: u64,
    pub split: Split,
    pub label: Option<(LabelBy, String)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipsListed {
    pub clips: Vec<ClipSeen>,
    /// Clips that wait for a label, and why none was made (`asr.no_local_teacher`), when the last pass said so.
    pub unlabelled: u32,
}

/// One hotword: the name as the person is shown it, the stored key of the row it came from (hex), and its score.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotword {
    pub text: String,
    pub from_row: String,
}

/// What `asr.vocabulary.read` answers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Vocabulary {
    pub hotwords: Vec<Hotword>,
    /// The score sent with them, in thousandths: the entry that follows the model in force; none: the runtime's.
    pub score: Option<u32>,
}

/// One labelled training clip. The audio stays in the vault, named by its blob hash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrTuneClip {
    pub clip: Id,
    pub audio: BlobHash,
    pub media_type: String,
    pub label: String,
}

/// The trainer's input in `WorkloadPin.spec`, encoded with postcard for one run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsrTuneSpec {
    pub trainer_workload: Id,
    pub base: String,
    pub rank: Option<u32>,
    pub splits_version: u32,
    /// The training time the person corrected or confirmed, as on the run row.
    pub train_ms: u64,
    /// All visible labelled training clips, including teacher labels, in clip key order.
    pub clips: Vec<AsrTuneClip>,
}

/// What `asr.tune` answers: the run's id and its order's state as `gpu-jobs` answered it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TuneAsked {
    pub run: Id,
    pub order: Id,
    pub end: RunEnd,
}

/// One adapter in the answer of `asr.adapters.list`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterSeen {
    pub version: u32,
    pub base: String,
    pub run: Id,
    pub bytes: u64,
    pub hash: BlobHash,
    pub numbers: Numbers,
    pub state: AdapterState,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdaptersListed {
    pub adapters: Vec<AdapterSeen>,
}

/// One adapter of the caller's by its version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterRef {
    pub version: u32,
}

/// What `asr.adapter.promote` and `asr.adapter.back` answer: the version in force now and the one before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InForce {
    pub version: u32,
    pub before: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRef {
    pub run: Id,
}

/// What `asr.run.read` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSeen {
    pub run: Id,
    pub order: Id,
    pub splits_version: u32,
    pub train_ms: u64,
    pub end: RunEnd,
}

/// What a job answers: how many rows it wrote, and the words of what waits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobDone {
    pub written: u32,
    pub waiting: Vec<String>,
}

/// `asr.runtime.decode`: one clip to text. The adapter's bytes are named by their hash (the runtime reads them
/// from the vault; need ASR-N1); none: the stock base.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecodeAsked {
    pub base: String,
    pub media_type: String,
    /// The audio as standard base64 text, as the hub's slot carries it.
    pub audio: String,
    pub adapter: Option<BlobHash>,
    pub hotwords: Vec<String>,
    /// Thousandths; none: the runtime's own default.
    pub hotword_score: Option<u32>,
}

/// The answer of `asr.runtime.decode`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decoded {
    pub text: String,
    pub took_ms: u64,
}

/// The answer of `asr.runtime.describe`: the bases this machine can run.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDescribed {
    pub bases: Vec<String>,
}

/// Each form named by the verbs and the runtime port, once per name.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<ClipKeepArgs>(names::CLIP_KEEP_ARGS);
    w.form::<ClipKept>(names::CLIP_KEPT);
    w.form::<ClipRef>(names::CLIP_REF);
    w.form::<ClipDropped>(names::CLIP_DROPPED);
    w.form::<ClipCorrectArgs>(names::CLIP_CORRECT_ARGS);
    w.form::<ClipCorrected>(names::CLIP_CORRECTED);
    w.form::<()>(names::NOTHING);
    w.form::<ClipsListed>(names::CLIPS_LISTED);
    w.form::<Vocabulary>(names::VOCABULARY);
    w.form::<TuneAsked>(names::TUNE_ASKED);
    w.form::<AdaptersListed>(names::ADAPTERS_LISTED);
    w.form::<AdapterRef>(names::ADAPTER_REF);
    w.form::<InForce>(names::IN_FORCE);
    w.form::<RunRef>(names::RUN_REF);
    w.form::<RunSeen>(names::RUN_SEEN);
    w.form::<JobDone>(names::JOB_DONE);

    w.form::<SlotRequest>(slot_form::SLOT_REQUEST);
    w.form::<SlotAnswer>(slot_form::SLOT_ANSWER);
    w.form::<()>(slot_form::NOTHING);
    w.form::<SlotDescribed>(slot_form::SLOT_DESCRIBED);

    w.form::<DecodeAsked>(names::DECODE_ASKED);
    w.form::<Decoded>(names::DECODED);
    w.form::<RuntimeDescribed>(names::RUNTIME_DESCRIBED);
}
