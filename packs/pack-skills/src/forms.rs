//! The pack's input and output forms (the arguments inside the core's frame and each verb's output, encoded with
//! postcard), the forms of the port `skills.rank`, and the stored forms of its own rows.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::de::{SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::marker::PhantomData;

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
    pub const FORK_ARGS: Name = Name::new("skills.form.fork_args");
    pub const SAVED: Name = Name::new("skills.form.saved");
    pub const VERSION_ARGS: Name = Name::new("skills.form.version_args");
    pub const MOVED: Name = Name::new("skills.form.moved");
    pub const SECTION_REQUEST: Name = Name::new("skills.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("skills.form.section_answer");
    pub const RANK_REQUEST: Name = Name::new("skills.form.rank_request");
    pub const RANK_ANSWER: Name = Name::new("skills.form.rank_answer");
}

/// Where one version stands (the life table is `crate::life`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SkillState {
    /// Waits for an admit; never loaded.
    Candidate,
    /// The one version of its name that loads at its place.
    InUse,
    /// A later version of its name was admitted; a run that loaded it keeps reading it.
    Replaced,
    /// Taken out of use; restored by `skills.restore`.
    Archived,
    /// A candidate a person turned down; the row is kept as evidence.
    Rejected,
    /// A source it was made from is gone; it does not load.
    Stale,
}

/// How a version was born. What the caller says of it decides nothing: `Shipped` is written only when the act is
/// proved to be that pack's own.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Written,
    FromTalk,
    FromHub { hub_ref: String },
    Shipped { pack: Name },
}

/// What a skill is for: text a model reads, a workflow's tree kept as a file, or a program a runner calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Knowledge,
    Workflow,
    Callable,
}

/// What a skill says it needs: each list in byte order, no entry twice. A need is a statement and gives no power.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Needs {
    pub bins: Vec<String>,
    pub env: Vec<String>,
    pub mcp: Vec<String>,
    pub allowed_tools: Vec<String>,
}

/// One version as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSeen {
    /// The version's id: the id of its Entity. Every verb names a version by it.
    pub skill: Id,
    pub name: String,
    pub version: String,
    /// The one line of its frontmatter.
    pub description: String,
    /// The content hash of its files, 64 hex digits.
    pub hash: String,
    /// The version it was forked from.
    pub parent: Option<Id>,
    pub role: Role,
    pub needs: Needs,
    pub origin: Origin,
    pub protected: bool,
    pub state: SkillState,
    /// Who wrote it, by the core's stamp on its row.
    pub writer: Id,
    pub written: Moment,
}

/// Reads a field added at the end of a published form. Postcard applies no `serde(default)` at the end of its
/// input: a form that ends before the field reads as the field's default. Any byte there must read as the whole
/// field, so a cut or malformed tree is refused and never taken for one left out.
fn tail<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    struct Tail<T>(PhantomData<T>);
    impl<'de, T: Deserialize<'de> + Default> Visitor<'de> for Tail<T> {
        type Value = T;
        fn expecting(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
            to.write_str("a field added at the end of a form")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut rest: A) -> Result<T, A::Error> {
            // Postcard gives no size hint when fewer bytes than fields are left: for one field, none.
            if rest.size_hint().is_none() {
                return Ok(T::default());
            }
            Ok(rest.next_element()?.unwrap_or_default())
        }
    }
    if from.is_human_readable() {
        return T::deserialize(from);
    }
    from.deserialize_tuple(1, Tail(PhantomData))
}

/// `skills.get`: one version by its id; `text`: the whole version, its `SKILL.md` and the files beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub skill: Id,
    pub text: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Got {
    pub seen: SkillSeen,
    pub text: Option<String>,
    /// With the text, the files beside `SKILL.md` in the byte order of their paths: the two make `seen.hash` by
    /// [`crate::content_hash`]. (Added at the end: an answer with no file is, byte for byte, the form before it.)
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "tail"
    )]
    pub files: Vec<FilePart>,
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

/// One load: the stored form of a `skills.load_row` row, and what `skills.loads` gives.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadSeen {
    pub run: Id,
    pub skill: Id,
    pub hash: String,
    /// The whole body was loaded; false: the index line alone.
    pub whole: bool,
    pub at: Moment,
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

/// A file of a skill beside `SKILL.md`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    /// A plain relative path inside the skill's folder (`run.js`, `site.json`).
    pub path: String,
    pub bytes: Vec<u8>,
}

/// `skills.save`: the whole `SKILL.md` (the form of a skill file) and the files beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveArgs {
    pub file: String,
    pub files: Vec<FilePart>,
    /// True: the skill's name is protected from this version on. False keeps what the name has.
    pub protected: bool,
    /// The pack that ships this file. Kept as the origin only when the act is that pack's own.
    pub shipped_by: Option<Name>,
}

/// `skills.fork`: a new version made from `parent` under a name and a version of its own. `file`: the changed
/// `SKILL.md`; `None` copies the parent's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForkArgs {
    pub parent: Id,
    pub name: String,
    pub version: String,
    pub file: Option<String>,
    /// The files beside the fork's `SKILL.md`, in place of the parent's whole tree: an empty list is a tree with
    /// no file. `None` inherits the parent's. (Added at the end: a form that ends at `file` reads as `None`.)
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "tail"
    )]
    pub files: Option<Vec<FilePart>>,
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
}

/// The input of `admit`, `reject`, `revert`, `archive`, `restore` and `mark_stale`: one version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VersionArgs {
    pub skill: Id,
}

/// What a move of the life answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub skill: Id,
    pub state: SkillState,
    /// The other version of the name whose state this move changed (replaced by an admit, back in use by a revert).
    pub other: Option<Id>,
}

/// The port `skills.rank`, operation `skills.rank.score`: the request a filler's entry is handed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankRequest {
    pub task_type: Option<Name>,
    /// The versions found, in the order of the core's search; at most [`RANK_CANDIDATES_AT_MOST`].
    pub found: Vec<RankCandidate>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankCandidate {
    pub skill: Id,
    pub name: String,
    pub hash: String,
}

/// What a filler answers: a score for each version it knows. The higher score comes first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankAnswer {
    pub scores: Vec<RankScore>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankScore {
    pub skill: Id,
    pub score: i64,
}

/// The most versions one call of `skills.rank.score` is handed, and the most `find` and `list` answer.
pub const RANK_CANDIDATES_AT_MOST: usize = 256;

/// The stored form of a `skills.state` row: ids, a state and moments, no word of the skill.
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
