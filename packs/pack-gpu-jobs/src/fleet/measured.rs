//! What a machine measures of the attempts it runs: the maxima its sampler hands over with the machine's report, kept
//! in the machine's own row until its serving pass joins them beside each attempt. A measure nobody could read is
//! none, never zero. Nothing here reads or writes the end of an attempt.

use super::super::body::{Call, numbered, parted, refuse};
use super::snapshot::{Load, Probe, Sample, Stamp};
use crate::forms::{OpenRow, PlacementRow};
use crate::{fit, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::collections::BTreeMap;
use std::num::NonZeroU32;

/// What its machine measured of an attempt (`<order>/<n>`). That machine's serving pass alone writes it.
pub const MEASURED: Name = Name::new("gpu.attempt_peak");
/// What a machine sampled of its attempts, by machine. The machine's own report alone writes it.
pub const SAMPLED: Name = Name::new("gpu.sampled_peak");
/// Vault or machine Int, normal: how far apart a machine's sampler looks at each attempt. A sample stands for one
/// period of the attempt's time.
pub const SAMPLE_PERIOD_MS: Name = Name::new("gpu.sample.period_ms");
pub const SAMPLE_PERIOD: i64 = 5_000;

/// The highest of each measure over some samples. `None`: the machine could not read it, which is never a zero; a
/// use of nothing that was read is `Some(0)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peaks {
    pub ram_mib: Option<u64>,
    pub vram_mib: Option<u64>,
    pub power_mw: Option<u64>,
    pub temperature_c: Option<u64>,
}

impl Peaks {
    /// The higher of each. What one side could not read is what the other read: `None` is under every measure.
    pub fn or_higher(self, other: Peaks) -> Peaks {
        Peaks {
            ram_mib: self.ram_mib.max(other.ram_mib),
            vram_mib: self.vram_mib.max(other.vram_mib),
            power_mw: self.power_mw.max(other.power_mw),
            temperature_c: self.temperature_c.max(other.temperature_c),
        }
    }
}

/// What a machine's sampler hands over of one attempt: the maxima of its samples since the report before.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sampled {
    /// The key the machine runs the attempt under, as in `Load::running`: no name of its submitter's.
    pub key: Id,
    pub peaks: Peaks,
    /// Never none: an attempt nobody looked at is not handed over.
    pub samples: NonZeroU32,
    pub first: Moment,
    pub last: Moment,
}

/// The input of `gpu.machine.report`: the sample as it always was and, at the end and left out of the bytes when
/// absent, what the sampler measured of each attempt.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reported {
    pub stamp: Stamp,
    pub load: Load,
    pub probes: Vec<Probe>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "sampled_at_the_end"
    )]
    pub sampled: Option<Vec<Sampled>>,
}

impl Reported {
    pub fn new(sample: Sample, sampled: Vec<Sampled>) -> Reported {
        let Sample {
            stamp,
            load,
            probes,
        } = sample;
        Reported {
            stamp,
            load,
            probes,
            sampled: (!sampled.is_empty()).then_some(sampled),
        }
    }

    pub(super) fn parts(self) -> (Sample, Vec<Sampled>) {
        let sample = Sample {
            stamp: self.stamp,
            load: self.load,
            probes: self.probes,
        };
        (sample, self.sampled.unwrap_or_default())
    }
}

/// Bytes that end with the sample hold none. Any others must hold some and read whole: a part that does not is
/// refused, never taken for a machine that measured nothing.
fn sampled_at_the_end<'de, D: Deserializer<'de>>(
    from: D,
) -> Result<Option<Vec<Sampled>>, D::Error> {
    if from.is_human_readable() {
        return Option::deserialize(from);
    }
    let rest = crate::forms::remaining_bytes(from)?;
    if rest.is_empty() {
        return Ok(None);
    }
    match postcard::take_from_bytes(&rest) {
        Ok((Some(sampled), [])) => Ok(Some(sampled)),
        _ => Err(D::Error::custom("what follows the sample does not read")),
    }
}

/// A `gpu.attempt_peak` row: all that was sampled of one attempt so far. It only ever grows, and it says how much of
/// the attempt's time it speaks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measured {
    pub peaks: Peaks,
    pub samples: NonZeroU32,
    pub first: Moment,
    pub last: Moment,
    /// The longest sample period in force while it was measured: what was shorter may have been missed.
    pub period_ms: u64,
    /// The time its samples stand for.
    pub covered_ms: u64,
}

impl Measured {
    /// Each sample stands for one period, and all of them for no more than their stretch.
    fn of(sampled: &Sampled, period_ms: u64) -> Measured {
        let mut seen = Measured {
            peaks: sampled.peaks,
            samples: sampled.samples,
            first: sampled.first,
            last: sampled.last,
            period_ms,
            covered_ms: 0,
        };
        let samples = u64::from(sampled.samples.get());
        seen.covered_ms = samples.saturating_mul(period_ms).min(seen.stretch_ms());
        seen
    }

    /// The longest its samples can stand for: from the first to the last, and one period more.
    fn stretch_ms(&self) -> u64 {
        let between = self.last.0.saturating_sub(self.first.0);
        between.saturating_add(self.period_ms)
    }

    /// This measurement and another stretch of the same attempt. A stretch that is told twice adds no time beyond
    /// the whole.
    fn and(self, more: Measured) -> Measured {
        let whole = self.or_fuller(more);
        let covered_ms = self.covered_ms.saturating_add(more.covered_ms);
        Measured {
            samples: self.samples.saturating_add(more.samples.get()),
            covered_ms: covered_ms.min(whole.stretch_ms()),
            ..whole
        }
    }

    /// Two states of the one growing measurement: the fuller of each part. The same state twice adds nothing.
    fn or_fuller(self, other: Measured) -> Measured {
        Measured {
            peaks: self.peaks.or_higher(other.peaks),
            samples: self.samples.max(other.samples),
            first: self.first.min(other.first),
            last: self.last.max(other.last),
            period_ms: self.period_ms.max(other.period_ms),
            covered_ms: self.covered_ms.max(other.covered_ms),
        }
    }
}

/// The part of a run's `occupied_ms` its samples stand for: none of it when nothing was sampled, and `None` for a run
/// that took no time.
pub(super) fn covered(measured: Option<Measured>, occupied_ms: u64) -> Option<u16> {
    let covered = measured.map_or(0, |seen| seen.covered_ms.min(occupied_ms));
    let permille = (u128::from(covered) * 1_000).checked_div(u128::from(occupied_ms))?;
    u16::try_from(permille).ok()
}

/// What `machine` says it sampled, from the row its own reports write.
fn sampled_by(c: &Call, machine: Id) -> BTreeMap<Id, Measured> {
    let row = c.view.get(&RowKey::by_id(SAMPLED, machine));
    row.filter(|row| row.stamp.who == machine)
        .and_then(|row| row.read_in_form::<Vec<(Id, Measured)>>().ok())
        .unwrap_or_default()
        .into_iter()
        .collect()
}

/// Adds the stretches of one report to the machine's own row. An attempt is known by the key the machine reports as
/// running, now or in the report before (`before`); any other key is left out. It stays in the row while it runs and
/// one offer window longer, which is never under two serving passes: the pass that joins it has come by then.
pub(super) fn pend(
    c: &Call,
    batch: Batch,
    sample: &Sample,
    before: Option<&Sample>,
    sampled: &[Sampled],
) -> Result<Batch, Refusal> {
    let Stamp { machine, at, .. } = sample.stamp;
    if sampled.iter().any(|s| s.first > s.last || s.last > at) {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "a sampled stretch runs backwards or past its report",
        ));
    }
    let runs = |sample: &Sample, key: &Id| sample.load.running.iter().any(|(run, _)| run == key);
    let held = sampled_by(c, machine);
    let mut row = held.clone();
    row.retain(|key, seen| runs(sample, key) || !fit::window_passed(seen.last, at, c.window_ms()));
    let period_ms = c.setting_int(&SAMPLE_PERIOD_MS, SAMPLE_PERIOD);
    for one in sampled {
        let known = runs(sample, &one.key) || before.is_some_and(|before| runs(before, &one.key));
        if known || held.contains_key(&one.key) {
            let stretch = Measured::of(one, period_ms);
            row.entry(one.key)
                .and_modify(|seen| *seen = seen.and(stretch))
                .or_insert(stretch);
        }
    }
    if row == held {
        return Ok(batch);
    }
    let row: Vec<(Id, Measured)> = row.into_iter().collect();
    Ok(c.put_as_read(batch, c.draft(RowKey::by_id(SAMPLED, machine), &row)?))
}

/// The attempts placed on `machine`: those of the open orders, or all of them when `keys` names one whose order has
/// closed.
fn placed_on(c: &Call, machine: Id, keys: &BTreeMap<Id, Measured>) -> Vec<(Id, u16, Id)> {
    let mine = |order: Id, n: u16, row: PlacementRow| {
        (row.machine == machine).then_some((order, n, row.key))
    };
    let open = c.rows::<OpenRow>(&kinds::OPEN, &[]);
    let open = open.iter().filter_map(|(key, _)| Some(parted(key)?.0));
    let runs: Vec<_> = open
        .flat_map(|order| {
            let placed = c.placements(order).into_iter();
            placed.filter_map(move |(n, row)| mine(order, n, row))
        })
        .collect();
    if keys
        .keys()
        .all(|key| runs.iter().any(|(_, _, run)| run == key))
    {
        return runs;
    }
    let all = c.rows::<PlacementRow>(&kinds::PLACEMENT, &[]).into_iter();
    all.filter_map(|(key, row)| {
        let (order, n) = parted(&key)?;
        mine(order, u16::from_be_bytes(n.try_into().ok()?), row)
    })
    .collect()
}

/// The serving pass of `machine` puts what that machine sampled beside the attempts it ran, where each order lies.
/// It reads the end of none and writes none: `AttemptRow::end` stays the serving side's word alone.
pub(crate) fn join_sampled(c: &Call, mut batch: Batch, machine: Id) -> Result<Batch, Refusal> {
    let sampled = sampled_by(c, machine);
    if sampled.is_empty() {
        return Ok(batch);
    }
    for (order, n, run) in placed_on(c, machine, &sampled) {
        let Some(now) = sampled.get(&run) else {
            continue;
        };
        let key = numbered(MEASURED, order, n);
        let beside = RowKey::by_id(kinds::ORDER, order);
        let before = c.row::<Measured>(&key);
        let joined = before.map_or(*now, |before| before.or_fuller(*now));
        // An order that is gone keeps no measurement, and must not make the machine's whole pass stale.
        if before != Some(joined) && c.view.get(&beside).is_some() {
            let draft = c.draft_beside(&beside, key, &joined)?;
            batch = c.put_as_read(batch.expect(beside, Expected::Present), draft);
        }
    }
    Ok(batch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    prop_compose! {
        fn measured()(
            peaks in prop::array::uniform4(prop::option::of(0..100u64)),
            samples in 1..1_000u32, first in 0..1_000u64, stretch in 0..1_000u64,
            period_ms in 0..50u64,
        ) -> Measured {
            let [ram_mib, vram_mib, power_mw, temperature_c] = peaks;
            let sampled = Sampled {
                key: Id::of(Purpose::new("gpu.test_measured"), &[]),
                peaks: Peaks { ram_mib, vram_mib, power_mw, temperature_c },
                samples: NonZeroU32::new(samples).unwrap(),
                first: Moment(first),
                last: Moment(first + stretch),
            };
            Measured::of(&sampled, period_ms)
        }
    }

    proptest! {
        /// A peak never falls, a measure nobody read stays unread, and a state joined twice or out of turn is the
        /// state joined once: a pass that comes again, or a copy that comes late, changes nothing.
        #[test]
        fn a_measurement_only_grows(a in measured(), b in measured(), c in measured()) {
            prop_assert_eq!(a.or_fuller(a), a);
            prop_assert_eq!(a.or_fuller(b), b.or_fuller(a));
            prop_assert_eq!(a.or_fuller(b).or_fuller(c), a.or_fuller(b.or_fuller(c)));
            prop_assert_eq!(a.and(b), b.and(a));
            let sum = a.and(b);
            prop_assert_eq!(sum.or_fuller(a), sum, "an earlier state adds nothing to a later one");
            let ram = |one: Measured| one.peaks.ram_mib;
            prop_assert_eq!(ram(sum).is_none(), ram(a).is_none() && ram(b).is_none());
            prop_assert!(ram(sum) >= ram(a) && ram(sum) >= ram(b));
        }

        /// The samples stand for no more than the stretch they lie in and one period, however the stretches overlap
        /// and in whatever order they come, and for no more than the run.
        #[test]
        fn coverage_is_never_overstated(
            seen in measured(), more in measured(), occupied_ms in 0..2_000u64,
        ) {
            for state in [seen, seen.and(more), seen.and(more).and(seen), seen.or_fuller(more)] {
                prop_assert!(state.covered_ms <= state.stretch_ms());
            }
            let permille = covered(Some(seen), occupied_ms);
            prop_assert_eq!(permille.is_none(), occupied_ms == 0);
            prop_assert!(permille.is_none_or(|part| part <= 1_000));
            prop_assert!(covered(None, occupied_ms).is_none_or(|part| part == 0));
        }
    }
}
