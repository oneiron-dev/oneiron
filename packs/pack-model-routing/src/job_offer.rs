//! Choose an offer before starting any work. A plan records what the caller could use at
//! one moment; it does not reserve capacity, admit an account or dispatch a request.

use crate::forms::{
    Bind, CallKind, OfferAble, OfferRoute, OffersAsked, OffersShownOnRoutes, PaidBy, PassedOver,
};
use core_pack_api::{base::Id, decls::setting::Value, rows::scope::Moment};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Hardest,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Care {
    Light,
    Medium,
    High,
    XHigh,
    Max,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    Auto,
    Explicit(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobAsk {
    pub role: String,
    pub kind: CallKind,
    pub need: String,
    pub difficulty: Option<Difficulty>,
    pub care: Option<Care>,
    pub choice: Choice,
    pub children: u32,
    pub max_ms: u64,
    pub hard_cap_micro_usd: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountTime {
    pub seconds_left: u64,
    pub in_use: u32,
    pub concurrent_cap: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OfferFacts {
    pub account: String,
    pub revision: Id,
    pub gate_open: bool,
    pub allowed_needs: Vec<String>,
    pub quota_left: u64,
    pub model_room: u32,
    pub family: String,
    /// Required reviewer family (empty if unresolved). None means no review required.
    pub reviewer: Option<String>,
    pub subscription: Option<AccountTime>,
    pub cost_micro_usd: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveFacts {
    pub at: Moment,
    pub person: Id,
    pub roles: Value,
    pub rule_revision: Id,
    pub total_room: u32,
    pub reviewers: BTreeMap<String, u32>,
    pub offers: BTreeMap<String, OfferFacts>,
}

/// Fresh reads for one authenticated caller, place and revision. Missing, conflicting
/// or stale reads must fail rather than mixing snapshots.
pub trait Catalogue {
    /// The effective `model.roles` and its deciding revision, alongside current room.
    fn facts(&self) -> Result<LiveFacts, PlanRefusal>;
    /// Call `model.offers` with the unchanged postcard question in `ActInput.args`
    /// at the call place, other fields default. Decode the Done output once.
    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    Catalogue(PassedOver),
    Missing,
    Data,
    Gate,
    Reviewer,
    Quota,
    Model,
    Total,
    Account,
    Cost,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlanRefusal {
    MissingDifficulty,
    InvalidAsk,
    NoRule,
    NoAnswer,
    NotListed,
    Ineligible(Skip),
    Exhausted(Vec<(String, Skip)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    pub offer: OfferAble,
    pub route: OfferRoute,
    pub account: String,
    pub revision: Id,
    pub effort: Option<Care>,
    pub actual_model: Option<String>,
    pub expected_micro_usd: u64,
    pub occupied_seconds: Option<u64>,
    pub concurrent_cap: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobPlan {
    pub ask: JobAsk,
    pub person: Id,
    pub at: Moment,
    pub rule_revision: Id,
    pub selected: Selection,
    pub auto: Selection,
    pub skips: Vec<(String, Skip)>,
}

fn role_key(ask: &JobAsk) -> Result<String, PlanRefusal> {
    let tier = match ask.difficulty.ok_or(PlanRefusal::MissingDifficulty)? {
        Difficulty::Easy => "easy",
        Difficulty::Medium => "medium",
        Difficulty::Hard => "hard",
        Difficulty::Hardest => "hardest",
    };
    if ask.role.is_empty() || ask.need.is_empty() || ask.max_ms == 0 {
        return Err(PlanRefusal::InvalidAsk);
    }
    Ok(format!("{}.{tier}", ask.role))
}

// A malformed entry is not a shorter ladder, nor permission to fall back to a season.
fn order<'a>(roles: &'a Value, key: &str) -> Result<Vec<&'a str>, PlanRefusal> {
    let names = roles
        .as_map()
        .and_then(|map| map.get(key))
        .and_then(Value::as_list)
        .filter(|list| !list.is_empty())
        .ok_or(PlanRefusal::NoRule)?;
    let mut seen = BTreeSet::new();
    names
        .iter()
        .map(|v| {
            v.as_text()
                .filter(|name| !name.is_empty() && seen.insert(*name))
                .ok_or(PlanRefusal::NoRule)
        })
        .collect()
}

fn unique<T>(mut matches: impl Iterator<Item = T>) -> Result<T, Skip> {
    let found = matches.next().ok_or(Skip::Missing)?;
    if matches.next().is_some() {
        return Err(Skip::Missing);
    }
    Ok(found)
}

fn check_room(facts: &LiveFacts, offer: &OfferFacts, required: u32) -> Result<(), Skip> {
    if let Some(family) = &offer.reviewer {
        let room = facts.reviewers.get(family).copied().unwrap_or(0);
        if family.is_empty() || family == &offer.family || room < required {
            return Err(Skip::Reviewer);
        }
    }
    if offer.quota_left < u64::from(required) {
        return Err(Skip::Quota);
    }
    if offer.model_room < required {
        return Err(Skip::Model);
    }
    if facts.total_room < required {
        return Err(Skip::Total);
    }
    Ok(())
}

fn occupancy(offer: &OfferFacts, required: u32, max_ms: u64) -> Result<(u64, u32), Skip> {
    let time = offer.subscription.as_ref().ok_or(Skip::Account)?;
    if offer.account.is_empty() || time.concurrent_cap.saturating_sub(time.in_use) < required {
        return Err(Skip::Account);
    }
    // Each start occupies a whole number of seconds, even for a partial final second.
    let seconds = max_ms
        .div_ceil(1000)
        .checked_mul(u64::from(required))
        .ok_or(Skip::Account)?;
    if seconds > time.seconds_left {
        return Err(Skip::Account);
    }
    Ok((seconds, time.concurrent_cap))
}

fn selection(
    name: &str,
    ask: &JobAsk,
    facts: &LiveFacts,
    shown: &OffersShownOnRoutes,
) -> Result<Selection, Skip> {
    if let Some(passed) = shown.offers.unable.iter().find(|p| p.offer == name) {
        return Err(Skip::Catalogue(passed.clone()));
    }
    let offer = unique(shown.offers.able.iter().filter(|o| o.offer == name))?;
    let route = unique(shown.routes.iter().filter(|r| r.offer == name))?;
    let current = facts.offers.get(name).ok_or(Skip::Missing)?;
    if !current.allowed_needs.contains(&ask.need) {
        return Err(Skip::Data);
    }
    if !current.gate_open {
        return Err(Skip::Gate);
    }
    let required = ask.children.max(1);
    check_room(facts, current, required)?;
    let account_time = match offer.paid {
        PaidBy::Plan => Some(occupancy(current, required, ask.max_ms)?),
        PaidBy::Free | PaidBy::Use => None,
    };
    let expected_micro_usd = current
        .cost_micro_usd
        .checked_mul(u64::from(required))
        .filter(|&cost| cost <= ask.hard_cap_micro_usd)
        .ok_or(Skip::Cost)?;
    Ok(Selection {
        offer: offer.clone(),
        route: route.clone(),
        account: current.account.clone(),
        revision: current.revision,
        effort: ask.care,
        actual_model: None,
        expected_micro_usd,
        occupied_seconds: account_time.map(|(seconds, _)| seconds),
        concurrent_cap: account_time.map(|(_, cap)| cap),
    })
}

/// Plan in Setting order. The catalogue decides which offers the caller can see and
/// use, but its locality preference must not reorder the job's choices.
pub fn plan(ask: &JobAsk, live: &dyn Catalogue) -> Result<JobPlan, PlanRefusal> {
    let key = role_key(ask)?;
    let facts = live.facts().map_err(|_| PlanRefusal::NoAnswer)?;
    let names = order(&facts.roles, &key)?;
    let asked = OffersAsked {
        bind: Bind::Role(key.clone()),
        kind: ask.kind,
    };
    let shown = live.offers(&asked).map_err(|_| PlanRefusal::NoAnswer)?;
    if shown.offers.role != key {
        return Err(PlanRefusal::NoAnswer);
    }

    let mut auto = None;
    let mut explicit = None;
    let mut skips = Vec::new();
    for name in names {
        let result = selection(name, ask, &facts, &shown);
        if matches!(&ask.choice, Choice::Explicit(wanted) if wanted == name) {
            explicit = Some(result.clone().map_err(PlanRefusal::Ineligible)?);
        }
        match result {
            Ok(eligible) => {
                auto.get_or_insert(eligible);
            }
            Err(reason) => skips.push((name.to_owned(), reason)),
        }
    }
    if matches!(ask.choice, Choice::Explicit(_)) && explicit.is_none() {
        return Err(PlanRefusal::NotListed);
    }
    let Some(auto) = auto else {
        return Err(PlanRefusal::Exhausted(skips));
    };
    Ok(JobPlan {
        ask: ask.clone(),
        person: facts.person,
        at: facts.at,
        rule_revision: facts.rule_revision,
        selected: explicit.unwrap_or_else(|| auto.clone()),
        auto,
        skips,
    })
}
