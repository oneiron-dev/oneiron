//! The pack's stored rows: their bodies (written by name, `Draft::in_form`, so a field can be added later) and their
//! keys. Every key begins with the person's stored id and then a part that begins with `/`, so each row goes with
//! the erase of that person (`goes_with(people.person)`), on every machine, with this pack's body switched off.

use crate::kinds;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};

/// The fingerprint purposes of the pack's ids: a clip's and a run's id are made from the person and the act that
/// named them, never from content.
pub const CLIP_PURPOSE: Purpose = Purpose::new("asr.clip_id");
pub const RUN_PURPOSE: Purpose = Purpose::new("asr.run_id");

/// The split a clip falls in, fixed when it is kept. A held-out clip is never trained on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Split {
    Train,
    Dev,
    HeldOut,
}

/// Who wrote a label. A person's label replaces a teacher's; a teacher never replaces a person's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LabelBy {
    /// A teacher model through the hub's `model.transcribe`, served on this machine.
    TeacherOnDevice,
    /// A teacher model at a route that is not on this machine, under `asr.teacher.outside`.
    TeacherOutside,
    Person,
}

/// An adapter's state. Exactly one adapter of a person is in force, or none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdapterState {
    Candidate,
    InForce,
    Retired,
}

/// Held-out numbers in ten-thousandths: the word error rate (lower is better) and the vocabulary recall (higher is
/// better), of the model in question on the person's held-out clips, and how many clips they were taken on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Numbers {
    pub word_error: u32,
    pub vocabulary_recall: u32,
    pub clips: u32,
}

/// The end of a run as the pack last read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunEnd {
    /// The order is open: it waits, with the words of what blocks it (no GPU of the vault ready says so).
    Waits { blocked: Vec<String> },
    /// The order is placed on a machine of the vault and runs.
    Runs,
    /// The adapter came home and stands as a candidate of this version.
    Candidate { version: u32 },
    /// The order ended without an adapter: the word it ended in.
    Failed { word: String },
}

/// `asr.clip`: no text, no label; the audio is large bytes bound to the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipRow {
    pub clip: Id,
    pub media_type: String,
    pub microphone: String,
    pub length_ms: u64,
    pub split: Split,
    pub splits_version: u32,
    pub audio: BlobHash,
    pub bytes: u64,
    pub kept_at: Moment,
}

/// `asr.label`: the text of one clip and who wrote it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelRow {
    pub clip: Id,
    pub text: String,
    pub by: LabelBy,
    pub at: Moment,
}

/// `asr.adapter`: one version of a person's adapter, its bytes bound to the row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterRow {
    pub version: u32,
    pub base: String,
    pub run: Id,
    pub blob: BlobHash,
    pub bytes: u64,
    /// This adapter's numbers, the stock base's, and those of the adapter in force when it was measured (its
    /// version), all on the same held-out clips: a promotion compares on the same clips or not at all.
    pub numbers: Numbers,
    pub stock: Numbers,
    pub against: Option<(u32, Numbers)>,
    pub state: AdapterState,
    /// The version that was in force when this one was put in force: what `asr.adapter.back` brings back.
    pub before: Option<u32>,
}

/// `asr.run`: one tuning run. The order's id at `gpu-jobs`; no clip, label or text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunRow {
    pub run: Id,
    pub order: Id,
    pub base: String,
    pub splits_version: u32,
    pub train_ms: u64,
    pub rank: Option<u32>,
    pub end: RunEnd,
    pub asked_at: Moment,
}

/// The prefix of every row of `person` in `table`: the person's stored id, then `/<part>/`.
pub fn prefix(person: Id, part: &str) -> Vec<u8> {
    [person.to_stored().as_slice(), b"/", part.as_bytes(), b"/"].concat()
}

/// Both point reads and scans must use the same person prefix as writes.
pub(crate) trait SpeechRow: Serialize + serde::de::DeserializeOwned {
    const KIND: Name;
    const PART: &'static str;

    fn key(person: Id, id: Id) -> RowKey {
        let mut key = prefix(person, Self::PART);
        key.extend_from_slice(&id.to_stored());
        RowKey::new(Self::KIND, key)
    }
}

impl SpeechRow for ClipRow {
    const KIND: Name = kinds::CLIP;
    const PART: &'static str = "clip";
}

impl SpeechRow for LabelRow {
    const KIND: Name = kinds::LABEL;
    const PART: &'static str = "label";
}

impl SpeechRow for AdapterRow {
    const KIND: Name = kinds::ADAPTER;
    const PART: &'static str = "adapter";
}

impl SpeechRow for RunRow {
    const KIND: Name = kinds::RUN;
    const PART: &'static str = "run";
}

pub fn clip_key(person: Id, clip: Id) -> RowKey {
    ClipRow::key(person, clip)
}

pub fn label_key(person: Id, clip: Id) -> RowKey {
    LabelRow::key(person, clip)
}

/// An adapter is keyed by the run that made it: two runs settled in one firing are two rows (each numbered in the
/// batch that writes it), and a run settled again writes its own row again.
pub fn adapter_key(person: Id, run: Id) -> RowKey {
    AdapterRow::key(person, run)
}

pub fn run_key(person: Id, run: Id) -> RowKey {
    RunRow::key(person, run)
}

/// The person a stored key of this pack belongs to: its first 33 bytes, when a `/` follows them.
pub fn person_of(key: &[u8]) -> Option<Id> {
    let (id, rest) = key.split_at_checked(33)?;
    (rest.first() == Some(&b'/')).then(|| Id::from_stored(id)).flatten()
}

/// The split a clip falls in, from its id alone: one in ten held out, one in ten for the dev split, the rest for
/// training. CHOICE[split]: a fixed share, not a key: the brief names none, and a share that changed would move
/// clips between splits that a run already read (the splits are versioned instead).
pub fn split_of(clip: &Id) -> Split {
    match clip.as_bytes()[0] % 10 {
        0 => Split::HeldOut,
        1 => Split::Dev,
        _ => Split::Train,
    }
}

/// The version of the splits: raised when the rule of [`split_of`] changes.
pub const SPLITS_VERSION: u32 = 1;
