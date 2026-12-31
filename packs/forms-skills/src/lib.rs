//! The forms of `skills.get` (one version of a skill, its text and its files), of the port `skills.rank`, and of a
//! load: the record that a run was shown a version. Every other crate that sends or reads one names this crate:
//! `pack-skills` is the publisher, and no other crate spells a type of it. Postcard, the fields and the cases in the
//! order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-skills` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To name a
//! kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use serde::de::{SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;
use std::marker::PhantomData;

/// The kinds of row `skills` keeps.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One version of a skill: an Entity of Memory with a text document, the whole `SKILL.md`.
    pub const SKILL: Name = Name::new("skills.skill");
    /// Where one version stands: one row, keyed `<the version's stored id>/state`. Ids, a state and moments.
    pub const STATE: Name = Name::new("skills.state");
    /// A run was shown a version: a Record of Memory, written from the version. The kind another pack hears. One
    /// for the first load of a run and version, one more when the whole body is loaded after the index line.
    pub const LOAD: Name = Name::new("skills.load");
    /// The row a load is looked up by: one per run and version, keyed
    /// `<the version's stored id>/load/<the run's stored id>`, written from the version.
    pub const LOAD_ROW: Name = Name::new("skills.load_row");
    /// A file of a version beside `SKILL.md`: one row, keyed `<the version's stored id>/file/<path>`, with its bytes.
    pub const FILE: Name = Name::new("skills.file");
}

/// Where one version stands (which state follows which is the pack's own rule).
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

/// `skills.get`: one version by its id; `text`: the whole version, its `SKILL.md` and the files beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub skill: Id,
    pub text: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Got {
    pub seen: SkillSeen,
    pub text: Option<String>,
    /// With the text, the files beside `SKILL.md` in path order: together they make `seen.hash`.
    #[serde(default, deserialize_with = "tail")]
    pub files: Vec<FilePart>,
    /// Why this skill exists, including intent inherited from the version in use at save time.
    #[serde(default, deserialize_with = "tail")]
    pub intent: Option<String>,
    #[serde(default, deserialize_with = "tail")]
    pub goal_key: Option<RowKey>,
    #[serde(default, deserialize_with = "tail")]
    pub goal_revision: Option<Id>,
    /// The version in use under this name when this version was saved, not a fork parent.
    #[serde(default, deserialize_with = "tail")]
    pub continues: Option<Id>,
    /// The other parent of a two-parent fork.
    #[serde(default, deserialize_with = "tail")]
    pub also: Option<Id>,
    /// The replacement named when this version was archived.
    #[serde(default, deserialize_with = "tail")]
    pub replaced_by: Option<String>,
}

/// Keep both earlier forms byte-for-byte when there is no metadata. A positional tail may
/// end early, but never have a gap: even an empty `files` precedes the metadata.
impl Serialize for Got {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let provenance = self.also.is_some() || self.replaced_by.is_some();
        let metadata = provenance
            || self.intent.is_some()
            || self.goal_key.is_some()
            || self.goal_revision.is_some()
            || self.continues.is_some();
        let files = metadata || !self.files.is_empty();
        let fields =
            2 + usize::from(files) + 4 * usize::from(metadata) + 2 * usize::from(provenance);
        let mut form = to.serialize_struct("Got", fields)?;
        form.serialize_field("seen", &self.seen)?;
        form.serialize_field("text", &self.text)?;
        if files {
            form.serialize_field("files", &self.files)?;
        }
        if metadata {
            form.serialize_field("intent", &self.intent)?;
            form.serialize_field("goal_key", &self.goal_key)?;
            form.serialize_field("goal_revision", &self.goal_revision)?;
            form.serialize_field("continues", &self.continues)?;
        }
        if provenance {
            form.serialize_field("also", &self.also)?;
            form.serialize_field("replaced_by", &self.replaced_by)?;
        }
        form.end()
    }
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

/// A file of a skill beside `SKILL.md`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    /// A plain relative path inside the skill's folder (`run.js`, `site.json`).
    pub path: String,
    pub bytes: Vec<u8>,
}

/// The port `skills.rank`, operation `skills.rank.score`: the request a filler's entry is handed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankRequest {
    pub task_type: Option<Name>,
    /// The versions found, in the order of the core's search; at most the pack's `RANK_CANDIDATES_AT_MOST`.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankScore {
    pub skill: Id,
    pub score: i64,
}

/// Reads a field added at the end of a published form. Postcard applies no `serde(default)` at the end of its
/// input: a form that ends before the field reads as the field's default. Any byte there must read as the whole
/// field, so a cut or malformed tree is refused and never taken for one left out.
pub fn tail<'de, D, T>(from: D) -> Result<T, D::Error>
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
