//! The pack's input and output forms (postcard, fields in the order written) and its stored forms. Another pack
//! calls `codemode.execute`, `codemode.resume` and `codemode.status` with these; `NOTES.md` copies them.

use crate::call_journal::JournalEntry;
use crate::typed_prepare::ProgramLanguage;
use core_pack_api::ServedLink;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::BlobHash;
use serde::de::{Error, Unexpected};
use serde::{Deserialize, Deserializer, Serialize};

/// A read asked as a lens declares it: the verb of any pack or of the core with its arguments, and what it gives. The
/// form is `lens`' own `ReadDecl`, written once in the crate `forms-lens`.
pub use forms_lens::{ReadDecl as Question, ReadRole};

/// The names of the forms, as the verbs' declarations give them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const EXECUTE: Name = Name::new("codemode.form.execute");
    pub const RUN_NAMED: Name = Name::new("codemode.form.run_named");
    pub const RUN_ANSWER: Name = Name::new("codemode.form.run_answer");
    pub const CHECKER_REQUEST: Name = Name::new("codemode.form.checker_request");
    pub const TYPE_DIAGNOSTICS: Name = Name::new("codemode.form.type_diagnostics");
    pub const RUN_STATUS: Name = Name::new("codemode.form.run_status");
    pub const RESULT_READ: Name = Name::new("codemode.form.result_read");
    pub const RESULT_SLICE: Name = Name::new("codemode.form.result_slice");
    pub const CALLS_READ: Name = Name::new("codemode.form.calls_read");
    pub const CALLS_SLICE: Name = Name::new("codemode.form.calls_slice");
    pub const VIEW: Name = Name::new("codemode.form.view");
    pub const VIEWED: Name = Name::new("codemode.form.viewed");
}

/// Where a program came from, as its caller labels it. No label is a lane: `Vault` and `Outside { origin }` are bytes
/// handed in with the call, outside code whatever the label says (`Outside` keeps where it came from on the run); they
/// run only after a review while `codemode.outside_code.review` is on. `Record { record }` names a record the body
/// reads itself: only a record of the Owner's own hand, written from no other row, runs with no review.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeSource {
    #[default]
    Vault,
    Outside {
        origin: String,
    },
    Record {
        record: Id,
    },
    /// A callable skill (`pack-skills`) read as the caller through `skills.get`; carries no handed bytes.
    Skill {
        skill: Id,
    },
}

/// `codemode.execute`: the program as text (no model writes or changes it: CHOICE[CMODE-1]), the input handed to
/// it, the verbs it may call (each import is a verb of the catalogue, called by its name with the program's bytes
/// as its args), and where it came from. `framed`: the imports among `imports` that the program calls with a WHOLE
/// input frame it wrote (`core_pack_api::ActInput`), handed to the Gate unread; every other import's bytes are its
/// args, whatever they look like.
///
/// JavaScript and TypeScript: the program, as written and as prepared, and the UTF-8 input each have
/// a 1 MiB limit. The generated caller surface is not charged to the program. For larger files, fetch
/// or generate data in the program. `artifacts.upload`, `artifacts.upload_chunk` and `pages.create`
/// stream a large `bytes` (`Uint8Array`, byte array) or `bytes_b64` (base64 text) automatically, and
/// take the card of `store`, `toBase64`, `fromBase64` or `chunks` in its place; do not turn a returned
/// handle back into an array. Stored, encoded and decoded handles share 32 MiB per run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Execute {
    pub code: String,
    #[serde(default)]
    pub input: Vec<u8>,
    #[serde(default)]
    pub imports: Vec<Name>,
    #[serde(default)]
    pub source: CodeSource,
    #[serde(default)]
    pub framed: Vec<Name>,
    #[serde(default = "default_language")]
    pub language: ProgramLanguage,
}

fn default_language() -> ProgramLanguage {
    ProgramLanguage::TypeScript
}

/// What `codemode.execute` reads: an [`Execute`], and `model_ids` when the caller asks for it. The answers a
/// JavaScript or TypeScript program awaits from its dotted calls then come in the model view of ids; without it they
/// hold whole ids. A call that does not ask is written exactly as its [`Execute`], in JSON and in postcard.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename = "Execute")]
pub struct ExecuteInput {
    pub code: String,
    #[serde(default)]
    pub input: Vec<u8>,
    #[serde(default)]
    pub imports: Vec<Name>,
    #[serde(default)]
    pub source: CodeSource,
    #[serde(default)]
    pub framed: Vec<Name>,
    #[serde(default = "default_language")]
    pub language: ProgramLanguage,
    #[serde(
        default,
        deserialize_with = "read_model_ids",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub model_ids: bool,
}

/// The byte after a whole ordinary `Execute` that says `model_ids`: postcard's `true`.
const MODEL_IDS: u8 = 1;

/// Postcard has no place for a field that is left out, so the ordinary bytes end where the tag would stand. A byte
/// is unreadable only at that end; one that is there is the tag or no input of this verb.
fn read_model_ids<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    if from.is_human_readable() {
        return bool::deserialize(from);
    }
    match u8::deserialize(from) {
        Ok(MODEL_IDS) => Ok(true),
        Ok(other) => Err(D::Error::invalid_value(
            Unexpected::Unsigned(other.into()),
            &"the tag of model_ids",
        )),
        Err(_) => Ok(false),
    }
}

/// `codemode.resume`, `codemode.cancel`, `codemode.status`: one run, by its id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunNamed {
    pub run: Id,
}

/// Where a run is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    /// Started and not ended: a run whose act was stopped.
    Running,
    /// Ended with its output.
    Finished,
    /// Ended on a fault of the program or a stop of the bridge, with that word (`codemode.diverged` among them).
    Failed { word: Name },
    /// Cancelled: it has no next try.
    Cancelled,
    /// Code from outside the vault, not run: it waits on a reviewer's yes (`codemode.outside_code.review` is on).
    AwaitingReview,
    /// The guest let a held call escape. Only a reader of the act gets its id.
    EndedOnHeld { held: Option<Id> },
    /// The whole execution spent its time budget.
    Expired,
}

/// A check uses the same caller surface as the guest, but the original TypeScript text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckerRequest {
    pub declarations_dts: String,
    pub program_ts: String,
}

pub const MAX_TYPE_DIAGNOSTICS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypecheckStatus {
    Off,
    Checked,
    #[default]
    NotChecked,
    NotCheckedOnResume,
    Unavailable,
    TimedOut,
    Oversize,
    Failed,
}

/// Line and column are one-based in the caller's handed-in program.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeDiagnostic {
    pub line: u32,
    pub column: u32,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypeDiagnostics {
    #[serde(default)]
    pub status: TypecheckStatus,
    #[serde(default)]
    pub diagnostics: Vec<TypeDiagnostic>,
    #[serde(default)]
    pub truncated: u32,
}

impl TypeDiagnostics {
    fn empty(status: TypecheckStatus) -> Self {
        Self {
            status,
            ..Self::default()
        }
    }

    pub fn off() -> Self {
        Self::empty(TypecheckStatus::Off)
    }

    pub fn not_checked() -> Self {
        Self::default()
    }

    pub fn not_checked_on_resume() -> Self {
        Self::empty(TypecheckStatus::NotCheckedOnResume)
    }

    pub fn unavailable() -> Self {
        Self::empty(TypecheckStatus::Unavailable)
    }

    pub fn failed() -> Self {
        Self::empty(TypecheckStatus::Failed)
    }
}

/// The answer of `codemode.execute` and `codemode.resume`: the run, where it is, how many calls it settled, and
/// the program's output when it finished (the Gate keeps no copy of this answer: `answer_not_kept`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunAnswer {
    pub run: Id,
    pub state: RunState,
    pub calls: u64,
    pub output: Vec<u8>,
    #[serde(default)]
    pub type_diagnostics: TypeDiagnostics,
}

/// The answer of `codemode.status` and `codemode.cancel`: where the run is, never its code or its output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStatus {
    pub run: Id,
    pub state: RunState,
    pub calls: u64,
    pub outside: bool,
}

/// `codemode.result.read`: a stretch of a finished run's output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRead {
    pub run: Id,
    pub from: u64,
    pub len: u64,
}

/// The answer of `codemode.result.read`: the output's whole length and the stretch asked (cut at its end).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultSlice {
    pub total: u64,
    pub bytes: Vec<u8>,
}

/// `codemode.calls.read`: a stretch of a run's settled calls, whatever became of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallsRead {
    /// The run whose calls are read.
    pub run: Id,
    /// The number of the first call asked for: a run numbers its calls from 0.
    pub from: u64,
    /// How many calls are asked for, from that one on.
    pub count: u64,
}

/// The answer of `codemode.calls.read`: how many calls the run has settled, and those of the stretch asked (cut at the
/// journal's end). It says how each call was answered and never with what: no args, no answer's bytes, no digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallsSlice {
    /// How many calls the run's whole journal holds.
    pub total: u64,
    /// The calls of the stretch, in the order of their numbers.
    pub entries: Vec<JournalEntry>,
}

/// `codemode.view`: the sources to read for the caller, each answered by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewArgs {
    #[serde(with = "view_sources")]
    pub sources: Vec<ViewSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewSource {
    Question(Question),
    Code(Block),
}

/// A Code Mode program that only reads, its fields as an [`Execute`]'s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// The name its asker knows the answer by.
    pub handle: String,
    /// Empty when `source` names the record that holds the program.
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub input: Vec<u8>,
    pub imports: Vec<Name>,
    pub source: CodeSource,
    #[serde(default = "default_language")]
    pub language: ProgramLanguage,
    #[serde(
        default,
        deserialize_with = "read_model_ids",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub model_ids: bool,
}

// Postcard has no field boundaries. Inside a list the next source's tag (0 or 1) is not
// the optional byte of this Block. Keep both old tags byte-for-byte and distinguish an
// extended block before reading it. Standalone blocks and JSON need no such framing.
mod view_sources {
    use super::*;

    #[derive(Serialize, Deserialize)]
    enum Source<Q, B, M> {
        Question(Q),
        Code(B),
        Model(M),
    }

    pub(super) fn serialize<S: serde::Serializer>(
        sources: &[ViewSource],
        to: S,
    ) -> Result<S::Ok, S::Error> {
        if to.is_human_readable() {
            return sources.serialize(to);
        }
        to.collect_seq(sources.iter().map(|source| match source {
            ViewSource::Question(q) => Source::Question(q),
            ViewSource::Code(b) if b.model_ids => Source::Model(b),
            ViewSource::Code(b) => Source::Code(b),
        }))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Vec<ViewSource>, D::Error> {
        if from.is_human_readable() {
            return Vec::deserialize(from);
        }
        type Legacy = (
            String,
            String,
            Vec<u8>,
            Vec<Name>,
            CodeSource,
            ProgramLanguage,
        );
        type Wire = Source<Question, Legacy, Block>;
        Vec::<Wire>::deserialize(from)?
            .into_iter()
            .map(|source| {
                Ok(match source {
                    Wire::Question(q) => ViewSource::Question(q),
                    Wire::Code((handle, code, input, imports, source, language)) => {
                        ViewSource::Code(Block {
                            handle,
                            code,
                            input,
                            imports,
                            source,
                            language,
                            model_ids: false,
                        })
                    }
                    Wire::Model(block) if block.model_ids => ViewSource::Code(block),
                    Wire::Model(_) => return Err(D::Error::custom("missing model_ids tag")),
                })
            })
            .collect()
    }
}

/// The answer of `codemode.view`: one for each source, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Viewed {
    pub sources: Vec<SourceAnswer>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceAnswer {
    pub handle: String,
    pub state: SourceState,
    /// The rows the answer names or was made from, each with the version read and who wrote it.
    pub links: Vec<ServedLink>,
}

/// How one source ended. It says nothing of the sources beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceState {
    /// A question's answer, in the output form of its verb.
    Rows {
        role: ReadRole,
        verb: Name,
        output: Vec<u8>,
    },
    /// A block, where a run of its program would be: `Finished` with its text, `Failed` with what its uncaught error
    /// said, `Expired`, or `AwaitingReview`, not run.
    Ran { state: RunState, output: Vec<u8> },
    /// Not answered, with why.
    Refused(Refusal),
}

/// What the guest is handed as its input: the caller's input, and the clock and seed from the run's row
/// (CMODE-I4): a re-run sees the same.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestInput {
    pub input: Vec<u8>,
    pub frozen_unix_ms: u64,
    pub seed: [u8; 32],
}

/// The stored form of a run's end (`codemode.result`, key `<run>/end`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunEnd {
    pub state: RunState,
    /// The output inline, empty when it is kept as large bytes the row uses.
    pub output: Vec<u8>,
    /// The output kept as large bytes (longer than `codemode.result.inline_bytes`): its hash and length.
    pub kept: Option<(BlobHash, u64)>,
}

/// The value a form of this pack reads as: only the bytes `encode` wrote.
pub fn read<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Some(value),
        _ => None,
    }
}

pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("a form of this pack is plain data")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cm5_bind_and_defaults_execute_json_minimal_defaults_and_postcard_compat() {
        let json = r#"{"code":"finish(1)"}"#;
        let execute = serde_json::from_str::<Execute>(json).unwrap();
        let mut input = serde_json::from_str::<ExecuteInput>(json).unwrap();
        assert_eq!(input.code, "finish(1)");
        assert!(input.input.is_empty());
        assert!(input.imports.is_empty());
        assert_eq!(input.source, CodeSource::Vault);
        assert!(input.framed.is_empty());
        assert_eq!(input.language, ProgramLanguage::TypeScript);
        assert!(!input.model_ids);

        // The six fields in their original postcard order, then only the optional true tag.
        let mut bytes = encode(&(
            &input.code,
            &input.input,
            &input.imports,
            &input.source,
            &input.framed,
            input.language,
        ));
        assert_eq!(encode(&execute), bytes);
        assert_eq!(read::<Execute>(&bytes), Some(execute));
        assert_eq!(encode(&input), bytes);
        assert_eq!(read::<ExecuteInput>(&bytes).unwrap(), input);

        input.model_ids = true;
        bytes.push(1);
        assert_eq!(encode(&input), bytes);
        assert_eq!(read::<ExecuteInput>(&bytes).unwrap(), input);
    }
}
