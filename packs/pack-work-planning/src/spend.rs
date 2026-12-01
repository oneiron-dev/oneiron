// PORTED FROM crates/oneiron/src/agent_dispatch/spend_calibration.rs @ fc850abbb26
//! What one agent is expected to spend, learned from settled launches, and its price in dollars. A settled launch
//! folds one sample into its agent's calibration (an exponentially weighted mean, alpha 1/4, in wide integer
//! math); an agent with none is quoted at the labelled prior, never at zero. Dollars are separate from native
//! units: a quoted rate prices them, and with no quote the dollar figure is unknown, never zero. The moment is an
//! argument; reading and writing the calibration is the spine's. The wire enums come from
//! `crates/oneiron-verb-wire/src/agent_dispatch/spend_calibration.rs`.

use serde::{Deserialize, Serialize};

/// The expected spend of an agent with no settled launch: a prior, never a calibration (today's default
/// reservation of one model call, `DEFAULT_BUDGET_RESERVE_UNITS`).
pub const LAUNCH_COST_PRIOR_UNITS: u64 = 8_000;

/// Where an expected spend comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpendBasis {
    /// Learned from settled launches of this agent.
    Calibrated,
    /// [`LAUNCH_COST_PRIOR_UNITS`]: no settled launch yet.
    Prior,
}

/// Where an expected dollar figure comes from. Calibrated units do not make the dollars calibrated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DollarBasis {
    /// No price is quoted for this unit, model or route: unknown, never zero.
    UnknownPrice,
    /// Every unit priced at the model's highest catalogue rate: an upper bound.
    UpperBoundRate,
    /// A tree's sum of its nodes' priced figures.
    Sum,
    /// A node had no price, or the dollar sum overflowed.
    IncompleteOrOverflow,
}

impl DollarBasis {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UnknownPrice => "unknown_price",
            Self::UpperBoundRate => "upper_bound_rate",
            Self::Sum => "sum",
            Self::IncompleteOrOverflow => "incomplete_or_overflow",
        }
    }
}

/// What one agent's settled launches spent, in one unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpendCalibration {
    pub samples: u64,
    /// Saturating.
    pub total_units: u64,
    /// Exponentially weighted mean, alpha 1/4; the first sample sets it.
    pub ewma_units: u64,
    pub last_units: u64,
    /// The moment of the last sample, as the caller gave it.
    pub updated_at: u64,
}

/// One sample folded into `previous`: `(3 * mean + sample) / 4`, rounded, in wide integer math.
#[must_use]
pub fn fold_spend_sample(previous: Option<&SpendCalibration>, units: u64, at: u64) -> SpendCalibration {
    match previous {
        None => SpendCalibration { samples: 1, total_units: units, ewma_units: units, last_units: units, updated_at: at },
        Some(previous) => {
            let ewma = (u128::from(previous.ewma_units) * 3 + u128::from(units) + 2) / 4;
            SpendCalibration {
                samples: previous.samples.saturating_add(1),
                total_units: previous.total_units.saturating_add(units),
                ewma_units: u64::try_from(ewma).unwrap_or(u64::MAX),
                last_units: units,
                updated_at: at,
            }
        }
    }
}

/// A corrected sample and the samples after it folded again in their order, from the calibration that stood
/// before the corrected one: later samples are kept, only the changed ordinal and its suffix move. `suffix` is
/// `(units, at)` in sample order.
#[must_use]
pub fn refold_spend_suffix(before: Option<SpendCalibration>, suffix: &[(u64, u64)]) -> Option<SpendCalibration> {
    suffix.iter().fold(before, |previous, &(units, at)| Some(fold_spend_sample(previous.as_ref(), units, at)))
}

/// A USD rate: `usd_micros` millionths of a dollar per `per_units` native units. A zero `per_units` prices nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsdUnitPrice {
    pub usd_micros: u64,
    pub per_units: u64,
}

/// An expected spend and the evidence behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExpectedSpend {
    pub units: u64,
    /// The settled samples behind the figure (summed over a tree's nodes).
    pub samples: u64,
    pub basis: SpendBasis,
    /// Millionths of a US dollar, rounded up; `None` when unknown, never zero for an unknown price.
    pub expected_usd_micros: Option<u64>,
    pub dollar_basis: DollarBasis,
}

impl ExpectedSpend {
    /// The labelled prior: [`LAUNCH_COST_PRIOR_UNITS`], no samples.
    #[must_use]
    pub const fn prior() -> Self {
        Self {
            units: LAUNCH_COST_PRIOR_UNITS,
            samples: 0,
            basis: SpendBasis::Prior,
            expected_usd_micros: None,
            dollar_basis: DollarBasis::UnknownPrice,
        }
    }

    /// The calibrated mean of a row with at least one sample, else the prior.
    #[must_use]
    pub fn from_calibration(row: Option<&SpendCalibration>) -> Self {
        match row {
            Some(row) if row.samples > 0 => Self {
                units: row.ewma_units,
                samples: row.samples,
                basis: SpendBasis::Calibrated,
                expected_usd_micros: None,
                dollar_basis: DollarBasis::UnknownPrice,
            },
            _ => Self::prior(),
        }
    }

    /// These units priced at `rate`, rounded up. No rate, or a rate over zero units, leaves the dollars unknown;
    /// a product past `u64` is `IncompleteOrOverflow`. A price never fails the statement.
    #[must_use]
    pub fn priced(mut self, rate: Option<UsdUnitPrice>) -> Self {
        if let Some(rate) = rate.filter(|rate| rate.per_units != 0) {
            self.expected_usd_micros =
                u64::try_from((u128::from(self.units) * u128::from(rate.usd_micros)).div_ceil(u128::from(rate.per_units))).ok();
            self.dollar_basis =
                if self.expected_usd_micros.is_some() { DollarBasis::UpperBoundRate } else { DollarBasis::IncompleteOrOverflow };
        }
        self
    }

    /// The expected spend as a statement states it: dollars and their basis, never native units.
    #[must_use]
    pub fn dollar_line(&self) -> String {
        let amount = self.expected_usd_micros.map_or_else(|| "unknown".to_owned(), usd);
        format!("expected={amount} dollar_basis={}", self.dollar_basis.as_str())
    }

    /// `; ` and the [`Self::dollar_line`] when a price is known; empty when none is.
    #[must_use]
    pub fn dollar_clause(&self) -> String {
        self.expected_usd_micros.map(|_| format!("; {}", self.dollar_line())).unwrap_or_default()
    }

    /// A tree's expected spend: the saturating sum, a prior if any node is (or if there is none). Its dollars are
    /// the checked sum, unknown if any node's is; an empty tree is $0.
    #[must_use]
    pub fn sum(nodes: impl IntoIterator<Item = Self>) -> Self {
        let mut total = Self {
            units: 0,
            samples: 0,
            basis: SpendBasis::Calibrated,
            expected_usd_micros: Some(0),
            dollar_basis: DollarBasis::Sum,
        };
        let mut any = false;
        for node in nodes {
            any = true;
            total.units = total.units.saturating_add(node.units);
            total.samples = total.samples.saturating_add(node.samples);
            if node.basis == SpendBasis::Prior {
                total.basis = SpendBasis::Prior;
            }
            total.expected_usd_micros =
                total.expected_usd_micros.zip(node.expected_usd_micros).and_then(|(sum, node)| sum.checked_add(node));
        }
        if !any {
            total.basis = SpendBasis::Prior;
        }
        if total.expected_usd_micros.is_none() {
            total.dollar_basis = DollarBasis::IncompleteOrOverflow;
        }
        total
    }
}

/// `micros` millionths of a dollar, written `$d.dddddd`.
#[must_use]
pub fn usd(micros: u64) -> String {
    format!("${}.{:06}", micros / 1_000_000, micros % 1_000_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_sample_sets_the_mean_and_later_ones_move_it_a_quarter() {
        let first = fold_spend_sample(None, 1000, 5);
        assert_eq!((first.samples, first.ewma_units, first.updated_at), (1, 1000, 5));
        let second = fold_spend_sample(Some(&first), 2000, 6);
        assert_eq!((second.samples, second.total_units, second.ewma_units, second.last_units), (2, 3000, 1250, 2000));
        let huge = fold_spend_sample(Some(&SpendCalibration { ewma_units: u64::MAX, total_units: u64::MAX, ..second }), u64::MAX, 7);
        assert_eq!((huge.ewma_units, huge.total_units), (u64::MAX, u64::MAX));
    }

    #[test]
    fn a_corrected_sample_refolds_only_its_suffix() {
        let before = fold_spend_sample(None, 100, 1);
        let refolded = refold_spend_suffix(Some(before.clone()), &[(500, 2), (900, 3)]).unwrap();
        let by_hand = fold_spend_sample(Some(&fold_spend_sample(Some(&before), 500, 2)), 900, 3);
        assert_eq!(refolded, by_hand);
        assert_eq!(refold_spend_suffix(None, &[]), None);
    }

    #[test]
    fn no_sample_is_the_prior_and_no_price_is_unknown_never_zero() {
        let prior = ExpectedSpend::from_calibration(None);
        assert_eq!((prior.units, prior.basis), (LAUNCH_COST_PRIOR_UNITS, SpendBasis::Prior));
        assert_eq!(prior.priced(None).expected_usd_micros, None);
        assert_eq!(prior.priced(Some(UsdUnitPrice { usd_micros: 5, per_units: 0 })).expected_usd_micros, None);
        assert_eq!(prior.dollar_line(), "expected=unknown dollar_basis=unknown_price");
        assert_eq!(prior.dollar_clause(), "");
        let priced = prior.priced(Some(UsdUnitPrice { usd_micros: 1, per_units: 3 }));
        assert_eq!((priced.expected_usd_micros, priced.dollar_basis), (Some(2667), DollarBasis::UpperBoundRate));
        let over = ExpectedSpend { units: u64::MAX, ..prior }.priced(Some(UsdUnitPrice { usd_micros: u64::MAX, per_units: 1 }));
        assert_eq!((over.expected_usd_micros, over.dollar_basis), (None, DollarBasis::IncompleteOrOverflow));
    }

    #[test]
    fn a_sum_is_a_prior_if_any_node_is_and_unknown_if_any_price_is() {
        let empty = ExpectedSpend::sum([]);
        assert_eq!((empty.basis, empty.expected_usd_micros), (SpendBasis::Prior, Some(0)));
        let known = ExpectedSpend {
            units: 10,
            samples: 2,
            basis: SpendBasis::Calibrated,
            expected_usd_micros: Some(1_500_000),
            dollar_basis: DollarBasis::UpperBoundRate,
        };
        let both = ExpectedSpend::sum([known, known]);
        assert_eq!((both.units, both.basis, both.dollar_line()), (20, SpendBasis::Calibrated, "expected=$3.000000 dollar_basis=sum".to_owned()));
        let mixed = ExpectedSpend::sum([known, ExpectedSpend::prior()]);
        assert_eq!((mixed.basis, mixed.expected_usd_micros, mixed.dollar_basis), (SpendBasis::Prior, None, DollarBasis::IncompleteOrOverflow));
    }
}
