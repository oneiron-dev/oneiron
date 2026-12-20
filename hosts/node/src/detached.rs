//! Detached one-step worker dispatch planning and frozen ticket preparation.

use core_base::Id;
use core_gate::types::ReadState;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use pack_gpu_jobs::forms::{Difficulty, DispatchSeen, JobTicket, PlaceArgs, ReturnPath, Wait};
use pack_model_routing::cooldown::{self, HealthBounds, Try as CooldownTry};
use pack_model_routing::forms::{
    CallKind, Cooldown, CooldownWhy, Here, Locality, Model, OfferAble, OfferRoute, OfferRow,
    PaidBy, PassedOver, Provider, route_name_of,
};
use pack_model_routing::job_offer::{
    AccountTime, Care, Catalogue, Choice, Difficulty as PlanDifficulty, JobAsk, OfferFacts,
    PlanRefusal, Skip, plan,
};
use pack_model_routing::{keys as model_keys, kinds as model_kinds, role_binding};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Product {
    Result,
    Review,
    Ideas,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dispatch {
    pub ticket: Id,
    pub target: ReturnPath,
    pub assignment: DispatchSeen,
    pub role: String,
    pub need: String,
    pub prompt: String,
    pub difficulty: Difficulty,
    pub effort: Option<String>,
    pub offer: Option<String>,
    pub product: Product,
    pub entry: String,
    pub inputs: Vec<(String, [u8; 32])>,
    pub order: PlaceArgs,
    pub deadline: core_rows::scope::Moment,
    pub unit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exclusion {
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Selection {
    pub role: String,
    pub person: Id,
    pub rule_revision: Id,
    pub revision: Id,
    pub skips: Vec<(String, Exclusion)>,
    pub selected: OfferAble,
    pub route: OfferRoute,
    pub auto: String,
    pub requested: Option<String>,
    pub effort: Option<String>,
    pub account: String,
    pub maximum_ms: u64,
    pub at: core_rows::scope::Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
    Invalid,
    NoAnswer,
    Ineligible,
    Conflict,
    Denied,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Completion {
    pub ticket: Id,
    pub product: Product,
    pub digest: [u8; 32],
    pub reported_model: String,
}

pub(crate) const PLAN_V1_PREFIX: &str = "plan-v1:";
pub(crate) const VERDICT_FILE: &str = "VERDICT";
pub(crate) const COMPLETE_FILE: &str = "COMPLETE";
pub(crate) const PRODUCT_MAX_BYTES: usize = 65_536;
pub(crate) const COMPLETE_MAX_BYTES: usize = 4_096;
pub(crate) const VERDICT_MAX_BYTES: usize = 256;

pub(crate) fn product_filename(product: &Product) -> &'static str {
    match product {
        Product::Result => "RESULT",
        Product::Review => "REVIEW",
        Product::Ideas => "IDEAS",
    }
}

pub(crate) fn product_from_filename(name: &str) -> Option<Product> {
    match name {
        "RESULT" => Some(Product::Result),
        "REVIEW" => Some(Product::Review),
        "IDEAS" => Some(Product::Ideas),
        _ => None,
    }
}

pub(crate) fn difficulty_str(difficulty: &Difficulty) -> &'static str {
    match difficulty {
        Difficulty::Easy => "easy",
        Difficulty::Medium => "medium",
        Difficulty::Hard => "hard",
        Difficulty::Hardest => "hardest",
    }
}

fn map_difficulty(difficulty: &Difficulty) -> PlanDifficulty {
    match difficulty {
        Difficulty::Easy => PlanDifficulty::Easy,
        Difficulty::Medium => PlanDifficulty::Medium,
        Difficulty::Hard => PlanDifficulty::Hard,
        Difficulty::Hardest => PlanDifficulty::Hardest,
    }
}

fn parse_care(effort: &str) -> Option<Care> {
    match effort {
        "light" => Some(Care::Light),
        "medium" => Some(Care::Medium),
        "high" => Some(Care::High),
        "xhigh" => Some(Care::XHigh),
        "max" => Some(Care::Max),
        _ => None,
    }
}

fn care_str(care: Care) -> String {
    match care {
        Care::Light => "light",
        Care::Medium => "medium",
        Care::High => "high",
        Care::XHigh => "xhigh",
        Care::Max => "max",
    }
    .to_string()
}

fn map_skip(skip: Skip) -> Exclusion {
    match skip {
        Skip::Catalogue(passed) => Exclusion::Catalogue(passed),
        Skip::Missing => Exclusion::Missing,
        Skip::Data => Exclusion::Data,
        Skip::Gate => Exclusion::Gate,
        Skip::Reviewer => Exclusion::Reviewer,
        Skip::Quota => Exclusion::Quota,
        Skip::Model => Exclusion::Model,
        Skip::Total => Exclusion::Total,
        Skip::Account => Exclusion::Account,
        Skip::Cost => Exclusion::Cost,
    }
}

pub(crate) fn is_plain_rel(path: &str) -> bool {
    if path.is_empty()
        || path.trim().is_empty()
        || path.starts_with('/')
        || path.ends_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
    {
        return false;
    }
    path.split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

pub(crate) fn decode_plan_v1(rule: &str) -> Option<Selection> {
    let hex_str = rule.strip_prefix(PLAN_V1_PREFIX)?;
    if hex_str.is_empty()
        || !hex_str.len().is_multiple_of(2)
        || !hex_str
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return None;
    }
    let bytes = core_base::hex::decode_vec(hex_str)?;
    let (selection, rest) = postcard::take_from_bytes::<Selection>(&bytes).ok()?;
    if !rest.is_empty() {
        return None;
    }
    let canonical = postcard::to_allocvec(&selection).ok()?;
    (canonical == bytes).then_some(selection)
}

pub(crate) fn validate_dispatch_shape(
    dispatch: &Dispatch,
) -> Result<(u64, Option<Care>, Choice), Error> {
    if dispatch.role.trim().is_empty()
        || dispatch.need.trim().is_empty()
        || dispatch.prompt.trim().is_empty()
        || dispatch.need.trim() == dispatch.prompt.trim()
        || dispatch.unit.trim().is_empty()
        || !is_plain_rel(&dispatch.entry)
    {
        return Err(Error::Invalid);
    }
    if dispatch.inputs.is_empty() {
        return Err(Error::Invalid);
    }
    let mut seen_paths = BTreeSet::new();
    seen_paths.insert(dispatch.entry.as_str());
    for (name, _) in &dispatch.inputs {
        if !is_plain_rel(name) || !seen_paths.insert(name.as_str()) {
            return Err(Error::Invalid);
        }
    }
    let care = match dispatch.effort.as_deref() {
        None => None,
        Some(text) => Some(parse_care(text).ok_or(Error::Invalid)?),
    };
    let choice = match dispatch.offer.as_deref() {
        None => Choice::Auto,
        Some(name) if !name.trim().is_empty() => Choice::Explicit(name.to_string()),
        Some(_) => return Err(Error::Invalid),
    };

    let path = &dispatch.target;
    let seen = &dispatch.assignment;
    if path.place != seen.place
        || path.task != seen.task
        || path.dispatch != seen.given
        || path.lead != seen.by
        || path.attempt != seen.attempt
    {
        return Err(Error::Invalid);
    }

    let order = &dispatch.order;
    if order.output_to != Some(path.request)
        || order.limits.machines.len() != 1
        || !order.limits.devices.is_empty()
        || order
            .wishes
            .machine
            .is_some_and(|m| m != order.limits.machines[0])
        || order.rent_from.is_some()
        || !order.retry_on.is_empty()
    {
        return Err(Error::Invalid);
    }
    if let Some(req) = &order.request
        && (!req.devices.is_empty()
            || !req.tools.is_empty()
            || req.threads == 0
            || req.memory_mib == 0
            || req.disk_mib == 0)
    {
        return Err(Error::Invalid);
    }
    let Some(maximum_ms) = order.cutoff_ms.filter(|&ms| ms > 0) else {
        return Err(Error::Invalid);
    };
    match order.wait {
        Wait::No => {}
        Wait::Until(until) => {
            if dispatch.deadline.0.saturating_sub(until.0) < maximum_ms {
                return Err(Error::Invalid);
            }
        }
        Wait::Open => return Err(Error::Invalid),
    }

    Ok((maximum_ms, care, choice))
}

pub fn prepare(dispatch: &Dispatch, live: &dyn Catalogue) -> Result<JobTicket, Error> {
    let (maximum_ms, care, choice) = validate_dispatch_shape(dispatch)?;
    let ask = JobAsk {
        role: dispatch.role.clone(),
        kind: CallKind::Generate,
        need: dispatch.need.clone(),
        difficulty: Some(map_difficulty(&dispatch.difficulty)),
        care,
        choice,
        children: 0,
        max_ms: maximum_ms,
        hard_cap_micro_usd: 0,
    };
    let planned = plan(&ask, live).map_err(|refusal| match refusal {
        PlanRefusal::MissingDifficulty | PlanRefusal::InvalidAsk => Error::Invalid,
        PlanRefusal::NoRule | PlanRefusal::NoAnswer => Error::NoAnswer,
        PlanRefusal::NotListed | PlanRefusal::Ineligible(_) | PlanRefusal::Exhausted(_) => {
            Error::Ineligible
        }
    })?;

    match dispatch.order.wait {
        Wait::No => {
            if dispatch.deadline.0.saturating_sub(planned.at.0) < maximum_ms {
                return Err(Error::Invalid);
            }
        }
        Wait::Until(until) => {
            if until <= planned.at || dispatch.deadline.0.saturating_sub(until.0) < maximum_ms {
                return Err(Error::Invalid);
            }
        }
        Wait::Open => return Err(Error::Invalid),
    }

    if planned.selected.offer.paid != PaidBy::Plan
        || planned.selected.account.trim().is_empty()
        || planned.selected.expected_micro_usd != 0
        || planned.selected.offer.model.trim().is_empty()
    {
        return Err(Error::Ineligible);
    }
    if planned.selected.route.offer != planned.selected.offer.offer {
        return Err(Error::NoAnswer);
    }

    let selection = Selection {
        role: dispatch.role.clone(),
        person: planned.person,
        rule_revision: planned.rule_revision,
        revision: planned.selected.revision,
        skips: planned
            .skips
            .into_iter()
            .map(|(name, skip)| (name, map_skip(skip)))
            .collect(),
        selected: planned.selected.offer.clone(),
        route: planned.selected.route.clone(),
        auto: planned.auto.offer.offer.clone(),
        requested: dispatch.offer.clone(),
        effort: planned.selected.effort.map(care_str),
        account: planned.selected.account.clone(),
        maximum_ms,
        at: planned.at,
    };
    let encoded = postcard::to_allocvec(&selection).map_err(|_| Error::Invalid)?;
    let rule = format!("{PLAN_V1_PREFIX}{}", core_base::hex::encode(&encoded));

    Ok(JobTicket {
        ticket: dispatch.ticket,
        target: dispatch.target.clone(),
        assignment: dispatch.assignment.clone(),
        need: dispatch.need.clone(),
        prompt: dispatch.prompt.clone(),
        difficulty: dispatch.difficulty.clone(),
        deliverable: product_filename(&dispatch.product).to_string(),
        budget: maximum_ms.div_ceil(1_000),
        unit: dispatch.unit.clone(),
        deadline: dispatch.deadline,
        entry: dispatch.entry.clone(),
        inputs: dispatch.inputs.clone(),
        model: planned.selected.offer.model,
        revision: planned.selected.revision.to_hex(),
        rule,
        verdict_file: VERDICT_FILE.to_string(),
        recipient: dispatch.target.lead,
        order: dispatch.order.clone(),
    })
}

/// Exact comparison of a retry `Dispatch` against an already-accepted stored `JobTicket`.
pub(crate) fn dispatch_matches_ticket(dispatch: &Dispatch, stored: &JobTicket) -> bool {
    let Some(selection) = decode_plan_v1(&stored.rule) else {
        return false;
    };
    dispatch.ticket == stored.ticket
        && dispatch.target == stored.target
        && dispatch.assignment == stored.assignment
        && dispatch.role == selection.role
        && dispatch.need == stored.need
        && dispatch.prompt == stored.prompt
        && dispatch.difficulty == stored.difficulty
        && dispatch.effort == selection.effort
        && dispatch.offer == selection.requested
        && product_filename(&dispatch.product) == stored.deliverable
        && dispatch.entry == stored.entry
        && dispatch.inputs == stored.inputs
        && dispatch.order == stored.order
        && dispatch.deadline == stored.deadline
        && dispatch.unit == stored.unit
}

pub(crate) fn validate_verdict_line(text: &str) -> Option<&str> {
    let line = text.strip_suffix('\n').unwrap_or(text);
    if line.is_empty()
        || line.trim().is_empty()
        || line.len() > VERDICT_MAX_BYTES
        || line.contains('\n')
        || line.contains('\r')
        || line.bytes().any(|b| b == 0)
    {
        return None;
    }
    Some(line)
}

pub(crate) fn parse_completion_strict(bytes: &[u8]) -> Option<Completion> {
    if bytes.is_empty() || bytes.len() > COMPLETE_MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut de = serde_json::Deserializer::from_str(text);
    let completion = Completion::deserialize(&mut de).ok()?;
    de.end().ok()?;
    if completion.reported_model.trim().is_empty() {
        return None;
    }
    Some(completion)
}

/// Nearest in-force rows of a `pack-model-routing` catalogue table at or above `place`.
fn nearest_rows<T: Serialize + serde::de::DeserializeOwned>(
    view: &dyn View,
    kind: &Name,
    place: Place,
    name_of: impl Fn(&T) -> String,
) -> BTreeMap<String, (Id, T)> {
    let mut nearest: BTreeMap<String, (Place, Id, T)> = BTreeMap::new();
    for (_, row) in view.scan(kind, &[]) {
        if !place.is_inside(&row.place) {
            continue;
        }
        let Ok(value) = row.read_in_form::<T>() else {
            continue;
        };
        let name = name_of(&value);
        if nearest
            .get(&name)
            .is_none_or(|(known, _, _)| row.place.is_inside(known))
        {
            nearest.insert(name, (row.place, row.version(), value));
        }
    }
    nearest
        .into_iter()
        .map(|(name, (_, ver, val))| (name, (ver, val)))
        .collect()
}

/// Builds live `OfferFacts` for every offer currently in the vault catalogue at `place`.
pub(crate) fn live_offer_facts_from_view(
    view: &dyn View,
    place: Place,
    need: &str,
    max_ms: u64,
) -> BTreeMap<String, OfferFacts> {
    let offers = nearest_rows::<OfferRow>(view, &model_kinds::OFFER, place, |r| r.name.clone());
    let providers =
        nearest_rows::<Provider>(view, &model_kinds::PROVIDER, place, |r| r.name.clone());
    let models = nearest_rows::<Model>(view, &model_kinds::MODEL, place, |r| r.id.clone());

    let mut out = BTreeMap::new();
    let min_secs = max_ms.div_ceil(1_000).max(86_400);
    for (name, (version, offer)) in offers {
        let Some((_, provider)) = providers.get(&offer.provider) else {
            continue;
        };
        let Some((_, model)) = models.get(&offer.model) else {
            continue;
        };
        let account = provider
            .login
            .map(|l| l.account.to_hex())
            .unwrap_or_default();
        let subscription =
            (offer.paid == PaidBy::Plan && !account.is_empty()).then_some(AccountTime {
                seconds_left: min_secs,
                in_use: 0,
                concurrent_cap: 1,
            });
        let family = model.id.split('/').next().unwrap_or(&model.id).to_string();
        let cost_micro_usd = match offer.paid {
            PaidBy::Use => model.prices.input.max(model.prices.output).max(1),
            PaidBy::Plan | PaidBy::Free => 0,
        };
        out.insert(
            name,
            OfferFacts {
                account,
                revision: version,
                gate_open: true,
                allowed_needs: vec![need.to_string()],
                quota_left: 100,
                model_room: 16,
                family,
                reviewer: None,
                subscription,
                cost_micro_usd,
            },
        );
    }
    out
}

fn active_cooldowns(view: &dyn View, place: Place) -> BTreeMap<String, Cooldown> {
    let mut by_offer: BTreeMap<String, Vec<Cooldown>> = BTreeMap::new();
    for (_, row) in view.scan(&model_kinds::COOLDOWN, &[]) {
        if !(row.place.is_inside(&place) || place.is_inside(&row.place)) {
            continue;
        }
        if let Ok(cd) = row.read_in_form::<Cooldown>() {
            by_offer.entry(cd.offer.clone()).or_default().push(cd);
        }
    }
    by_offer
        .into_iter()
        .filter_map(|(offer, rows)| {
            let best = cooldown::longest(&rows)?.clone();
            Some((offer, best))
        })
        .collect()
}

fn latest_here(view: &dyn View) -> BTreeMap<Name, Here> {
    let mut here: BTreeMap<Name, Here> = BTreeMap::new();
    for (_, row) in view.scan(&model_kinds::HERE, &[]) {
        if let Ok(h) = row.read_in_form::<Here>()
            && here
                .get(&h.filler)
                .is_none_or(|known| known.seen_at < h.seen_at)
        {
            here.insert(h.filler.clone(), h);
        }
    }
    here
}

fn role_lists(roles: &SettingValue, key: &str) -> Option<Vec<String>> {
    let list = roles.as_map()?.get(key)?.as_list()?;
    if list.is_empty() {
        return None;
    }
    let mut seen = BTreeSet::new();
    let mut names = Vec::with_capacity(list.len());
    for v in list {
        let name = v.as_text()?;
        if name.is_empty() || !seen.insert(name) {
            return None;
        }
        names.push(name.to_string());
    }
    Some(names)
}

/// Live re-validation of a frozen `plan-v1:` ticket at launch without replacing the selection.
/// Reordering still-eligible offers in `model.roles` alone keeps the ticket valid.
pub(crate) fn validate_live_selection(read: &ReadState, ticket: &JobTicket, now: Moment) -> bool {
    if !ticket.rule.starts_with(PLAN_V1_PREFIX) {
        return true;
    }
    let Some(selection) = decode_plan_v1(&ticket.rule) else {
        return false;
    };
    if selection.person != ticket.target.lead
        || selection.selected.paid != PaidBy::Plan
        || selection.selected.model != ticket.model
        || selection.revision.to_hex() != ticket.revision
        || selection.account.trim().is_empty()
        || selection.maximum_ms == 0
        || ticket.order.cutoff_ms != Some(selection.maximum_ms)
        || ticket.budget != selection.maximum_ms.div_ceil(1_000)
        || ticket.verdict_file != VERDICT_FILE
        || ticket.recipient != ticket.target.lead
        || product_from_filename(&ticket.deliverable).is_none()
        || selection.route.offer != selection.selected.offer
        || selection.route.route_name != route_name_of(&selection.selected.offer)
    {
        return false;
    }
    let place = ticket.target.place;
    let lead = ticket.target.lead;
    if !core_gate::grant_authorizes_job(read, lead, ticket.target.grant, place, now) {
        return false;
    }
    let Some((roles_val, _)) =
        core_gate::effective_setting_value(read, &model_keys::ROLES, place, Some(lead))
    else {
        return false;
    };
    let role_key = format!("{}.{}", selection.role, difficulty_str(&ticket.difficulty));
    let Some(listed) = role_lists(&roles_val, &role_key) else {
        return false;
    };
    if !listed.contains(&selection.selected.offer) {
        return false;
    }

    let view = &read.snapshot;
    let offers = nearest_rows::<OfferRow>(view, &model_kinds::OFFER, place, |r| r.name.clone());
    let providers =
        nearest_rows::<Provider>(view, &model_kinds::PROVIDER, place, |r| r.name.clone());
    let models = nearest_rows::<Model>(view, &model_kinds::MODEL, place, |r| r.id.clone());

    let Some((offer_ver, offer)) = offers.get(&selection.selected.offer) else {
        return false;
    };
    if *offer_ver != selection.revision
        || offer.paid != PaidBy::Plan
        || offer.outside_agent
        || offer.model != selection.selected.model
        || offer.provider != selection.selected.provider
        || !offer.kinds.contains(&CallKind::Generate)
    {
        return false;
    }
    let Some((_, provider)) = providers.get(&offer.provider) else {
        return false;
    };
    let derived_locality = if provider.host.is_none() {
        Locality::OnDevice
    } else {
        Locality::ThirdParty
    };
    if !provider.codecs.contains_key(&CallKind::Generate)
        || provider.host != selection.route.host
        || derived_locality != selection.selected.locality
        || provider.login.map(|l| l.account.to_hex()).as_deref() != Some(selection.account.as_str())
    {
        return false;
    }
    let Some((_, model)) = models.get(&offer.model) else {
        return false;
    };
    if !model.kinds.contains(&CallKind::Generate)
        || model.retires_at.is_some_and(|retires| retires <= now)
    {
        return false;
    }
    if provider.host.is_none() {
        let here = latest_here(view);
        let ready = here.get(&provider.filler).is_some_and(|h| {
            h.models.iter().any(|m| {
                m.model == offer.wire_model && m.ready && m.kinds.contains(&CallKind::Generate)
            })
        });
        if !ready {
            return false;
        }
    }
    let agent_models: Vec<String> =
        core_gate::effective_setting_value(read, &model_keys::AGENT_MODELS, place, Some(lead))
            .and_then(|(v, _)| {
                v.as_list().map(|l| {
                    l.iter()
                        .filter_map(|x| x.as_text().map(str::to_string))
                        .collect()
                })
            })
            .unwrap_or_default();
    if !role_binding::list_admits(&agent_models, &offer.model) {
        return false;
    }
    let cooldowns = active_cooldowns(view, place);
    let health = HealthBounds {
        rest_first_secs: 60,
        rest_longest_secs: 3_600,
        stable_answers: 3,
        stable_secs: 600,
        probe_hold_longest_secs: 300,
    };
    if let Some(cd) = cooldowns.get(&offer.name)
        && !matches!(cd.why, CooldownWhy::Cleared | CooldownWhy::Recovered)
        && matches!(
            cooldown::may_try(Some(cd), now, &health),
            CooldownTry::Resting { .. }
        )
    {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::{Purpose, file_hash};
    use pack_gpu_jobs::forms::{Limits, OrderClass, Wishes};
    use pack_model_routing::forms::{OffersAsked, OffersShown, OffersShownOnRoutes, Unable};
    use pack_model_routing::job_offer::LiveFacts;

    fn tid(label: &str) -> Id {
        Id::of(Purpose::new("test.detached"), &[label.as_bytes()])
    }

    fn test_place() -> Place {
        Place::whole_world(tid("world"))
    }

    struct MockCatalogue {
        facts: Result<LiveFacts, PlanRefusal>,
        shown: Result<OffersShownOnRoutes, PlanRefusal>,
    }

    impl Catalogue for MockCatalogue {
        fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
            self.facts.clone()
        }

        fn offers(&self, _asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
            self.shown.clone()
        }
    }

    fn sample_dispatch() -> Dispatch {
        let place = test_place();
        let lead = tid("lead");
        let task = tid("task");
        let dispatch_id = tid("dispatch");
        let req = tid("request");
        let machine = tid("machine");
        Dispatch {
            ticket: tid("ticket"),
            target: ReturnPath {
                place,
                lead,
                carrier: tid("carrier"),
                room: tid("room"),
                request: req,
                task,
                dispatch: dispatch_id,
                attempt: None,
                grant: tid("grant"),
            },
            assignment: DispatchSeen {
                task,
                place,
                given: dispatch_id,
                by: lead,
                to: tid("worker"),
                attempt: None,
                revision: 1,
                digest: file_hash(b"brief"),
                versions: vec![],
            },
            role: "build".into(),
            need: "source".into(),
            prompt: "implement feature".into(),
            difficulty: Difficulty::Hard,
            effort: Some("high".into()),
            offer: None,
            product: Product::Result,
            entry: "bin/worker".into(),
            inputs: vec![("data/in.txt".into(), file_hash(b"input"))],
            order: PlaceArgs {
                workload: tid("workload"),
                request: None,
                cutoff_ms: Some(30_000),
                limits: Limits {
                    machines: vec![machine],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(20_000)),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(req),
            },
            deadline: Moment(60_000),
            unit: "second".into(),
        }
    }

    fn sample_catalogue() -> MockCatalogue {
        let roles = SettingValue::Map(BTreeMap::from([(
            "build.hard".into(),
            SettingValue::List(vec![
                SettingValue::Text("outside".into()),
                SettingValue::Text("no-acct".into()),
                SettingValue::Text("primary".into()),
                SettingValue::Text("backup".into()),
            ]),
        )]));
        let offers = BTreeMap::from([
            (
                "no-acct".into(),
                OfferFacts {
                    account: String::new(),
                    revision: tid("rev-no-acct"),
                    gate_open: true,
                    allowed_needs: vec!["source".into()],
                    quota_left: 10,
                    model_room: 4,
                    family: "fam".into(),
                    reviewer: None,
                    subscription: None,
                    cost_micro_usd: 0,
                },
            ),
            (
                "primary".into(),
                OfferFacts {
                    account: "acct-primary".into(),
                    revision: tid("rev-primary"),
                    gate_open: true,
                    allowed_needs: vec!["source".into()],
                    quota_left: 10,
                    model_room: 4,
                    family: "fam".into(),
                    reviewer: None,
                    subscription: Some(AccountTime {
                        seconds_left: 600,
                        in_use: 0,
                        concurrent_cap: 2,
                    }),
                    cost_micro_usd: 0,
                },
            ),
            (
                "backup".into(),
                OfferFacts {
                    account: "acct-backup".into(),
                    revision: tid("rev-backup"),
                    gate_open: true,
                    allowed_needs: vec!["source".into()],
                    quota_left: 10,
                    model_room: 4,
                    family: "fam".into(),
                    reviewer: None,
                    subscription: Some(AccountTime {
                        seconds_left: 600,
                        in_use: 0,
                        concurrent_cap: 2,
                    }),
                    cost_micro_usd: 0,
                },
            ),
        ]);
        MockCatalogue {
            facts: Ok(LiveFacts {
                at: Moment(10_000),
                person: tid("lead"),
                roles,
                rule_revision: tid("rule-rev-1"),
                total_room: 16,
                reviewers: BTreeMap::new(),
                offers,
            }),
            shown: Ok(OffersShownOnRoutes {
                offers: OffersShown {
                    role: "build.hard".into(),
                    able: vec![
                        OfferAble {
                            offer: "no-acct".into(),
                            model: "fam/no-acct".into(),
                            provider: "prov-none".into(),
                            locality: Locality::ThirdParty,
                            paid: PaidBy::Plan,
                        },
                        OfferAble {
                            offer: "primary".into(),
                            model: "fam/primary".into(),
                            provider: "prov-a".into(),
                            locality: Locality::ThirdParty,
                            paid: PaidBy::Plan,
                        },
                        OfferAble {
                            offer: "backup".into(),
                            model: "fam/backup".into(),
                            provider: "prov-b".into(),
                            locality: Locality::ThirdParty,
                            paid: PaidBy::Plan,
                        },
                    ],
                    unable: vec![PassedOver {
                        offer: "outside".into(),
                        why: Unable::OutsideAgent,
                    }],
                },
                routes: vec![
                    OfferRoute {
                        offer: "no-acct".into(),
                        route_name: route_name_of("no-acct"),
                        host: Some("none.invalid".into()),
                    },
                    OfferRoute {
                        offer: "primary".into(),
                        route_name: route_name_of("primary"),
                        host: Some("a.invalid".into()),
                    },
                    OfferRoute {
                        offer: "backup".into(),
                        route_name: route_name_of("backup"),
                        host: Some("b.invalid".into()),
                    },
                ],
            }),
        }
    }

    #[test]
    fn prepare_freezes_selection_and_matches_dispatch() {
        let dispatch = sample_dispatch();
        let cat = sample_catalogue();
        let ticket = prepare(&dispatch, &cat).expect("prepare succeeds");
        assert_eq!(ticket.deliverable, "RESULT");
        assert_eq!(ticket.verdict_file, "VERDICT");
        assert_eq!(ticket.budget, 30);
        assert_eq!(ticket.model, "fam/primary");
        assert_eq!(ticket.revision, tid("rev-primary").to_hex());
        assert_eq!(ticket.recipient, dispatch.target.lead);
        assert!(ticket.rule.starts_with(PLAN_V1_PREFIX));

        let choice = decode_plan_v1(&ticket.rule).expect("canonical selection");
        assert_eq!(choice.role, "build");
        assert_eq!(choice.person, tid("lead"));
        assert_eq!(choice.rule_revision, tid("rule-rev-1"));
        assert_eq!(choice.revision, tid("rev-primary"));
        assert_eq!(choice.selected.offer, "primary");
        assert_eq!(choice.route.route_name, "model.route.primary");
        assert_eq!(choice.auto, "primary");
        assert_eq!(choice.requested, None);
        assert_eq!(choice.effort.as_deref(), Some("high"));
        assert_eq!(choice.account, "acct-primary");
        assert_eq!(choice.maximum_ms, 30_000);
        assert_eq!(choice.at, Moment(10_000));
        assert_eq!(
            choice.skips,
            vec![
                (
                    "outside".into(),
                    Exclusion::Catalogue(PassedOver {
                        offer: "outside".into(),
                        why: Unable::OutsideAgent,
                    })
                ),
                ("no-acct".into(), Exclusion::Account),
            ]
        );
        assert!(dispatch_matches_ticket(&dispatch, &ticket));

        let mut modified = dispatch.clone();
        modified.offer = Some("primary".into());
        assert!(!dispatch_matches_ticket(&modified, &ticket));
    }

    #[test]
    fn prepare_rejects_invalid_and_ineligible() {
        let cat = sample_catalogue();
        let mut bad_effort = sample_dispatch();
        bad_effort.effort = Some("extreme".into());
        assert_eq!(prepare(&bad_effort, &cat), Err(Error::Invalid));

        let mut bad_retry = sample_dispatch();
        bad_retry.order.retry_on = vec![Name::new("gpu.lost")];
        assert_eq!(prepare(&bad_retry, &cat), Err(Error::Invalid));

        let mut no_inputs = sample_dispatch();
        no_inputs.inputs.clear();
        assert_eq!(prepare(&no_inputs, &cat), Err(Error::Invalid));

        let mut explicit_missing = sample_dispatch();
        explicit_missing.offer = Some("unknown".into());
        assert_eq!(prepare(&explicit_missing, &cat), Err(Error::Ineligible));

        let mut explicit_no_acct = sample_dispatch();
        explicit_no_acct.offer = Some("no-acct".into());
        assert_eq!(prepare(&explicit_no_acct, &cat), Err(Error::Ineligible));

        let mut free_cat = sample_catalogue();
        if let Ok(shown) = &mut free_cat.shown {
            shown.offers.able[1].paid = PaidBy::Free;
        }
        assert_eq!(
            prepare(&sample_dispatch(), &free_cat),
            Err(Error::Ineligible)
        );

        let mut cash_cat = sample_catalogue();
        if let Ok(facts) = &mut cash_cat.facts {
            facts.offers.get_mut("primary").unwrap().cost_micro_usd = 5;
        }
        let mut explicit_primary = sample_dispatch();
        explicit_primary.offer = Some("primary".into());
        assert_eq!(
            prepare(&explicit_primary, &cash_cat),
            Err(Error::Ineligible)
        );

        let no_facts = MockCatalogue {
            facts: Err(PlanRefusal::NoAnswer),
            shown: Err(PlanRefusal::NoAnswer),
        };
        assert_eq!(prepare(&sample_dispatch(), &no_facts), Err(Error::NoAnswer));
    }

    #[test]
    fn prepare_rejects_non_canonical_entry_and_input_paths() {
        let cat = sample_catalogue();
        let bad_paths = [
            "bin/worker/",
            "data/./in.txt",
            "data//in.txt",
            "data\\in.txt",
            "/abs",
            "../up",
            "a/../b",
            ".",
            "..",
            "",
            "   ",
            "data/\0in.txt",
            "data/\nin.txt",
            "data/\x7fin.txt",
        ];
        for bad in bad_paths {
            let mut bad_entry = sample_dispatch();
            bad_entry.entry = bad.into();
            assert_eq!(
                prepare(&bad_entry, &cat),
                Err(Error::Invalid),
                "entry {bad:?} must fail with Error::Invalid"
            );

            let mut bad_input = sample_dispatch();
            bad_input.inputs = vec![(bad.into(), file_hash(b"input"))];
            assert_eq!(
                prepare(&bad_input, &cat),
                Err(Error::Invalid),
                "input {bad:?} must fail with Error::Invalid"
            );
        }
    }

    #[test]
    fn prepare_skips_carried_paid_by_use_offer_with_cost_and_selects_plan() {
        let mut cat = sample_catalogue();
        if let Ok(facts) = &mut cat.facts {
            facts.roles = SettingValue::Map(BTreeMap::from([(
                "build.hard".into(),
                SettingValue::List(vec![
                    SettingValue::Text("use-carried".into()),
                    SettingValue::Text("outside".into()),
                    SettingValue::Text("no-acct".into()),
                    SettingValue::Text("primary".into()),
                    SettingValue::Text("backup".into()),
                ]),
            )]));
            facts.offers.insert(
                "use-carried".into(),
                OfferFacts {
                    account: String::new(),
                    revision: tid("rev-use-carried"),
                    gate_open: true,
                    allowed_needs: vec!["source".into()],
                    quota_left: 10,
                    model_room: 4,
                    family: "fam".into(),
                    reviewer: None,
                    subscription: None,
                    cost_micro_usd: 1,
                },
            );
        }
        if let Ok(shown) = &mut cat.shown {
            shown.offers.able.insert(
                0,
                OfferAble {
                    offer: "use-carried".into(),
                    model: "fam/use".into(),
                    provider: "prov-use".into(),
                    locality: Locality::ThirdParty,
                    paid: PaidBy::Use,
                },
            );
            shown.routes.insert(
                0,
                OfferRoute {
                    offer: "use-carried".into(),
                    route_name: route_name_of("use-carried"),
                    host: Some("use.invalid".into()),
                },
            );
        }
        let ticket = prepare(&sample_dispatch(), &cat).expect("prepare succeeds");
        let choice = decode_plan_v1(&ticket.rule).expect("canonical selection");
        assert_eq!(choice.auto, "primary");
        assert_eq!(choice.selected.offer, "primary");
        assert_eq!(
            choice.skips.first(),
            Some(&("use-carried".into(), Exclusion::Cost))
        );
    }

    proptest::proptest! {
        #[test]
        fn is_plain_rel_matches_canonical_segment_law(path in ".*") {
            let expected = !path.is_empty()
                && !path.trim().is_empty()
                && !path.starts_with('/')
                && !path.ends_with('/')
                && !path.contains('\\')
                && !path.chars().any(char::is_control)
                && path
                    .split('/')
                    .all(|seg| !seg.is_empty() && seg != "." && seg != "..");
            proptest::prop_assert_eq!(is_plain_rel(&path), expected);
        }
    }
}
