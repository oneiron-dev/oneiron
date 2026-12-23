//! The plan verbs' wire forms; the job verbs' are in `job` and the copy verbs' in `copy`. There
//! are no fields for credentials, copies or access grants.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

pub const INPUT: Name = Name::new("library.form.put");
pub const QUERY: Name = Name::new("library.form.query");
pub const SAVED: Name = Name::new("library.form.saved");
pub const LIST: Name = Name::new("library.form.list");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hub {
    Public,
    Gated,
    Gone,
    NoWeights,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Build {
    pub repo: String,
    pub revision: String,
    pub format: String,
    pub size_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// A stable model choice, never a row key or a machine's copy id.
    pub choice_id: Option<String>,
    pub hub: Hub,
    pub original: Build,
    pub smaller: Option<Build>,
    pub alternative: Option<String>,
    pub classification: String,
    pub evidence: String,
    pub rationale: String,
    pub held_description: Option<String>,
    pub owner_take: Option<String>,
    pub protected: bool,
    pub proposed: bool,
    pub proposal_rank: Option<u32>,
    pub destination: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Put {
    /// None creates the first revision only.
    pub expected: Option<Id>,
    pub source: String,
    pub floor_bytes: u64,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PutResult {
    pub digest: Id,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Read {
    pub revision: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlanRevision {
    pub digest: Id,
    pub author: Id,
    pub at: u64,
    pub source: String,
    pub floor_bytes: u64,
    /// In file order, not proposal order.
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct List {
    pub plan: Option<PlanRevision>,
    pub budget_bytes: Option<u64>,
    pub budget: String,
    pub proposal_order: Vec<String>,
    pub proposed_bytes: u64,
    pub wanted_bytes: u64,
    pub held_bytes: u64,
}

pub fn forms(w: &mut impl FormWalker) {
    w.form::<Put>(INPUT);
    w.form::<PutResult>(SAVED);
    w.form::<Read>(QUERY);
    w.form::<List>(LIST);
    crate::job::forms(w);
    crate::copy::walk(w);
}
