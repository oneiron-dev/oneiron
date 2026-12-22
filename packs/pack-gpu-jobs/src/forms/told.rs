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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{
        Limits, NETWORK_NONE, OrderClass, OrderRow, OrderSeen, OrderState, OrderStateRow,
        OrderStatusSeen, ReportState, Request, StatusPhase, Wait, Wishes,
    };
    use crate::words;
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::rows::form;
    use serde::de::DeserializeOwned;
    use std::collections::BTreeMap;
    use std::fmt::Debug;

    /// A row as every build before the mark wrote it, stored and in an answer.
    #[derive(Serialize)]
    struct Before {
        phase: AttemptPhase,
        key: Id,
        machine: Id,
        try_number: u32,
        cutoff_at: Option<Moment>,
        started_at: Moment,
        end: Option<End>,
        unconfirmed_since: Option<Moment>,
        launch_not_asked: bool,
        lookup_erred_since: Option<Moment>,
        output_owed_since: Option<Moment>,
    }

    impl Before {
        fn of(row: AttemptRow) -> Before {
            Before {
                phase: row.phase,
                key: row.key,
                machine: row.machine,
                try_number: row.try_number,
                cutoff_at: row.cutoff_at,
                started_at: row.started_at,
                end: row.end,
                unconfirmed_since: row.unconfirmed_since,
                launch_not_asked: row.launch_not_asked,
                lookup_erred_since: row.lookup_erred_since,
                output_owed_since: row.output_owed_since,
            }
        }
    }

    fn id(name: &str) -> Id {
        Id::of(Purpose::new("gpu.test_told"), &[name.as_bytes()])
    }

    fn declined(scope_not_known: bool) -> AttemptRow {
        AttemptRow {
            phase: AttemptPhase::Ended,
            key: id("key"),
            machine: id("machine"),
            try_number: 2,
            cutoff_at: Some(Moment(9)),
            started_at: Moment(5),
            end: Some(End {
                cause: words::DISK_SHORT,
                occupied_ms: 0,
                exit: None,
                checkpoint: None,
            }),
            unconfirmed_since: None,
            launch_not_asked: true,
            lookup_erred_since: Some(Moment(6)),
            output_owed_since: Some(Moment(7)),
            scope_not_known,
        }
    }

    #[test]
    fn a_row_from_before_the_mark_stays_as_it_is_stored() {
        let (plain, marked) = (declined(false), declined(true));
        let before = form::encode(&Before::of(plain.clone())).unwrap();
        assert_eq!(form::decode::<AttemptRow>(&before).unwrap(), plain);
        assert_eq!(form::encode(&plain).unwrap(), before);
        let stored = form::encode(&marked).unwrap();
        assert_eq!(form::decode::<AttemptRow>(&stored).unwrap(), marked);
    }

    /// The answer around a marked row is, byte for byte, the one around the same row without its mark. It tells the
    /// attempt as it did before, and what stands after the attempt reads as it was written.
    fn tells_no_mark<T>(around: impl Fn(AttemptRow) -> T)
    where
        T: Serialize + DeserializeOwned + PartialEq + Debug,
    {
        let [plain, marked] = [false, true].map(|mark| around(declined(mark)));
        let told = postcard::to_allocvec(&marked).unwrap();
        assert_eq!(told, postcard::to_allocvec(&plain).unwrap());
        assert_eq!(postcard::from_bytes::<T>(&told).unwrap(), plain);
        let before = postcard::to_allocvec(&Before::of(declined(false))).unwrap();
        assert!(told.windows(before.len()).any(|part| part == before));
    }

    #[test]
    fn no_answer_tells_the_mark() {
        tells_no_mark(|row| OrderStatusSeen {
            order: id("order"),
            phase: StatusPhase::Ended,
            machine: None,
            observed: Moment(11),
            latest: Some(row),
            blocker: None,
            reason: None,
            remaining_ms: Some(12),
            reservation: None,
            maximum: None,
            result: None,
            delivery: None,
            report: ReportState::Unread(id("report")),
        });
        tells_no_mark(|row| OrderSeen {
            order: id("order"),
            row: OrderRow {
                workload: id("workload"),
                request: Request::default(),
                cutoff_ms: None,
                limits: Limits::default(),
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Open,
                retry_on: Vec::new(),
                rent_from: None,
                after: None,
                output_to: None,
                network: NETWORK_NONE,
                placed_at: Moment(1),
            },
            state: OrderStateRow {
                state: OrderState::Placed { n: 2 },
                tries_by_cause: BTreeMap::new(),
                retry_not_before: None,
            },
            cancelled: None,
            placements: Vec::new(),
            attempts: vec![(1, row.clone()), (2, row)],
            outputs: Vec::new(),
        });
    }
}
