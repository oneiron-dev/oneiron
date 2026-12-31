//! The pack's input and output forms (the arguments inside the core's frame and each verb's output, encoded with
//! postcard), the forms of the port `skills.rank`, and the stored forms of its own rows.

pub use crate::fit_rule::{ScanGovernance, ScanRisk, ScanVerdict, StaticScan};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
pub use core_pack_api::declaration::ExpectedPackage;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize};

use forms_skills::tail;
/// The forms other packs read, write or answer with, written once in the crate `forms-skills`: one version as
/// `skills.get` gives it, a load, and the port `skills.rank`.
pub use forms_skills::{
    FilePart, GetArgs, Got, LoadSeen, Needs, Origin, RankAnswer, RankCandidate, RankRequest,
    RankScore, Role, SkillSeen, SkillState,
};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const GET_ARGS: Name = Name::new("skills.form.get_args");
    pub const GOT: Name = Name::new("skills.form.got");
    pub const LIST_ARGS: Name = Name::new("skills.form.list_args");
    pub const SEEN_LIST: Name = Name::new("skills.form.seen_list");
    pub const FIND_ARGS: Name = Name::new("skills.form.find_args");
    pub const FOUND_LIST: Name = Name::new("skills.form.found_list");
    pub const LOADS_ARGS: Name = Name::new("skills.form.loads_args");
    pub const LOAD_LIST: Name = Name::new("skills.form.load_list");
    pub const CALL_ARGS: Name = Name::new("skills.form.call_args");
    pub const RESOLVED: Name = Name::new("skills.form.resolved");
    pub const LOAD_ARGS: Name = Name::new("skills.form.load_args");
    pub const LOADED: Name = Name::new("skills.form.loaded");
    pub const SAVE_ARGS: Name = Name::new("skills.form.save_args");
    pub const FROM_TALK_ARGS: Name = Name::new("skills.form.from_talk_args");
    pub const FROM_TALK_SAVED: Name = Name::new("skills.form.from_talk_saved");
    pub const RECORD_OUTPUT_ARGS: Name = Name::new("skills.form.record_output_args");
    pub const OUTPUT_RECORDED: Name = Name::new("skills.form.output_recorded");
    pub const FORK_ARGS: Name = Name::new("skills.form.fork_args");
    pub const SAVED: Name = Name::new("skills.form.saved");
    pub const VERSION_ARGS: Name = Name::new("skills.form.version_args");
    pub const MOVED: Name = Name::new("skills.form.moved");
    pub const SECTION_REQUEST: Name = Name::new("skills.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("skills.form.section_answer");
    pub const RANK_REQUEST: Name = Name::new("skills.form.rank_request");
    pub const RANK_ANSWER: Name = Name::new("skills.form.rank_answer");
    /// The port `hubs.taker`: fetched bytes of a skill in, new version and state out.
    pub const FETCHED: Name = Name::new("hubs.form.fetched");
    pub const TAKEN: Name = Name::new("hubs.form.taken");
}

/// `skills.list`: the versions shown at the call's place. `name`: only that skill's; `states` empty: in use only.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListArgs {
    pub name: Option<String>,
    pub states: Vec<SkillState>,
    pub count: Option<u32>,
}

/// `skills.find`: the versions in use that fit a task's words. `page`: a page's address, for site skills only the
/// exact origin matches. `task_type` is handed to the filler of `skills.rank`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindArgs {
    pub words: String,
    pub page: Option<String>,
    pub task_type: Option<Name>,
    pub count: Option<u32>,
}

/// One version `find` gives: the one line a run is always shown, and its place in the order (0 first).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillFound {
    pub seen: SkillSeen,
    /// `<name>: <description>`, cut to `skills.load.index_line_tokens`.
    pub line: String,
    /// The filler's score when a filler of `skills.rank` scored it.
    pub score: Option<i64>,
}

/// `skills.loads`: the loads recorded, by run, by version, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadsArgs {
    pub run: Option<Id>,
    pub skill: Option<Id>,
}

/// `skills.call`: a callable resolved by exact hash, with the arguments of this call (JSON text).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallArgs {
    pub skill: Id,
    pub hash: String,
    pub arguments: String,
}

/// The sandbox tier a callable runs in: foreign when it or any ancestor was taken from outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Tier {
    Native,
    Foreign,
}

/// What a runner is handed: the program with the frozen arguments, and the shape its answer must fit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolved {
    pub skill: Id,
    pub hash: String,
    pub script: String,
    pub tier: Tier,
    /// The declared shape of the answer (JSON text).
    pub returns: String,
    /// Instead of a script, a verb for the caller to invoke under its own powers.
    #[serde(
        default,
        deserialize_with = "tail",
        skip_serializing_if = "Option::is_none"
    )]
    pub verb: Option<Name>,
}

/// `skills.load`: the run, the version and the exact hash the run names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadArgs {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    pub whole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loaded {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    pub whole: bool,
}

/// The most source rows one save may name, counted before duplicate keys are removed.
pub const SAVE_SOURCES_AT_MOST: usize = 256;

/// `skills.save`: the whole `SKILL.md` (the form of a skill file) and the files beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveArgs {
    pub file: String,
    pub files: Vec<FilePart>,
    /// True: the skill's name is protected from this version on. False keeps what the name has.
    pub protected: bool,
    /// The pack that ships this file. Kept as the origin only when the act is that pack's own.
    pub shipped_by: Option<Name>,
    /// Rows this version was written from. Older saves end at `shipped_by` and name no sources.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "tail"
    )]
    pub written_from: Vec<RowKey>,
}

/// `skills.from_talk`: cite the selection in order, supplying a file or naming one to extract.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromTalkArgs {
    pub messages: Vec<RowKey>,
    pub file: Option<String>,
    pub name: Option<String>,
    pub hint: Option<String>,
    pub files: Vec<FilePart>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromTalkSaved {
    pub saved: Saved,
    pub cited: Vec<RowKey>,
    pub neighbours: Vec<Id>,
}

/// `skills.record_output`: the first answer to one occurrence of a campaign case.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordOutputArgs {
    pub campaign: Id,
    pub skill: Id,
    pub case: RowKey,
    pub output: RowKey,
    pub measures: Vec<crate::experiment_forms::RunMeasure>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputRecorded {
    pub campaign: Id,
    pub skill: Id,
    pub hash: String,
    pub case: RowKey,
    pub output: RowKey,
}

/// The occurrence pins both the case key and its row version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialOutputRow {
    pub campaign: Id,
    pub skill: Id,
    pub hash: String,
    pub occurrence: Id,
    pub output: RowKey,
    pub measures: Vec<crate::experiment_forms::RunMeasure>,
}

/// `skills.fork`: a new version made from `parent` under a name and a version of its own. `file`: the changed
/// `SKILL.md`; `None` copies the parent's.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ForkArgs {
    pub parent: Id,
    pub name: String,
    pub version: String,
    pub file: Option<String>,
    /// The files beside the fork's `SKILL.md`, in place of the parent's whole tree: an empty list is a tree with
    /// no file. `None` inherits the parent's. (Added at the end: a form that ends at `file` reads as `None`.)
    #[serde(default, deserialize_with = "tail")]
    pub files: Option<Vec<FilePart>>,
    /// A second parent for lineage. The first still supplies the default files.
    #[serde(default, deserialize_with = "tail")]
    pub also: Option<Id>,
}

impl Serialize for ForkArgs {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        // Even an inherited tree needs its place in front of a second parent.
        let files = self.files.is_some() || self.also.is_some();
        let fields = 4 + usize::from(files) + usize::from(self.also.is_some());
        let mut form = to.serialize_struct("ForkArgs", fields)?;
        form.serialize_field("parent", &self.parent)?;
        form.serialize_field("name", &self.name)?;
        form.serialize_field("version", &self.version)?;
        form.serialize_field("file", &self.file)?;
        if files {
            form.serialize_field("files", &self.files)?;
        }
        if self.also.is_some() {
            form.serialize_field("also", &self.also)?;
        }
        form.end()
    }
}

/// What `save` and `fork` answer: ids, a state and counts, no word of the skill.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    pub skill: Id,
    pub hash: String,
    pub state: SkillState,
    /// False: the same bytes under the same name were already held here, and nothing was written.
    pub wrote: bool,
    /// How many rules of the fit step hit.
    pub hits: u32,
    /// This save took the intent of the version in use rather than one in the file.
    #[serde(default, deserialize_with = "tail")]
    pub inherited_intent: bool,
}

/// The input of `admit`, `reject`, `revert`, `archive`, `restore` and `mark_stale`: one version.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct VersionArgs {
    pub skill: Id,
    /// Only for `archive`: the name of the skill taking its place.
    #[serde(default, deserialize_with = "tail")]
    pub replaced_by: Option<String>,
}

impl Serialize for VersionArgs {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let fields = 1 + usize::from(self.replaced_by.is_some());
        let mut form = to.serialize_struct("VersionArgs", fields)?;
        form.serialize_field("skill", &self.skill)?;
        if self.replaced_by.is_some() {
            form.serialize_field("replaced_by", &self.replaced_by)?;
        }
        form.end()
    }
}

/// What a move of the life answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub skill: Id,
    pub state: SkillState,
    /// The other version of the name whose state this move changed (replaced by an admit, back in use by a revert).
    pub other: Option<Id>,
}

/// The most versions one call of `skills.rank.score` is handed, and the most `find` and `list` answer.
pub const RANK_CANDIDATES_AT_MOST: usize = 256;

/// The stored form of a `skills.state` row: the life of a version, not its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateRow {
    pub state: SkillState,
    /// When it came into this state, and who moved it there.
    pub since: Moment,
    pub by: Id,
    /// The version of the name that was in use when this one was admitted: what `skills.revert` brings back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<Id>,
    /// The state it had before it was archived, rejected or marked stale: what `skills.restore` brings back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<SkillState>,
    /// How many rules of the fit step hit at its birth.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hits: u32,
    /// How many gone sources a person accepted when restoring this version from stale: it is stale again only
    /// when more are gone.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub gone_seen: u32,
    /// The replacement named at archive, cleared on restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaced_by: Option<String>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The stored form of a `skills.file` row: the path, the length and the hash of its large bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRow {
    pub path: String,
    pub len: u64,
    pub hash: String,
}

/// One file of a fetched package: its path inside the tree and its bytes (canonical `hubs.taker` wire form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    pub path: String,
    pub content: Vec<u8>,
}

/// The label an Owner gave a hub (canonical `hubs.taker` wire form).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum HubTrust {
    Verified,
    Community,
    Untrusted,
}

/// The request of `hubs.taker.take`: canonical 9-field fetched package form matching `pack-hubs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fetched {
    pub kind: Name,
    pub bytes: Vec<u8>,
    pub files: Vec<PackageFile>,
    pub content_hash: String,
    pub hub_ref: String,
    pub trust: HubTrust,
    pub scan: Option<StaticScan>,
    pub advisory_ids: Vec<String>,
    pub expected: Option<ExpectedPackage>,
}

/// The answer of `hubs.taker.take`: the taker's new version and the state it landed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    pub version: Id,
    pub state: Name,
}
