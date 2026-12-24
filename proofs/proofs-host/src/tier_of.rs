//! Objective 52's stand-ins, for the core's asker of its port `store.tier_of` (`Vault::ask_tier_of`): a mover that
//! records what the core told it and moves nothing ([`Recorder`]), and a thing of a page as the Store would hand it
//! ([`stand_in`]).

use core_gate::tier_of::Mover;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use core_pack_api::tier_of::{Pair, Thing};

/// One day, in milliseconds.
pub const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// A stand-in mover: each thing the core told it of, with its pairs, in the order told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recorder {
    pub told: Vec<(RowKey, Vec<Pair>)>,
}

impl Mover for Recorder {
    fn told(&mut self, thing: &RowKey, pairs: &[Pair]) {
        self.told.push((thing.clone(), pairs.to_vec()));
    }
}

/// A stand-in thing: the row `name` of the table of its kind `kind`, of `bytes`, made a year ago and unused for
/// `unused_days`, at `place`, kept at `kept`; the body of a row (no file), not made from rows.
pub fn stand_in(
    kind: &str,
    name: &str,
    bytes: u64,
    unused_days: u64,
    kept: Vec<Pair>,
    place: Place,
) -> Thing {
    let kind = Name::parse(kind).expect("a stand-in's kind is a name");
    Thing {
        key: RowKey::new(kind.clone(), name.as_bytes().to_vec()),
        kind,
        bytes,
        age_ms: 365 * DAY_MS,
        unused_ms: unused_days * DAY_MS,
        place,
        kept,
        file: false,
        made_from_rows: false,
    }
}
