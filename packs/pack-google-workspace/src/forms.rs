//! The forms of the port `tools.module`, spelled again from the published names of the pack `tools`: this crate
//! cannot name that crate. Postcard-encoded serde values, fields in the order written, an enum's variants numbered
//! from 0. A JSON value travels as its JSON text in a `String`.
// NAMES[tool-connectors]: every type in this file is the offerer's form; a change of its page is a change here.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The request of `tools.module.describe`: `None` at a first listing, the pinned revision when listed again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleDescribe {
    pub pinned_revision: Option<String>,
}

/// The answer of `tools.module.describe`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleDescribed {
    /// The module's own version of its listing, 1 to 64 bytes.
    pub revision: String,
    pub tools: Vec<ModuleTool>,
}

/// One tool as the module lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleTool {
    /// 1 to 128 bytes, unique in the listing.
    pub name: String,
    pub description: String,
    /// The JSON text of a JSON Schema object.
    pub input_schema: String,
    pub output_schema: Option<String>,
    pub class: ToolClass,
    pub data_ceiling: DataClass,
    /// The header names a planned request of the tool may carry. Never a header that carries a credential.
    pub header_parameters: Vec<String>,
    pub price_micros: Option<u64>,
    /// Every request the tool can plan, the read back's too: a plan outside them is refused by the offerer.
    pub requests: Vec<ModuleRequestShape>,
    /// `Some(true)`: a call reaches people outside the vault. `Some(false)`: the module states it does not.
    /// `None` is held as `Some(true)`.
    pub sends_outward: Option<bool>,
}

/// Where a call of a tool goes. A request fits a shape of the same host and method whose path is the request's own,
/// or whose path ends in `*` and stands above the request's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleRequestShape {
    pub host: String,
    pub method: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ToolClass {
    Read,
    Write,
    Destructive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum DataClass {
    Public,
    Personal,
    Secret,
    Header,
}

/// The request of `tools.module.plan`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulePlan {
    pub tool: String,
    /// The JSON text of one object.
    pub arguments: String,
    /// The act's id.
    pub repeat_safe_key: Id,
}

/// The answer of `tools.module.plan`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModulePlanned {
    pub requests: Vec<PlannedRequest>,
    /// What the call would do.
    pub preview: Option<String>,
}

/// One request as the module shapes it. No authorization header: the broker places the login.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlannedRequest {
    pub host: String,
    pub method: String,
    pub path: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// The request of `tools.module.read_back`: the answer of the read that followed a write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleReadBack {
    pub tool: String,
    pub arguments: String,
    pub status: u16,
    pub reply: Vec<u8>,
}

/// The answer of `tools.module.read_back`. `NotThere` only where the provider documents the answer as proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleReadBackAnswer {
    Taken,
    NotThere,
    CannotTell,
}
