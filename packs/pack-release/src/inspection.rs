use crate::filing::Filing;
use core_pack_api::base::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lookup {
    pub request: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inspection {
    pub filing: Filing,
    pub required: Vec<String>,
    pub revision: Id,
    pub filed_by: Id,
    pub filed_at: Moment,
    pub ready_by: Option<Id>,
}
