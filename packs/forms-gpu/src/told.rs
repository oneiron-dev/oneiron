//! An attempt as the answers tell it.
//!
//! A stored row names its fields, so it may leave one out. An answer is positional: what is left out of the middle of
//! one is read from the bytes that follow. The mark of the stored row alone, `scope_not_known`, is therefore in no
//! answer, and an answer tells an attempt in the bytes it always had.

use super::{AttemptPhase, AttemptRow, End};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize, Serializer};

/// What an answer tells of an [`AttemptRow`], in its order. A field that the row gains does not build before it is
/// here, told or skipped.
#[derive(Serialize, Deserialize)]
#[serde(remote = "AttemptRow")]
struct Told {
    phase: AttemptPhase,
    key: Id,
    machine: Id,
    try_number: u32,
    cutoff_at: Option<Moment>,
    started_at: Moment,
    end: Option<End>,
    unconfirmed_since: Option<Moment>,
    #[serde(default)]
    launch_not_asked: bool,
    #[serde(default)]
    lookup_erred_since: Option<Moment>,
    #[serde(default)]
    output_owed_since: Option<Moment>,
    #[serde(skip)]
    scope_not_known: bool,
}

struct Write<'a>(&'a AttemptRow);

impl Serialize for Write<'_> {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        Told::serialize(self.0, to)
    }
}

#[derive(Deserialize)]
#[serde(transparent)]
struct Read(#[serde(with = "Told")] AttemptRow);

/// Attempts, each with its number.
pub mod list {
    use super::{AttemptRow, Read, Write};
    use serde::{Deserialize, Deserializer, Serializer};

    type Attempts = Vec<(u16, AttemptRow)>;

    pub fn serialize<S: Serializer>(rows: &[(u16, AttemptRow)], to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq(rows.iter().map(|(n, row)| (n, Write(row))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Attempts, D::Error> {
        let told = Vec::<(u16, Read)>::deserialize(from)?;
        Ok(told.into_iter().map(|(n, Read(row))| (n, row)).collect())
    }
}

/// The last attempt, when there is one.
pub mod latest {
    use super::{AttemptRow, Read, Write};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(row: &Option<AttemptRow>, to: S) -> Result<S::Ok, S::Error> {
        row.as_ref().map(Write).serialize(to)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<AttemptRow>, D::Error> {
        Ok(Option::<Read>::deserialize(from)?.map(|Read(row)| row))
    }
}
