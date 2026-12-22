//! The served floor, run 1's short mend, piece 3: a holders list Replica writes from another row (beside a conflict
//! copy) keeps the readers of its sources, and the holding digest takes a list's readers in.

use crate::behind::holding_digest;
use crate::tests::{NOTE, id, note_key, row_by, world};
use crate::unit::{CarriedRow, Unit};
use crate::MergeRule;
use core_memory::holders_key;
use core_rows::memory::{Holder, Holders, KIND_HOLDERS};
use core_rows::readers::Readers;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Change, Row, Stamp, Want};

fn list(readers: Option<Readers>) -> Row {
    let body = Holders { named: vec![Holder::Person(id("member-a"))] };
    Row::new(KIND_HOLDERS, world("w1"), Stamp { who: id("a"), when: Moment(10), basis: id("act"), machine: id("a") }, postcard::to_allocvec(&body).unwrap()).with_readers(readers)
}
