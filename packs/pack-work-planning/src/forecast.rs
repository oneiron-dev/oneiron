// PORTED FROM crates/oneiron/src/agent_dispatch/fanout_statement.rs @ fc850abbb26
//! The forecast of a launch (PLAN-I3): before anything is made, the count of agents, of consults and of tasks,
//! the deliveries per recipient, the expected spend from receipts of like work or else the prior, the part with no
//! price, the cap and what is left. It is a quote, never a second cap: an expected spend above what may be spent
//! now is stated (`over_available`, `more_would_buy`), never refused. Width is a check, never a limit: a count
//! above the threshold (`plan.wide_above`) carries a width check, and the check itself holds nothing. The spine
//! reads each part's expected spend and the line's terms; this module states them. The shortfall's wording is
//! ported from `crates/oneiron/src/agent_dispatch/launch.rs` (lines 588 to 619).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::spend::{DollarBasis, ExpectedSpend, usd};

/// The most parts one forecast states: a ceiling that keeps the process alive, set far above any launch. It is
/// no policy: a launch's width has no count cap.
pub const FORECAST_PARTS_MAX: usize = 1 << 22;

/// The unit a forecast is in when no line names one.
pub const UNIT_TOKENS: &str = "tokens";

/// One item of a launch's work: each is one task.
#[derive(Debug, Clone, PartialEq)]
pub enum ForecastItem {
    /// A task an agent definition realizes: one node, or one per leaf of a saved workflow (`leaf: Some(n)`).
    Agent { nodes: Vec<AgentNode> },
    /// A consult delivered to a peer: a delivery, never a local agent; priced under its own consult key.
    PeerConsult { peer: String, expected: ExpectedSpend },
    /// Any other task: a person, a running child, or (`None`) the default realization; quoted at the prior.
    Task { assignee: Option<String> },
}

/// One agent launch of an item, with its expected spend as the spine read it.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentNode {
    pub definition_ref: String,
    /// `Some(ordinal)` for a leaf of a saved workflow.
    pub leaf: Option<u32>,
    pub expected: ExpectedSpend,
}

/// The cap a launch runs under, as the line reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapView {
    pub cap_units: u64,
    pub available_units: u64,
    /// A hard cap.
    pub hard: bool,
    /// The cap is a carve of a scope (a root's hold), not the line itself.
    pub carved: bool,
}

/// The line's terms for one launch: its cap (`None`: unmetered, never a zero) and what may be spent now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTerms {
    pub cap: Option<CapView>,
    pub spendable: Option<u64>,
}

/// Deliveries to one recipient.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerCount {
    pub peer: String,
    pub count: u64,
}

/// The width check a very large count raises: a check, never a limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WidthCheck {
    pub count: u64,
    pub threshold: u64,
}

/// What a launch will make and spend, stated before any of it exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Forecast {
    /// Local agent launches only (workflow leaves count, the wrapper does not).
    pub agent_count: u64,
    /// Consults delivered to peers, repeats included.
    pub consult_count: u64,
    /// Every task the launch makes: the width. Never added to the other two.
    pub task_count: u64,
    /// Deliveries per recipient, sorted by recipient; agent launches are not here.
    pub per_peer: Vec<PeerCount>,
    /// The sum over every part; a prior if any part's is.
    pub expected: ExpectedSpend,
    /// The checked sum of the priced parts' dollars: never the total while a part is unpriced; `None` when no part
    /// is priced or the sum overflows.
    pub priced_subtotal_usd_micros: Option<u64>,
    /// Each part with no dollar figure, named by its work index and what realizes it, with why.
    pub unpriced_parts: Vec<String>,
    pub unit: String,
    pub cap: Option<CapView>,
    /// The expected spend exceeds what may be spent now.
    pub over_available: bool,
    /// One line on what more budget would buy, when short.
    pub more_would_buy: Option<String>,
    pub width_check: Option<WidthCheck>,
    /// The moment it was stated, as the caller gave it.
    pub stated_at: u64,
}

/// Why a forecast was not stated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ForecastRefusal {
    /// More parts than [`FORECAST_PARTS_MAX`].
    TooManyParts,
}

enum PartOf<'a> {
    Agent { definition_ref: &'a str, leaf: Option<u32> },
    Consult { peer: &'a str },
    Task { assignee: Option<&'a str> },
}

impl PartOf<'_> {
    fn name(&self, index: usize) -> String {
        match self {
            Self::Agent { definition_ref, leaf: None } => format!("work[{index}] agent={definition_ref}"),
            Self::Agent { definition_ref, leaf: Some(ordinal) } => format!("work[{index}] agent={definition_ref} leaf={ordinal}"),
            Self::Consult { peer } => format!("work[{index}] consult peer={peer}"),
            Self::Task { assignee: Some(assignee) } => format!("work[{index}] task assignee={assignee}"),
            Self::Task { assignee: None } => format!("work[{index}] task assignee=default"),
        }
    }
}

/// States the forecast of `work` in `unit` under `terms`, at `wide_above` (`plan.wide_above`), at the moment
/// `stated_at`. A pure read: it refuses nothing but a count past the process ceiling.
///
/// # Errors
///
/// [`ForecastRefusal::TooManyParts`] past [`FORECAST_PARTS_MAX`] parts.
pub fn state_forecast(
    work: &[ForecastItem],
    unit: &str,
    terms: &LineTerms,
    wide_above: u64,
    stated_at: u64,
) -> Result<Forecast, ForecastRefusal> {
    let mut agent_count: u64 = 0;
    let mut consult_count: u64 = 0;
    let mut per_peer: BTreeMap<&str, u64> = BTreeMap::new();
    let mut parts: Vec<(usize, PartOf<'_>, ExpectedSpend)> = Vec::with_capacity(work.len().min(FORECAST_PARTS_MAX));
    for (index, item) in work.iter().enumerate() {
        match item {
            ForecastItem::Agent { nodes } => {
                agent_count = agent_count.saturating_add(u64::try_from(nodes.len()).unwrap_or(u64::MAX));
                parts.extend(
                    nodes.iter().map(|node| (index, PartOf::Agent { definition_ref: &node.definition_ref, leaf: node.leaf }, node.expected)),
                );
            }
            ForecastItem::PeerConsult { peer, expected } => {
                consult_count = consult_count.saturating_add(1);
                let count = per_peer.entry(peer).or_default();
                *count = count.saturating_add(1);
                parts.push((index, PartOf::Consult { peer }, *expected));
            }
            ForecastItem::Task { assignee } => {
                if let Some(assignee) = assignee {
                    let count = per_peer.entry(assignee).or_default();
                    *count = count.saturating_add(1);
                }
                parts.push((index, PartOf::Task { assignee: assignee.as_deref() }, ExpectedSpend::prior()));
            }
        }
        if parts.len() > FORECAST_PARTS_MAX {
            return Err(ForecastRefusal::TooManyParts);
        }
    }
    let task_count = u64::try_from(work.len()).unwrap_or(u64::MAX);
    let expected = ExpectedSpend::sum(parts.iter().map(|part| part.2));
    let (priced_subtotal_usd_micros, unpriced_parts) = dollar_parts(&parts, unit);
    let (over_available, more_would_buy) = shortfall(terms, expected, unit, "launch", &format!("{task_count} task(s)"));
    Ok(Forecast {
        agent_count,
        consult_count,
        task_count,
        per_peer: per_peer.into_iter().map(|(peer, count)| PeerCount { peer: peer.to_owned(), count }).collect(),
        expected,
        priced_subtotal_usd_micros,
        unpriced_parts,
        unit: unit.to_owned(),
        cap: terms.cap.clone(),
        over_available,
        more_would_buy,
        width_check: (task_count > wide_above).then_some(WidthCheck { count: task_count, threshold: wide_above }),
        stated_at,
    })
}

/// The checked subtotal of the priced parts (`None` when none is priced or the sum overflows), and each part with
/// no figure, named with why: an unknown price (in `unit`, when it is not tokens) or an overflow. Zero is priced.
fn dollar_parts(parts: &[(usize, PartOf<'_>, ExpectedSpend)], unit: &str) -> (Option<u64>, Vec<String>) {
    let unknown = if unit == UNIT_TOKENS { "unknown_price".to_owned() } else { format!("unknown_price unit={unit}") };
    let mut sum: u64 = 0;
    let mut priced = false;
    let mut overflowed = false;
    let mut unpriced = Vec::new();
    for (index, of, part) in parts {
        if let Some(micros) = part.expected_usd_micros {
            priced = true;
            match sum.checked_add(micros) {
                Some(next) => sum = next,
                None => overflowed = true,
            }
        } else {
            let reason = if part.dollar_basis == DollarBasis::IncompleteOrOverflow { "overflow" } else { unknown.as_str() };
            unpriced.push(format!("{} reason={reason}", of.name(*index)));
        }
    }
    ((priced && !overflowed).then_some(sum), unpriced)
}

/// Whether `expected` is over what may be spent now, and one line on what more would buy: a hard carve whose cap
/// is above what is left under it says the launch would be refused and how much more lets it start; else the
/// missing units and what can be spent now.
#[must_use]
pub fn shortfall(terms: &LineTerms, expected: ExpectedSpend, unit: &str, what: &str, items: &str) -> (bool, Option<String>) {
    let expected_units = expected.units;
    let dollars = expected.dollar_clause();
    let carve_short = terms.cap.as_ref().filter(|view| view.hard && view.carved && view.cap_units > view.available_units);
    let over_available = terms.spendable.is_some_and(|most| expected_units > most);
    let more_would_buy = match (carve_short, terms.spendable) {
        (Some(view), _) => Some(format!(
            "the {} {unit} budget exceeds the {} available under the cap, so this {what} would be refused; {} more would let it start",
            view.cap_units,
            view.available_units,
            view.cap_units - view.available_units,
        )),
        (None, Some(most)) if over_available => Some(format!(
            "{} more {unit} would give {items} cap headroom{dollars}; {most} {unit} can be spent now",
            expected_units - most,
        )),
        _ => None,
    };
    (over_available, more_would_buy)
}

impl Forecast {
    /// The expected spend in dollars, never native units: the total when known (an empty launch's $0 included);
    /// else that unknown total, the priced subtotal when there is one, and each unpriced part.
    #[must_use]
    pub fn dollar_line(&self) -> String {
        let total = self.expected.dollar_line();
        if self.expected.expected_usd_micros.is_some() {
            return total;
        }
        let subtotal = self.priced_subtotal_usd_micros.map(|micros| format!(" priced_subtotal={}", usd(micros))).unwrap_or_default();
        let unpriced =
            if self.unpriced_parts.is_empty() { String::new() } else { format!(" unpriced=[{}]", self.unpriced_parts.join("; ")) };
        format!("{total}{subtotal}{unpriced}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spend::{SpendBasis, UsdUnitPrice};

    fn priced(units: u64, micros: u64) -> ExpectedSpend {
        ExpectedSpend { units, samples: 1, basis: SpendBasis::Calibrated, expected_usd_micros: Some(micros), dollar_basis: DollarBasis::UpperBoundRate }
    }

    const OPEN: LineTerms = LineTerms { cap: None, spendable: None };

    #[test]
    fn the_counts_the_spend_and_the_unpriced_parts_are_stated() {
        let work = vec![
            ForecastItem::Agent {
                nodes: vec![
                    AgentNode { definition_ref: "def-a".into(), leaf: Some(0), expected: priced(100, 1_000_000) },
                    AgentNode { definition_ref: "def-a".into(), leaf: Some(1), expected: priced(100, 1_000_000) },
                ],
            },
            ForecastItem::PeerConsult { peer: "peer-b".into(), expected: ExpectedSpend::prior() },
            ForecastItem::PeerConsult { peer: "peer-b".into(), expected: priced(5, 0) },
            ForecastItem::Task { assignee: None },
        ];
        let forecast = state_forecast(&work, "gpu_seconds", &OPEN, 1000, 42).unwrap();
        assert_eq!((forecast.agent_count, forecast.consult_count, forecast.task_count), (2, 2, 4));
        assert_eq!(forecast.per_peer, vec![PeerCount { peer: "peer-b".into(), count: 2 }]);
        assert_eq!(forecast.expected.units, 100 + 100 + 8000 + 5 + 8000);
        assert_eq!(forecast.expected.basis, SpendBasis::Prior);
        assert_eq!(forecast.priced_subtotal_usd_micros, Some(2_000_000));
        assert_eq!(
            forecast.unpriced_parts,
            vec![
                "work[1] consult peer=peer-b reason=unknown_price unit=gpu_seconds".to_owned(),
                "work[3] task assignee=default reason=unknown_price unit=gpu_seconds".to_owned(),
            ]
        );
        assert_eq!(
            forecast.dollar_line(),
            "expected=unknown dollar_basis=incomplete_or_overflow priced_subtotal=$2.000000 unpriced=[work[1] consult peer=peer-b reason=unknown_price unit=gpu_seconds; work[3] task assignee=default reason=unknown_price unit=gpu_seconds]"
        );
        assert!(!forecast.over_available && forecast.width_check.is_none() && forecast.stated_at == 42);
    }

    #[test]
    fn an_overflowing_subtotal_is_unknown_and_an_overflowing_part_says_so() {
        let over = ExpectedSpend::prior().priced(Some(UsdUnitPrice { usd_micros: u64::MAX, per_units: 1 }));
        let work = vec![
            ForecastItem::PeerConsult { peer: "p".into(), expected: priced(1, u64::MAX) },
            ForecastItem::PeerConsult { peer: "p".into(), expected: priced(1, 1) },
            ForecastItem::PeerConsult { peer: "q".into(), expected: over },
        ];
        let forecast = state_forecast(&work, UNIT_TOKENS, &OPEN, 1000, 0).unwrap();
        assert_eq!(forecast.priced_subtotal_usd_micros, None);
        assert_eq!(forecast.unpriced_parts, vec!["work[2] consult peer=q reason=overflow".to_owned()]);
    }

    #[test]
    fn a_spend_over_what_is_left_is_stated_never_refused() {
        let work = vec![ForecastItem::Task { assignee: Some("person-c".into()) }; 3];
        let terms = LineTerms { cap: Some(CapView { cap_units: 20_000, available_units: 10_000, hard: true, carved: false }), spendable: Some(10_000) };
        let forecast = state_forecast(&work, UNIT_TOKENS, &terms, 2, 0).unwrap();
        assert!(forecast.over_available);
        assert_eq!(forecast.more_would_buy.as_deref(), Some("14000 more tokens would give 3 task(s) cap headroom; 10000 tokens can be spent now"));
        assert_eq!(forecast.width_check, Some(WidthCheck { count: 3, threshold: 2 }));
        let carved = LineTerms { cap: Some(CapView { carved: true, ..terms.cap.clone().unwrap() }), ..terms };
        let (_, line) = shortfall(&carved, ExpectedSpend::prior(), UNIT_TOKENS, "launch", "1 task(s)");
        assert_eq!(
            line.as_deref(),
            Some("the 20000 tokens budget exceeds the 10000 available under the cap, so this launch would be refused; 10000 more would let it start")
        );
    }

    #[test]
    fn an_empty_launch_is_zero_dollars_and_no_check() {
        let forecast = state_forecast(&[], UNIT_TOKENS, &OPEN, 0, 0).unwrap();
        assert_eq!(forecast.dollar_line(), "expected=$0.000000 dollar_basis=sum");
        assert_eq!(forecast.width_check, None);
    }
}
