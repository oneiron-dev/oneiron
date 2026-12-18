//! What a maker said about a room. This row confers no right to read or join it.

use crate::room::RoomRoster;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};

pub const TABLE_DESCRIPTION: Name = Name::new("scope.room_description");

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Direct,
    Agent,
    Group,
    Channel,
    Mirror,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Description {
    pub kind: Kind,
    pub title: Option<String>,
}

impl Serialize for Description {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        // Postcard needs the option byte even when the JSON field is absent.
        let title = !s.is_human_readable() || self.title.is_some();
        let mut fields = s.serialize_struct("Description", 1 + usize::from(title))?;
        fields.serialize_field("kind", &self.kind)?;
        if title {
            fields.serialize_field("title", &self.title)?;
        }
        fields.end()
    }
}

pub fn read(view: &dyn View, room: Id) -> Option<Description> {
    view.get(&RowKey::by_id(TABLE_DESCRIPTION, room))?.read()
}

/// The projection in the same direct batch as the making, on a machine with no root.
pub fn put(roster: &RoomRoster, description: &Description) -> Batch {
    let key = RowKey::by_id(TABLE_DESCRIPTION, roster.room());
    Batch::new()
        .expect(key.clone(), Expected::Absent)
        .put(Draft::of(
            key,
            TABLE_DESCRIPTION,
            *roster.place(),
            description,
        ))
}
