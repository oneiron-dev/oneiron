//! Detached one-step worker dispatch planning and frozen ticket preparation.

use core_base::Id;
use core_gate::types::ReadState;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_rows::scope::{Moment, Place};
use core_rows::store::View;
use pack_gpu_jobs::forms::{
    ApprovedOrder, Difficulty, DispatchSeen, JobTicket, PlaceArgs, ReturnPath, Wait, route_of,
};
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
    let hex_str = route_of(rule).strip_prefix(PLAN_V1_PREFIX)?;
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
        model: planned.selected.offer.model,
        revision: planned.selected.revision.to_hex(),
        rule,
        ..unplanned(dispatch, maximum_ms)
    })
}

/// The ticket of `dispatch` without what only a plan says: its model, that one's revision and the route are empty.
fn unplanned(dispatch: &Dispatch, maximum_ms: u64) -> JobTicket {
    JobTicket {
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
        model: String::new(),
        revision: String::new(),
        rule: String::new(),
        verdict_file: VERDICT_FILE.to_string(),
        recipient: dispatch.target.lead,
        order: dispatch.order.clone(),
    }
}

/// The order as the vault is told of it: every word that was approved, for its lead's submission to plan.
pub(crate) fn approved(dispatch: &Dispatch) -> ApprovedOrder {
    let maximum_ms = dispatch.order.cutoff_ms.unwrap_or_default();
    ApprovedOrder {
        ticket: unplanned(dispatch, maximum_ms),
        role: dispatch.role.clone(),
        effort: dispatch.effort.clone(),
        offer: dispatch.offer.clone(),
    }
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
fn wire_chat_servers_in_force(
    read: &ReadState,
) -> Option<core_pack_api::decls::setting::ValueInForce> {
    let key = &pack_model_routing::forms::WIRE_CHAT_SERVERS_KEY;
    let decl = read.tables.keys.require(key).ok()?;
    let in_force = core_setting::value_in_force(
        &read.snapshot,
        &read.tables.keys,
        key,
        &core_setting::ReadAt::vault(),
    )
    .ok()?;
    let mark = if read.folded.rooted {
        read.folded.setting.mark(key).unwrap_or(decl.set_by)
    } else {
        core_setting::mark_in_force(&read.snapshot, &read.tables.keys, key).ok()?
    };
    Some(core_pack_api::decls::setting::ValueInForce {
        key: key.clone(),
        value: in_force.value,
        source: in_force.source,
        standing: in_force.standing,
        mark: Some(mark),
    })
}

pub(crate) fn nearest_rows<T: Serialize + serde::de::DeserializeOwned>(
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

/// What a caller that pins one of `offers` has to know of it beside its name: the model's name at the far side, the
/// tokens its window takes, and the most it answers with (0: its row names none).
pub(crate) fn live_pins_from_view(
    view: &dyn View,
    place: Place,
    offers: &[String],
) -> BTreeMap<String, (String, u64, u64)> {
    let rows = nearest_rows::<OfferRow>(view, &model_kinds::OFFER, place, |r| r.name.clone());
    let models = nearest_rows::<Model>(view, &model_kinds::MODEL, place, |r| r.id.clone());
    offers
        .iter()
        .filter_map(|name| {
            let (_, offer) = rows.get(name)?;
            let (_, model) = models.get(&offer.model)?;
            let sizes = (model.context_tokens as u64, model.max_output_tokens as u64);
            Some((name.clone(), (offer.wire_model.clone(), sizes.0, sizes.1)))
        })
        .collect()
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
    if !core_gate::grant_authorizes_job(
        read,
        lead,
        ticket.target.grant,
        place,
        now,
        &pack_gpu_jobs::verbs::ORDER_AUTHORIZE,
    ) {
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
    } else if provider.filler.as_str() == pack_model_routing::forms::WIRE_CHAT_PACK
        && provider
            .host
            .as_deref()
            .is_some_and(pack_model_routing::forms::is_literal_loopback_endpoint)
    {
        let servers = wire_chat_servers_in_force(read);
        let route_name = pack_model_routing::forms::route_name_of(&offer.name);
        if pack_model_routing::forms::is_attested_wire_chat_loopback(
            &provider.filler,
            &provider.name,
            Some(route_name.as_str()),
            provider.host.as_deref(),
            &provider.base_path,
            provider.login.map(|l| (l.login, l.account)),
            servers.as_ref(),
        ) {
            Locality::OnDevice
        } else {
            Locality::ThirdParty
        }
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
    // The role was put on this machine alone since the ticket was frozen: its job starts at no other. A Setting that
    // does not stand settled keeps every role. A vault whose hub is still in force from before the key has no such
    // Setting, so none of its roles is kept.
    let local_only = &model_keys::LOCAL_ONLY;
    let kept = read.tables.keys.get(local_only).is_some()
        && core_gate::effective_setting_value(read, local_only, place, Some(lead))
            .is_none_or(|(value, _)| role_binding::kept_here(&value, &role_key));
    if kept && derived_locality != Locality::OnDevice {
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
pub(crate) mod tests {
    use super::*;
    use core_base::fingerprint::{Purpose, file_hash};
    use pack_gpu_jobs::forms::{LANE_V1, Limits, OrderClass, Wishes};
    use pack_model_routing::forms::{OffersAsked, OffersShown, OffersShownOnRoutes, Unable};
    use pack_model_routing::job_offer::LiveFacts;

    pub(crate) fn id(label: &str) -> Id {
        Id::of(Purpose::new("test.detached"), &[label.as_bytes()])
    }

    pub(crate) struct Offers {
        pub facts: Result<LiveFacts, PlanRefusal>,
        shown: Result<OffersShownOnRoutes, PlanRefusal>,
    }

    impl Catalogue for Offers {
        fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
            self.facts.clone()
        }
        fn offers(&self, _asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
            self.shown.clone()
        }
    }

    /// One job of the lead's for a worker, whose entry holds `entry` and whose one input holds `input`.
    pub(crate) fn dispatch() -> Dispatch {
        let (place, lead, task, given) = (
            Place::whole_world(id("world")),
            id("lead"),
            id("task"),
            id("dispatch"),
        );
        let request = id("request");
        let (carrier, room, grant) = (id("carrier"), id("room"), id("grant"));
        let limits = Limits {
            machines: vec![id("machine")],
            ..Limits::default()
        };
        Dispatch {
            ticket: id("ticket"),
            target: ReturnPath {
                place,
                lead,
                carrier,
                room,
                request,
                task,
                dispatch: given,
                attempt: None,
                grant,
            },
            assignment: DispatchSeen {
                task,
                place,
                given,
                by: lead,
                to: id("worker"),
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
                workload: id("workload"),
                request: None,
                cutoff_ms: Some(30_000),
                limits,
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(20_000)),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            deadline: Moment(60_000),
            unit: "second".into(),
        }
    }

    /// The offers of the role, in the order they are tried: one that is paid by its use, one of an outside agent, one with
    /// no account, and two on a plan.
    pub(crate) fn offers() -> Offers {
        let able = [
            ("by-use", PaidBy::Use, 1),
            ("no-account", PaidBy::Plan, 0),
            ("primary", PaidBy::Plan, 0),
            ("backup", PaidBy::Plan, 0),
        ];
        let facts = able.iter().map(|(name, _, cost)| {
            let on_a_plan = ["primary", "backup"].contains(name);
            let time = AccountTime {
                seconds_left: 600,
                in_use: 0,
                concurrent_cap: 2,
            };
            let facts = OfferFacts {
                account: if on_a_plan {
                    format!("account of {name}")
                } else {
                    String::new()
                },
                revision: id(name),
                gate_open: true,
                allowed_needs: vec!["source".into()],
                quota_left: 10,
                model_room: 4,
                family: "fam".into(),
                reviewer: None,
                subscription: on_a_plan.then_some(time),
                cost_micro_usd: *cost,
            };
            (name.to_string(), facts)
        });
        let order = ["by-use", "outside", "no-account", "primary", "backup"];
        let order = SettingValue::List(order.map(|name| SettingValue::Text(name.into())).into());
        let facts = LiveFacts {
            at: Moment(10_000),
            person: id("lead"),
            roles: SettingValue::Map(BTreeMap::from([("build.hard".into(), order)])),
            rule_revision: id("rule"),
            total_room: 16,
            reviewers: BTreeMap::new(),
            offers: facts.collect(),
        };
        let shown = able.iter().map(|(name, paid, _)| OfferAble {
            offer: name.to_string(),
            model: format!("fam/{name}"),
            provider: "provider".into(),
            locality: Locality::ThirdParty,
            paid: paid.clone(),
        });
        let routes = able.iter().map(|(name, ..)| OfferRoute {
            offer: name.to_string(),
            route_name: route_name_of(name),
            host: Some("a.invalid".into()),
        });
        let unable = vec![PassedOver {
            offer: "outside".into(),
            why: Unable::OutsideAgent,
        }];
        let offers = OffersShown {
            role: "build.hard".into(),
            able: shown.collect(),
            unable,
        };
        Offers {
            facts: Ok(facts),
            shown: Ok(OffersShownOnRoutes {
                offers,
                routes: routes.collect(),
            }),
        }
    }

    /// The ticket freezes the first offer that is on a plan with an account, and why each before it was passed over; a
    /// dispatch that differs is another one's.
    #[test]
    fn prepare_freezes_selection_and_matches_dispatch() {
        let dispatch = dispatch();
        let ticket = prepare(&dispatch, &offers()).unwrap();
        assert_eq!(
            (
                ticket.deliverable.as_str(),
                ticket.verdict_file.as_str(),
                ticket.budget
            ),
            ("RESULT", "VERDICT", 30)
        );
        assert_eq!(
            (ticket.model.as_str(), &ticket.revision),
            ("fam/primary", &id("primary").to_hex())
        );
        assert_eq!(ticket.recipient, dispatch.target.lead);
        let choice = decode_plan_v1(&ticket.rule).unwrap();
        assert_eq!(
            (choice.role.as_str(), choice.person, choice.rule_revision),
            ("build", id("lead"), id("rule"))
        );
        assert_eq!(
            (
                choice.selected.offer.as_str(),
                choice.auto.as_str(),
                choice.requested
            ),
            ("primary", "primary", None)
        );
        assert_eq!(
            (choice.route.route_name.as_str(), choice.account.as_str()),
            ("model.route.primary", "account of primary")
        );
        assert_eq!(
            (choice.effort.as_deref(), choice.maximum_ms, choice.at),
            (Some("high"), 30_000, Moment(10_000))
        );
        let outside = Exclusion::Catalogue(PassedOver {
            offer: "outside".into(),
            why: Unable::OutsideAgent,
        });
        let skips = [
            ("by-use", Exclusion::Cost),
            ("outside", outside),
            ("no-account", Exclusion::Account),
        ];
        assert_eq!(
            choice.skips,
            skips.map(|(offer, why)| (offer.to_owned(), why))
        );
        assert!(dispatch_matches_ticket(&dispatch, &ticket));
        let asked = Dispatch {
            offer: Some("primary".into()),
            ..dispatch
        };
        assert!(!dispatch_matches_ticket(&asked, &ticket));
    }

    /// The lane named behind a frozen plan changes nothing of the plan, and is none itself.
    #[test]
    fn a_lane_part_leaves_the_plan_as_it_was_frozen() {
        let dispatch = dispatch();
        let mut ticket = prepare(&dispatch, &offers()).expect("prepare succeeds");
        let frozen = decode_plan_v1(&ticket.rule).expect("canonical selection");
        let lane = format!("{LANE_V1}build:{}", id("admission epoch").to_hex());
        ticket.rule.push_str(&lane);
        assert_eq!(decode_plan_v1(&ticket.rule), Some(frozen));
        assert!(dispatch_matches_ticket(&dispatch, &ticket));
        assert_eq!(decode_plan_v1(&lane), None);
    }

    /// A dispatch that does not read, an offer asked for that cannot be paid by a plan, and a catalogue that does not answer
    /// each give no ticket.
    #[test]
    fn prepare_rejects_invalid_and_ineligible() {
        let changes: [(fn(&mut Dispatch, &mut Offers), Error); 8] = [
            (
                |dispatch, _| dispatch.effort = Some("extreme".into()),
                Error::Invalid,
            ),
            (
                |dispatch, _| dispatch.order.retry_on = vec![Name::new("gpu.lost")],
                Error::Invalid,
            ),
            (|dispatch, _| dispatch.inputs.clear(), Error::Invalid),
            (
                |dispatch, _| dispatch.offer = Some("unknown".into()),
                Error::Ineligible,
            ),
            (
                |dispatch, _| dispatch.offer = Some("no-account".into()),
                Error::Ineligible,
            ),
            (
                |_, offers| offers.shown.as_mut().unwrap().offers.able[2].paid = PaidBy::Free,
                Error::Ineligible,
            ),
            (
                |dispatch, offers| {
                    dispatch.offer = Some("primary".into());
                    offers
                        .facts
                        .as_mut()
                        .unwrap()
                        .offers
                        .get_mut("primary")
                        .unwrap()
                        .cost_micro_usd = 5;
                },
                Error::Ineligible,
            ),
            (
                |_, offers| offers.facts = Err(PlanRefusal::NoAnswer),
                Error::NoAnswer,
            ),
        ];
        for (nth, (change, why)) in changes.into_iter().enumerate() {
            let (mut dispatch, mut offers) = (dispatch(), offers());
            change(&mut dispatch, &mut offers);
            assert_eq!(prepare(&dispatch, &offers), Err(why), "{nth}");
        }
    }

    /// A path of a job is made of plain names below its folder.
    #[test]
    fn is_plain_rel_matches_canonical_segment_law() {
        for path in ["a", "data/in.txt", "a/b c/d"] {
            assert!(is_plain_rel(path), "{path}");
        }
        for path in [
            "", " ", "/a", "a/", "a//b", "a\\b", "a\nb", ".", "a/./b", "../a", "a/..",
        ] {
            assert!(!is_plain_rel(path), "{path}");
        }
    }
}
