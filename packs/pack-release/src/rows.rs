use crate::filing::Filing;
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View, row_positional};
use serde::{Deserialize, Serialize};

pub const HEAD: Name = Name::new("release.head");
pub const RECORD: Name = Name::new("release.record");
pub const DETAIL: Name = Name::new("release.detail");

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Head {
    pub revision: Id,
    pub ready_by: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detail {
    pub filing: Filing,
    pub required: Vec<String>,
}

/// Postcard is positional: each row goes through `row_positional`, as core-rows asks of a row held
/// in a positional form, so that an absent `readers` still reads back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Current {
    pub head: Head,
    #[serde(with = "row_positional")]
    pub head_row: Row,
    #[serde(with = "row_positional")]
    pub record_row: Row,
    pub detail: Detail,
    #[serde(with = "row_positional")]
    pub detail_row: Row,
}

pub fn head_key(place: Place, request: Id) -> RowKey {
    let key = postcard::to_allocvec(&(place, request)).expect("a place and id encode");
    RowKey::new(HEAD, key)
}

pub fn detail_key(revision: Id) -> RowKey {
    let mut key = revision.to_stored().to_vec();
    key.extend_from_slice(b"/form");
    RowKey::new(DETAIL, key)
}

fn shown(view: &dyn View, key: RowKey, kind: Name, place: Place) -> Option<Row> {
    view.get(&key)
        .filter(|r| r.kind == kind && r.place == place)
}

/// The Gate has already narrowed the view. Follow only the revision its head names. The typed
/// values are the head and the detail; Memory's record must stand, shown, of its kind and place.
pub fn current(view: &dyn View, place: Place, request: Id) -> Option<Current> {
    let head_row = shown(view, head_key(place, request), HEAD, place)?;
    let head: Head = head_row.read_in_form().ok()?;
    let record_row = shown(view, record_key(RecordId(head.revision)), RECORD, place)?;
    let detail_row = shown(view, detail_key(head.revision), DETAIL, place)?;
    let detail: Detail = detail_row.read_in_form().ok()?;
    if detail.filing.manifest.request != request {
        return None;
    }
    Some(Current {
        head,
        head_row,
        record_row,
        detail,
        detail_row,
    })
}
