use crate::filing::{Filing, ResultKind};
use core_pack_api::base::Id;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub request: Id,
    pub revision: Id,
}

/// Coverage is about this manifest at this place, not whether its required parts are present.
pub fn covered(place: Place, filing: &Filing) -> bool {
    filing.verdict.result == ResultKind::Clean
        && filing
            .manifest
            .digest_at(place)
            .is_some_and(|digest| digest == filing.verdict.manifest)
}
