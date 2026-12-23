//! The forms of `skills` this pack reads a version with, spelt again from that pack's published names, the fields in
//! their order.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The file every version of a skill has beside those `skills.get` lists.
pub const SKILL_FILE: &str = "SKILL.md";

/// `skills.get`: one version by its id; `text`: with its `SKILL.md` and the files beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetArgs {
    pub skill: Id,
    pub text: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Got {
    pub seen: SkillSeen,
    pub text: Option<String>,
    /// The files beside `SKILL.md` in the byte order of their paths. Left out of the bytes when there is none.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "super::run_details::read_tail"
    )]
    pub files: Vec<FilePart>,
}

/// A file of a skill beside `SKILL.md`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePart {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// One version as a read gives it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSeen {
    pub skill: Id,
    pub name: String,
    pub version: String,
    pub description: String,
    /// The content hash of its whole tree, 64 hex digits.
    pub hash: String,
    pub parent: Option<Id>,
    pub role: Role,
    pub needs: Needs,
    pub origin: Origin,
    pub protected: bool,
    pub state: SkillState,
    pub writer: Id,
    pub written: Moment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    Knowledge,
    Workflow,
    Callable,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Needs {
    pub bins: Vec<String>,
    pub env: Vec<String>,
    pub mcp: Vec<String>,
    pub allowed_tools: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    Written,
    FromTalk,
    FromHub { hub_ref: String },
    Shipped { pack: Name },
}

/// Where a version stands. Only one in use is called or newly loaded there, and only one in use starts a run here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SkillState {
    Candidate,
    InUse,
    Replaced,
    Archived,
    Rejected,
    Stale,
}
