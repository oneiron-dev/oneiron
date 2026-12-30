//! Live offer pin for one selected job offer.

use core_pack_api::rows::scope::Moment;
use pack_model_routing::forms::{
    CallKind, Locality, OffersAsked, OffersShownOnRoutes, PaidBy, PassedOver, Unable, route_name_of,
};
use pack_model_routing::job_offer::{
    Care, Catalogue, Choice, Difficulty, JobAsk, JobPlan, LiveFacts, PlanRefusal, Selection, Skip,
    plan,
};
use std::cell::Cell;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Won {
    pub entry: String,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permissions {
    /// The models the job's approval explicitly admits.
    pub admitted: Vec<String>,
    /// The models the person's live permissions allow now.
    pub live: Vec<String>,
    /// The end of the approval; `None` (unbounded) admits nothing.
    pub until: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub role: String,
    pub difficulty: Option<Difficulty>,
    pub need: String,
    pub care: Option<Care>,
    /// The offer the job selected: planned as its explicit choice.
    pub offer: String,
    pub children: u32,
    pub max_ms: u64,
    pub hard_cap_micro_usd: u64,
    /// The authorised account, provider and exact model of that offer.
    pub account: String,
    pub provider: String,
    pub model: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pinned {
    pub entry: String,
    pub model: String,
    pub plan: JobPlan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPermission {
    /// The clock's model is not in both lists (a missing or empty list admits nothing).
    Permission,
    /// The approval has no end, or it ended.
    Approval,
    /// The planner refused the job's explicit offer (outside agent, not listed, ineligible).
    Plan(PlanRefusal),
    /// The offer is paid by use.
    Funding,
    /// The selected offer is not the clock's model or the authorised offer, account and provider.
    Mismatch,
}

struct BoundedCatalogue<'a> {
    live: &'a dyn Catalogue,
    until: Moment,
    expired: Cell<bool>,
}

impl Catalogue for BoundedCatalogue<'_> {
    fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
        let facts = self.live.facts()?;
        if facts.at >= self.until {
            self.expired.set(true);
            return Err(PlanRefusal::NoAnswer);
        }
        Ok(facts)
    }

    fn offers(&self, asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
        self.live.offers(asked)
    }
}

fn valid_model(model: &str) -> bool {
    if model.trim().is_empty() || model != model.trim() {
        return false;
    }
    match model.split_once('@') {
        None => true,
        Some((family, rev)) => !family.trim().is_empty() && !rev.trim().is_empty(),
    }
}

fn entry_admits(entry: &str, model: &str) -> bool {
    if !valid_model(entry) || !valid_model(model) {
        return false;
    }
    entry == model
        || (!entry.contains('@')
            && model
                .strip_prefix(entry)
                .is_some_and(|rest| rest.starts_with('@')))
}

fn list_admits(listed: &[String], model: &str) -> bool {
    listed.iter().any(|entry| entry_admits(entry, model))
}

fn route_coherent(selected: &Selection) -> bool {
    let expected_route = route_name_of(&selected.offer.offer);
    if expected_route.is_empty()
        || selected.route.offer != selected.offer.offer
        || selected.route.route_name != expected_route
    {
        return false;
    }
    match selected.offer.locality {
        Locality::OnDevice => selected
            .route
            .host
            .as_deref()
            .is_none_or(pack_model_routing::forms::is_literal_loopback_endpoint),
        Locality::OwnServer | Locality::ThirdParty => selected
            .route
            .host
            .as_deref()
            .is_some_and(|host| !host.trim().is_empty()),
    }
}

fn matches_authorised(won: &Won, ticket: &Ticket, selected: &Selection) -> bool {
    let fields_set = !ticket.offer.trim().is_empty()
        && !ticket.provider.trim().is_empty()
        && !ticket.account.trim().is_empty()
        && !ticket.model.trim().is_empty();
    let matches_ticket = selected.offer.offer == ticket.offer
        && selected.offer.provider == ticket.provider
        && selected.account == ticket.account
        && selected.offer.model == ticket.model;
    fields_set
        && matches_ticket
        && entry_admits(&won.model, &selected.offer.model)
        && route_coherent(selected)
}

fn map_plan_err(refusal: PlanRefusal, expired: bool) -> NoPermission {
    if expired {
        return NoPermission::Approval;
    }
    if matches!(
        &refusal,
        PlanRefusal::Ineligible(Skip::Catalogue(PassedOver {
            why: Unable::PaidNotCarried | Unable::Unpaid,
            ..
        }))
    ) {
        return NoPermission::Funding;
    }
    NoPermission::Plan(refusal)
}

/// Check job authorisation and recheck the explicitly pinned offer against live rules and offers.
pub fn match_plan(
    won: &Won,
    permissions: &Permissions,
    ticket: &Ticket,
    live: &dyn Catalogue,
) -> Result<Pinned, NoPermission> {
    if !list_admits(&permissions.admitted, &won.model)
        || !list_admits(&permissions.live, &won.model)
    {
        return Err(NoPermission::Permission);
    }
    let Some(until) = permissions.until else {
        return Err(NoPermission::Approval);
    };
    let ask = JobAsk {
        role: ticket.role.clone(),
        kind: CallKind::Generate,
        need: ticket.need.clone(),
        difficulty: ticket.difficulty,
        care: ticket.care,
        choice: Choice::Explicit(ticket.offer.clone()),
        children: ticket.children,
        max_ms: ticket.max_ms,
        hard_cap_micro_usd: ticket.hard_cap_micro_usd,
    };
    let guarded = BoundedCatalogue {
        live,
        until,
        expired: Cell::new(false),
    };
    let plan =
        plan(&ask, &guarded).map_err(|refusal| map_plan_err(refusal, guarded.expired.get()))?;
    if plan.selected.offer.paid == PaidBy::Use {
        return Err(NoPermission::Funding);
    }
    if !matches_authorised(won, ticket, &plan.selected) {
        return Err(NoPermission::Mismatch);
    }
    Ok(Pinned {
        entry: won.entry.clone(),
        model: plan.selected.offer.model.clone(),
        plan,
    })
}
