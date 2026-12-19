use crate::filing::Filing;
use crate::rows;
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer};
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

/// Inspect the filing at the call's place, even if the policy has changed since it was filed.
pub fn read(cx: &ActContext, view: &dyn View, lookup: Lookup) -> Result<Answer, Refusal> {
    let current = rows::current(view, cx.place, lookup.request).ok_or_else(|| {
        Refusal::new(
            Name::new("release.missing"),
            "No filing is visible here; review the request and place.",
        )
    })?;
    let stamp = current.record_row.stamp;
    let inspection = Inspection {
        filing: current.detail.filing,
        required: current.detail.required,
        revision: current.head.revision,
        filed_by: stamp.who,
        filed_at: stamp.when,
        ready_by: current.head.ready_by,
    };
    Ok(Answer {
        output: postcard::to_allocvec(&inspection).expect("an inspection is plain data"),
        ..Answer::default()
    })
}
