//! Validation of `plan-v1:` detached CPU worker tickets and worker output manifests.
//! Keeps `pack-gpu-jobs` independent of `pack-model-routing` and `host-node` by mirroring
//! only the frozen postcard/stored-form wire shapes.

use super::Call;
use super::orders::{exact, workload_id_at};
use super::{encode, refuse};
use crate::forms::{Difficulty, JobTicket, NETWORK_NONE, WorkloadPin};
use crate::words;
use core_pack_api::base::fingerprint::{Id, file_hash};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::{SlotStanding, Value as SettingValue, ValueInForce};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::{ActInput, Answer, ContentHash, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const PLAN_V1_PREFIX: &str = "plan-v1:";
pub(super) const VERDICT_FILE: &str = "VERDICT";
pub(super) const COMPLETE_FILE: &str = "COMPLETE";
pub(super) const PRODUCT_MAX_BYTES: usize = 65_536;
pub(super) const COMPLETE_MAX_BYTES: usize = 4_096;
const VERDICT_MAX_BYTES: usize = 256;
const UNIT_SCOPE_FORM: Name = Name::new("linux-scope.form.unit");
const DETACHED_FACTS: Name = Name::new("gate.internal.detached_facts");
const MODEL_ROLES_KEY: Name = Name::new("model.roles");
const MODEL_OFFERS_VERB: Name = Name::new("model.offers");
const SETTING_READ_VERB: Name = Name::new("setting.read");

pub(super) fn is_plan_v1(rule: &str) -> bool {
    rule.starts_with(PLAN_V1_PREFIX)
}

fn invalid() -> Refusal {
    refuse(
        words::INVALID_BINDING,
        "no valid detached job plan binding here for this caller",
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireUnitSpec {
    entry: String,
    pin: ContentHash,
    inputs: Vec<(String, ContentHash)>,
    tasks: u32,
    grace_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum WireCallKind {
    Generate,
    Embed,
    Rerank,
    Tag,
    Score,
    Transcribe,
    Speak,
    Image,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum WireLocality {
    OnDevice,
    OwnServer,
    ThirdParty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum WirePaidBy {
    Use,
    Plan,
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum WireCooldownWhy {
    RateWindow,
    SpentWindow,
    SpentCredit,
    Unhealthy,
    Cleared,
    Recovered,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireFailureClass {
    RateLimited,
    QuotaSpent,
    ServerError,
    Timeout,
    NotSent,
    RouteRefused,
    Auth,
    SeatSignedOut,
    Empty,
    InvalidRequest,
    ContextExceeded,
    ContentFiltered,
    Unsupported,
    CutAfterSend,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireUnable {
    NotInCatalogue,
    KindNotServed,
    Cooling { until: Moment, why: WireCooldownWhy },
    NotReadyHere,
    OutsideCallersModels,
    Retired,
    Unpaid,
    Failed(WireFailureClass),
    PaidNotCarried,
    AnswerKept,
    OutsideAgent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WirePassedOver {
    offer: String,
    why: WireUnable,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOfferAble {
    offer: String,
    model: String,
    provider: String,
    locality: WireLocality,
    paid: WirePaidBy,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOfferRoute {
    offer: String,
    route_name: String,
    host: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireExclusion {
    Catalogue(WirePassedOver),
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
pub(super) struct WireSelection {
    role: String,
    person: Id,
    rule_revision: Id,
    revision: Id,
    skips: Vec<(String, WireExclusion)>,
    selected: WireOfferAble,
    route: WireOfferRoute,
    auto: String,
    requested: Option<String>,
    effort: Option<String>,
    account: String,
    maximum_ms: u64,
    at: Moment,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireBind {
    Role(String),
    Purpose(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOffersAsked {
    bind: WireBind,
    kind: WireCallKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOffersShown {
    role: String,
    able: Vec<WireOfferAble>,
    unable: Vec<WirePassedOver>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOffersShownOnRoutes {
    offers: WireOffersShown,
    routes: Vec<WireOfferRoute>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireLoginHandle {
    login: Id,
    account: Id,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct WireCacheWindows {
    warm_secs: u64,
    long_warm_secs: u64,
    blocks: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireProvider {
    name: String,
    filler: Name,
    locality: WireLocality,
    host: Option<String>,
    base_path: String,
    login: Option<WireLoginHandle>,
    codecs: BTreeMap<WireCallKind, String>,
    requests_a_minute: u64,
    cache: WireCacheWindows,
    prepaid: bool,
    sends_output_cap: bool,
    max_output_tokens: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct WirePrices {
    input: u64,
    output: u64,
    cache_read: u64,
    cache_write: u64,
    image: u64,
    audio_in_second: u64,
    audio_out_second: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireScored {
    name: String,
    milli: i64,
    source: String,
    date: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WireModelAbility {
    Streaming,
    ToolCalling,
    ToolResults,
    JsonResponse,
    Reasoning,
    Prefill,
    ReasoningHistory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireModel {
    id: String,
    kinds: Vec<WireCallKind>,
    takes_images: bool,
    takes_audio: bool,
    context_tokens: u64,
    max_output_tokens: u64,
    prices: WirePrices,
    descriptions: [String; 4],
    scores: Vec<WireScored>,
    retires_at: Option<Moment>,
    abilities: Vec<WireModelAbility>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireOfferRow {
    name: String,
    model: String,
    provider: String,
    wire_model: String,
    kinds: Vec<WireCallKind>,
    paid: WirePaidBy,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    outside_agent: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireCooldown {
    offer: String,
    until: Moment,
    why: WireCooldownWhy,
    strikes: u32,
    answers: u32,
    first_answer_at: Option<Moment>,
    probe_since: Option<Moment>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireModelHere {
    model: String,
    ready: bool,
    kinds: Vec<WireCallKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct WireHere {
    filler: Name,
    models: Vec<WireModelHere>,
    seen_at: Moment,
    serve_keeps_no_answer: bool,
}

type DetachedFactsReply = (
    bool,
    Option<SettingValue>,
    Option<Id>,
    Vec<String>,
    Vec<(Place, Id, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<(Place, Vec<u8>)>,
    Vec<Vec<u8>>,
);

fn is_plain_rel(path: &str) -> bool {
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

fn difficulty_str(d: &Difficulty) -> &'static str {
    match d {
        Difficulty::Easy => "easy",
        Difficulty::Medium => "medium",
        Difficulty::Hard => "hard",
        Difficulty::Hardest => "hardest",
    }
}

fn valid_deliverable(name: &str) -> bool {
    matches!(name, "RESULT" | "REVIEW" | "IDEAS")
}

fn valid_effort(effort: &Option<String>) -> bool {
    match effort.as_deref() {
        None => true,
        Some("light" | "medium" | "high" | "xhigh" | "max") => true,
        Some(_) => false,
    }
}

fn route_name_of(offer: &str) -> String {
    Name::parse(&format!("model.route.{offer}"))
        .map(|n| n.as_str().to_string())
        .unwrap_or_default()
}

pub(super) fn decode_selection(rule: &str) -> Result<WireSelection, Refusal> {
    let hex_str = rule.strip_prefix(PLAN_V1_PREFIX).ok_or_else(invalid)?;
    if hex_str.is_empty()
        || !hex_str.len().is_multiple_of(2)
        || !hex_str
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(invalid());
    }
    let bytes = hex::decode_vec(hex_str).ok_or_else(invalid)?;
    let selection: WireSelection = exact(&bytes)?;
    if encode(&selection) != bytes {
        return Err(invalid());
    }
    Ok(selection)
}

fn check_selection_shape(ticket: &JobTicket, choice: &WireSelection) -> Result<(), Refusal> {
    if choice.role.trim().is_empty()
        || choice.person != ticket.target.lead
        || choice.selected.paid != WirePaidBy::Plan
        || choice.selected.offer.trim().is_empty()
        || choice.selected.model.trim().is_empty()
        || choice.selected.provider.trim().is_empty()
        || choice.route.offer != choice.selected.offer
        || choice.route.route_name != route_name_of(&choice.selected.offer)
        || choice.auto.trim().is_empty()
        || !valid_effort(&choice.effort)
        || choice.account.trim().is_empty()
        || choice.maximum_ms == 0
        || ticket.order.cutoff_ms != Some(choice.maximum_ms)
        || ticket.budget != choice.maximum_ms.div_ceil(1_000)
        || ticket.model != choice.selected.model
        || ticket.revision != choice.revision.to_hex()
        || !valid_deliverable(&ticket.deliverable)
        || ticket.verdict_file != VERDICT_FILE
        || ticket.recipient != ticket.target.lead
    {
        return Err(invalid());
    }
    if let Some(req) = &choice.requested {
        if req != &choice.selected.offer {
            return Err(invalid());
        }
    } else if choice.selected.offer != choice.auto {
        return Err(invalid());
    }
    // H8 CPU PlaceArgs bounds.
    let order = &ticket.order;
    if order.output_to != Some(ticket.target.request)
        || order.limits.machines.len() != 1
        || !order.limits.devices.is_empty()
        || order
            .wishes
            .machine
            .is_some_and(|m| m != order.limits.machines[0])
        || order.rent_from.is_some()
        || !order.retry_on.is_empty()
    {
        return Err(invalid());
    }
    if let Some(req) = &order.request
        && (!req.devices.is_empty()
            || !req.tools.is_empty()
            || req.threads == 0
            || req.memory_mib == 0
            || req.disk_mib == 0)
    {
        return Err(invalid());
    }
    Ok(())
}

/// Validates a `plan-v1:` detached CPU worker's `WorkloadPin` against the ticket.
pub(super) fn pin_agrees_plan_v1(call: &Call, ticket: &JobTicket, pin: &WorkloadPin) -> bool {
    let Ok(selection) = decode_selection(&ticket.rule) else {
        return false;
    };
    if check_selection_shape(ticket, &selection).is_err() {
        return false;
    }
    if pin.scope_form != UNIT_SCOPE_FORM
        || pin.network != NETWORK_NONE
        || !pin.request.devices.is_empty()
        || !pin.request.tools.is_empty()
        || pin.request.threads == 0
        || pin.request.memory_mib == 0
        || pin.request.disk_mib == 0
        || workload_id_at(&call.cx.place, pin) != ticket.order.workload
    {
        return false;
    }
    let expected_outputs = [ticket.deliverable.as_str(), VERDICT_FILE, COMPLETE_FILE];
    if pin.outputs.len() != expected_outputs.len()
        || pin
            .outputs
            .iter()
            .zip(expected_outputs.iter())
            .any(|(got, want)| got != want)
    {
        return false;
    }
    let Ok(spec) = exact::<WireUnitSpec>(&pin.spec) else {
        return false;
    };
    if encode(&spec) != pin.spec
        || spec.tasks == 0
        || spec.grace_ms == 0
        || spec.entry != ticket.entry
        || !is_plain_rel(&spec.entry)
        || spec.inputs.len() != ticket.inputs.len()
        || ticket.inputs.is_empty()
    {
        return false;
    }
    let mut seen = BTreeSet::new();
    seen.insert(spec.entry.as_str());
    for ((spec_name, spec_hash), (ticket_name, ticket_hash)) in
        spec.inputs.iter().zip(ticket.inputs.iter())
    {
        if spec_name != ticket_name
            || spec_hash.0 != *ticket_hash
            || !is_plain_rel(spec_name)
            || !seen.insert(spec_name.as_str())
        {
            return false;
        }
    }
    let mut expected_args = Vec::with_capacity(1 + 2 * ticket.inputs.len());
    expected_args.push(ticket.entry.clone());
    for (name, hash) in &ticket.inputs {
        expected_args.push(name.clone());
        expected_args.push(hex::encode(hash));
    }
    pin.args == expected_args
}

fn call_verb(call: &Call, verb: &Name, args: Vec<u8>) -> InnerCall {
    let frame = ActInput {
        args,
        ..Default::default()
    }
    .encode();
    call.core.call_verb(verb, &frame)
}

fn role_list(roles: &SettingValue, key: &str) -> Result<Vec<String>, Refusal> {
    let list = roles
        .as_map()
        .and_then(|m| m.get(key))
        .and_then(SettingValue::as_list)
        .filter(|l| !l.is_empty())
        .ok_or_else(invalid)?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::with_capacity(list.len());
    for v in list {
        let name = v
            .as_text()
            .filter(|s| !s.is_empty() && seen.insert(*s))
            .ok_or_else(invalid)?;
        out.push(name.to_string());
    }
    Ok(out)
}

fn nearest_offers(rows: Vec<(Place, Id, Vec<u8>)>) -> BTreeMap<String, (Id, WireOfferRow)> {
    let mut map: BTreeMap<String, (Place, Id, WireOfferRow)> = BTreeMap::new();
    for (place, ver, body) in rows {
        let Ok(val) = form::decode::<WireOfferRow>(&body) else {
            continue;
        };
        if map
            .get(&val.name)
            .is_none_or(|(known, _, _)| place.is_inside(known))
        {
            map.insert(val.name.clone(), (place, ver, val));
        }
    }
    map.into_iter()
        .map(|(k, (_, ver, val))| (k, (ver, val)))
        .collect()
}

fn nearest_by_name<T: Serialize + serde::de::DeserializeOwned>(
    rows: Vec<(Place, Vec<u8>)>,
    name_of: impl Fn(&T) -> String,
) -> BTreeMap<String, T> {
    let mut map: BTreeMap<String, (Place, T)> = BTreeMap::new();
    for (place, body) in rows {
        let Ok(val) = form::decode::<T>(&body) else {
            continue;
        };
        let name = name_of(&val);
        if map
            .get(&name)
            .is_none_or(|(known, _)| place.is_inside(known))
        {
            map.insert(name, (place, val));
        }
    }
    map.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

fn fetch_detached_facts(call: &Call, ticket: &JobTicket) -> Result<DetachedFactsReply, Refusal> {
    let args = encode(&(ticket.target.lead, ticket.target.grant, ticket.target.place));
    match call_verb(call, &DETACHED_FACTS, args) {
        InnerCall::Done(bytes) => exact(&bytes),
        _ => Err(invalid()),
    }
}

/// Full anti-forgery verification of a `plan-v1:` ticket during `gpu.order.authorize`.
/// Rejects forged or altered `plan-v1:` data even when submitted directly to the Gate.
pub(super) fn verify_authorize_plan_v1(
    call: &Call,
    ticket: &JobTicket,
) -> Result<Option<Answer>, Refusal> {
    let selection = decode_selection(&ticket.rule)?;
    check_selection_shape(ticket, &selection)?;
    if selection.at > call.cx.at {
        return Err(invalid());
    }

    // 1. Live caller-bound `setting.read("model.roles")` through the Gate.
    let vif: ValueInForce = match call_verb(call, &SETTING_READ_VERB, encode(&MODEL_ROLES_KEY)) {
        InnerCall::Done(bytes) => exact(&bytes)?,
        InnerCall::Held(held) => return Ok(Some(Answer::waiting_on(held))),
        InnerCall::Refused(r) => return Err(r),
        _ => return Err(invalid()),
    };
    if vif.key != MODEL_ROLES_KEY || vif.standing != SlotStanding::Settled {
        return Err(invalid());
    }
    let role_key = format!("{}.{}", selection.role, difficulty_str(&ticket.difficulty));
    let names = role_list(&vif.value, &role_key)?;

    // 2. Live caller-bound `model.offers` through the Gate.
    let asked = WireOffersAsked {
        bind: WireBind::Role(role_key.clone()),
        kind: WireCallKind::Generate,
    };
    let shown: WireOffersShownOnRoutes = match call_verb(call, &MODEL_OFFERS_VERB, encode(&asked)) {
        InnerCall::Done(bytes) => exact(&bytes)?,
        InnerCall::Held(held) => return Ok(Some(Answer::waiting_on(held))),
        InnerCall::Refused(r) => return Err(r),
        _ => return Err(invalid()),
    };
    if shown.offers.role != role_key {
        return Err(invalid());
    }

    // 3. Narrow read-only Gate facts for revision, rule_revision, and provider account binding.
    let (
        grant_stands,
        _roles_val,
        rule_revision,
        _agent_models,
        offer_rows,
        provider_rows,
        model_rows,
        _cooldown_rows,
        _here_rows,
    ) = fetch_detached_facts(call, ticket)?;
    if !grant_stands || rule_revision != Some(selection.rule_revision) {
        return Err(invalid());
    }

    let offers = nearest_offers(offer_rows);
    let providers = nearest_by_name::<WireProvider>(provider_rows, |p| p.name.clone());
    let models = nearest_by_name::<WireModel>(model_rows, |m| m.id.clone());

    verify_plan_bindings(&selection, &names, &shown, &offers, &providers, &models)?;
    Ok(None)
}

fn verify_plan_bindings(
    selection: &WireSelection,
    names: &[String],
    shown: &WireOffersShownOnRoutes,
    offers: &BTreeMap<String, (Id, WireOfferRow)>,
    providers: &BTreeMap<String, WireProvider>,
    models: &BTreeMap<String, WireModel>,
) -> Result<(), Refusal> {
    // Recompute the exact expected skips and auto/selected bindings from live state.
    let mut expected_skips: Vec<(String, WireExclusion)> = Vec::new();
    let mut expected_auto: Option<String> = None;
    let mut selected_verified: Option<(WireOfferAble, WireOfferRoute, Id, String)> = None;

    for name in names {
        if let Some(passed) = shown.offers.unable.iter().find(|p| p.offer == *name) {
            expected_skips.push((name.clone(), WireExclusion::Catalogue(passed.clone())));
            continue;
        }
        let able_matches: Vec<&WireOfferAble> = shown
            .offers
            .able
            .iter()
            .filter(|o| o.offer == *name)
            .collect();
        let route_matches: Vec<&WireOfferRoute> =
            shown.routes.iter().filter(|r| r.offer == *name).collect();
        let (Some(able), Some(route)) = (
            (able_matches.len() == 1).then(|| able_matches[0]),
            (route_matches.len() == 1).then(|| route_matches[0]),
        ) else {
            expected_skips.push((name.clone(), WireExclusion::Missing));
            continue;
        };
        let Some((offer_ver, offer_row)) = offers.get(name) else {
            expected_skips.push((name.clone(), WireExclusion::Missing));
            continue;
        };
        let Some(provider) = providers.get(&offer_row.provider) else {
            expected_skips.push((name.clone(), WireExclusion::Missing));
            continue;
        };
        let Some(model) = models.get(&offer_row.model) else {
            expected_skips.push((name.clone(), WireExclusion::Missing));
            continue;
        };
        let account = provider
            .login
            .map(|l| l.account.to_hex())
            .unwrap_or_default();
        if able.paid == WirePaidBy::Plan
            && (offer_row.paid != WirePaidBy::Plan || account.is_empty())
        {
            expected_skips.push((name.clone(), WireExclusion::Account));
            continue;
        }
        let cost_micro_usd = match able.paid {
            WirePaidBy::Use => model.prices.input.max(model.prices.output).max(1),
            WirePaidBy::Plan | WirePaidBy::Free => match offer_row.paid {
                WirePaidBy::Use => model.prices.input.max(model.prices.output).max(1),
                WirePaidBy::Plan | WirePaidBy::Free => 0,
            },
        };
        if cost_micro_usd > 0 {
            expected_skips.push((name.clone(), WireExclusion::Cost));
            continue;
        }
        if expected_auto.is_none() {
            expected_auto = Some(name.clone());
        }
        if *name == selection.selected.offer {
            selected_verified = Some((able.clone(), route.clone(), *offer_ver, account));
        }
    }

    let Some(auto_name) = expected_auto else {
        return Err(invalid());
    };
    let Some((able, route, offer_ver, account)) = selected_verified else {
        return Err(invalid());
    };
    if selection.auto != auto_name
        || selection.skips != expected_skips
        || selection.selected != able
        || selection.route != route
        || selection.revision != offer_ver
        || selection.account != account
    {
        return Err(invalid());
    }
    Ok(())
}

fn list_admits(listed: &[String], model: &str) -> bool {
    listed.is_empty()
        || listed.iter().any(|entry| {
            entry == model
                || (!entry.contains('@')
                    && model
                        .strip_prefix(entry.as_str())
                        .is_some_and(|rest| rest.starts_with('@')))
        })
}

fn is_resting_cooldown(rows: Vec<(Place, Vec<u8>)>, offer: &str, now: Moment) -> bool {
    let mut best: Option<WireCooldown> = None;
    for (_, body) in rows {
        let Ok(cd) = form::decode::<WireCooldown>(&body) else {
            continue;
        };
        if cd.offer != offer {
            continue;
        }
        let better = match &best {
            None => true,
            Some(cur) => {
                cd.until > cur.until
                    || (cd.until == cur.until
                        && matches!(
                            cd.why,
                            WireCooldownWhy::Cleared | WireCooldownWhy::Recovered
                        ))
            }
        };
        if better {
            best = Some(cd);
        }
    }
    best.is_some_and(|cd| {
        !matches!(
            cd.why,
            WireCooldownWhy::Cleared | WireCooldownWhy::Recovered
        ) && cd.until > now
    })
}

/// Live re-validation of a frozen `plan-v1:` ticket during `gpu.order.place_bound` (called by
/// the narrow carrier after lead exit). Reordering still-eligible offers alone cannot change or
/// invalidate the frozen selection; revoked grants, removed/altered offers, missing accounts,
/// retired models, cooldowns, or provider changes are refused without choosing a substitute.
pub(super) fn verify_place_bound_plan_v1(call: &Call, ticket: &JobTicket) -> Result<(), Refusal> {
    let selection = decode_selection(&ticket.rule)?;
    check_selection_shape(ticket, &selection)?;

    let (
        grant_stands,
        roles_val,
        _rule_revision,
        agent_models,
        offer_rows,
        provider_rows,
        model_rows,
        cooldown_rows,
        here_rows,
    ) = fetch_detached_facts(call, ticket)?;
    if !grant_stands {
        return Err(invalid());
    }
    let Some(roles_val) = roles_val else {
        return Err(invalid());
    };
    let role_key = format!("{}.{}", selection.role, difficulty_str(&ticket.difficulty));
    let listed = role_list(&roles_val, &role_key)?;
    if !listed.contains(&selection.selected.offer) {
        return Err(invalid());
    }

    let offers = nearest_offers(offer_rows);
    let providers = nearest_by_name::<WireProvider>(provider_rows, |p| p.name.clone());
    let models = nearest_by_name::<WireModel>(model_rows, |m| m.id.clone());

    let Some((offer_ver, offer)) = offers.get(&selection.selected.offer) else {
        return Err(invalid());
    };
    if *offer_ver != selection.revision
        || offer.paid != WirePaidBy::Plan
        || offer.outside_agent
        || offer.model != selection.selected.model
        || offer.provider != selection.selected.provider
        || !offer.kinds.contains(&WireCallKind::Generate)
    {
        return Err(invalid());
    }

    let Some(provider) = providers.get(&offer.provider) else {
        return Err(invalid());
    };
    let derived_locality = if provider.host.is_none() {
        WireLocality::OnDevice
    } else {
        WireLocality::ThirdParty
    };
    if !provider.codecs.contains_key(&WireCallKind::Generate)
        || provider.host != selection.route.host
        || derived_locality != selection.selected.locality
        || provider.login.map(|l| l.account.to_hex()).as_deref() != Some(selection.account.as_str())
    {
        return Err(invalid());
    }

    let Some(model) = models.get(&offer.model) else {
        return Err(invalid());
    };
    if !model.kinds.contains(&WireCallKind::Generate)
        || model
            .retires_at
            .is_some_and(|retires| retires <= call.cx.at)
    {
        return Err(invalid());
    }

    if provider.host.is_none() {
        let mut latest: BTreeMap<Name, WireHere> = BTreeMap::new();
        for body in here_rows {
            if let Ok(h) = form::decode::<WireHere>(&body)
                && latest
                    .get(&h.filler)
                    .is_none_or(|known| known.seen_at < h.seen_at)
            {
                latest.insert(h.filler.clone(), h);
            }
        }
        let ready = latest.get(&provider.filler).is_some_and(|h| {
            h.models.iter().any(|m| {
                m.model == offer.wire_model && m.ready && m.kinds.contains(&WireCallKind::Generate)
            })
        });
        if !ready {
            return Err(invalid());
        }
    }

    if !list_admits(&agent_models, &offer.model) {
        return Err(invalid());
    }
    if is_resting_cooldown(cooldown_rows, &offer.name, call.cx.at) {
        return Err(invalid());
    }
    Ok(())
}

// ---- Worker output validation (without serde_json in pack-gpu-jobs) ----

#[derive(Debug, PartialEq, Eq)]
pub(super) struct ParsedCompletion {
    pub ticket: Id,
    pub product: String,
    pub digest: [u8; 32],
    pub reported_model: String,
}

pub(super) fn validate_verdict_bytes(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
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

fn product_to_deliverable(product: &str) -> Option<&'static str> {
    match product {
        "Result" => Some("RESULT"),
        "Review" => Some("REVIEW"),
        "Ideas" => Some("IDEAS"),
        _ => None,
    }
}

/// Validates `[deliverable, VERDICT, COMPLETE]` bytes against the bound ticket.
/// Returns the verified `reported_model` on success, or `None` on any violation.
pub(super) fn verify_worker_output_bytes(
    ticket: &JobTicket,
    product_bytes: &[u8],
    verdict_bytes: &[u8],
    complete_bytes: &[u8],
) -> Option<String> {
    if product_bytes.len() > PRODUCT_MAX_BYTES || std::str::from_utf8(product_bytes).is_err() {
        return None;
    }
    validate_verdict_bytes(verdict_bytes)?;
    let completion = parse_completion_json(complete_bytes)?;
    if completion.ticket != ticket.ticket
        || product_to_deliverable(&completion.product) != Some(ticket.deliverable.as_str())
        || completion.digest != file_hash(product_bytes)
        || completion.reported_model.trim().is_empty()
    {
        return None;
    }
    Some(completion.reported_model)
}

struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn eat(&mut self, ch: u8) -> Option<()> {
        self.skip_ws();
        if self.peek() == Some(ch) {
            self.pos += 1;
            Some(())
        } else {
            None
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            self.pos += 1;
            match b {
                b'"' => return Some(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\x08'),
                        b'f' => out.push('\x0c'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            if (0xD800..=0xDBFF).contains(&code) {
                                if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                    return None;
                                }
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if !(0xDC00..=0xDFFF).contains(&low) {
                                    return None;
                                }
                                let cp = 0x10000
                                    + (((u32::from(code) - 0xD800) << 10)
                                        | (u32::from(low) - 0xDC00));
                                out.push(char::from_u32(cp)?);
                            } else {
                                out.push(char::from_u32(u32::from(code))?);
                            }
                        }
                        _ => return None,
                    }
                }
                0x00..=0x1F => return None,
                _ => {
                    let start = self.pos - 1;
                    let s = std::str::from_utf8(&self.bytes[start..]).ok()?;
                    let ch = s.chars().next()?;
                    self.pos = start + ch.len_utf8();
                    out.push(ch);
                }
            }
        }
        None
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let slice = self.bytes.get(self.pos..self.pos + 4)?;
        let s = std::str::from_utf8(slice).ok()?;
        let val = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_u8(&mut self) -> Option<u8> {
        self.skip_ws();
        let start = self.pos;
        while let Some(&b) = self.bytes.get(self.pos) {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        let slice = &self.bytes[start..self.pos];
        if slice.is_empty() || (slice.len() > 1 && slice[0] == b'0') {
            return None;
        }
        std::str::from_utf8(slice).ok()?.parse::<u8>().ok()
    }

    fn parse_digest(&mut self) -> Option<[u8; 32]> {
        self.eat(b'[')?;
        let mut out = [0u8; 32];
        for (i, slot) in out.iter_mut().enumerate() {
            if i > 0 {
                self.eat(b',')?;
            }
            *slot = self.parse_u8()?;
        }
        self.eat(b']')?;
        Some(out)
    }
}

pub(super) fn parse_completion_json(bytes: &[u8]) -> Option<ParsedCompletion> {
    if bytes.is_empty() || bytes.len() > COMPLETE_MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut cur = JsonCursor::new(text);
    cur.eat(b'{')?;
    let mut ticket: Option<Id> = None;
    let mut product: Option<String> = None;
    let mut digest: Option<[u8; 32]> = None;
    let mut reported_model: Option<String> = None;
    let mut first = true;
    loop {
        cur.skip_ws();
        if cur.peek() == Some(b'}') {
            cur.pos += 1;
            break;
        }
        if !first {
            cur.eat(b',')?;
        }
        first = false;
        let key = cur.parse_string()?;
        cur.eat(b':')?;
        match key.as_str() {
            "ticket" if ticket.is_none() => {
                let s = cur.parse_string()?;
                let raw = hex::decode::<33>(&s)?;
                ticket = Some(Id::from_stored(&raw)?);
            }
            "product" if product.is_none() => {
                let s = cur.parse_string()?;
                product_to_deliverable(&s)?;
                product = Some(s);
            }
            "digest" if digest.is_none() => {
                digest = Some(cur.parse_digest()?);
            }
            "reported_model" if reported_model.is_none() => {
                let s = cur.parse_string()?;
                if s.trim().is_empty() {
                    return None;
                }
                reported_model = Some(s);
            }
            _ => return None,
        }
    }
    cur.skip_ws();
    if cur.pos != cur.bytes.len() {
        return None;
    }
    Some(ParsedCompletion {
        ticket: ticket?,
        product: product?,
        digest: digest?,
        reported_model: reported_model?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    #[test]
    fn parse_completion_json_strict() {
        let id = Id::of(Purpose::new("test.gpu.detached"), &[b"t1"]);
        let digest = file_hash(b"hello world");
        let digest_nums: Vec<String> = digest.iter().map(|b| b.to_string()).collect();
        let json = format!(
            "{{\"ticket\":\"{}\",\"product\":\"Result\",\"digest\":[{}],\"reported_model\":\"fam/m1\"}}",
            id.to_hex(),
            digest_nums.join(",")
        );
        let parsed = parse_completion_json(json.as_bytes()).expect("valid completion");
        assert_eq!(parsed.ticket, id);
        assert_eq!(parsed.product, "Result");
        assert_eq!(parsed.digest, digest);
        assert_eq!(parsed.reported_model, "fam/m1");

        // Extra trailing token rejected
        let trailing = format!("{json} {{}}");
        assert!(parse_completion_json(trailing.as_bytes()).is_none());

        // Blank reported_model rejected
        let blank = format!(
            "{{\"ticket\":\"{}\",\"product\":\"Review\",\"digest\":[{}],\"reported_model\":\"   \"}}",
            id.to_hex(),
            digest_nums.join(",")
        );
        assert!(parse_completion_json(blank.as_bytes()).is_none());
    }

    #[test]
    fn is_plain_rel_rejects_non_canonical_and_control_paths() {
        for valid in [
            "bin/worker",
            "data/in.txt",
            "worker",
            "data/.hidden",
            "a/b/c.txt",
        ] {
            assert!(is_plain_rel(valid), "expected valid: {valid:?}");
        }
        for invalid in [
            "",
            "   ",
            "/abs",
            "bin/worker/",
            "data/./in.txt",
            "data//in.txt",
            "data\\in.txt",
            "../up",
            "a/../b",
            ".",
            "..",
            "data/\0in.txt",
            "data/\nin.txt",
            "data/\x7fin.txt",
        ] {
            assert!(!is_plain_rel(invalid), "expected invalid: {invalid:?}");
        }
    }

    #[test]
    fn verify_plan_bindings_excludes_carried_paid_by_use_as_cost() {
        let tid = |label: &str| Id::of(Purpose::new("test.gpu.detached.plan"), &[label.as_bytes()]);
        let acct_plan = tid("acct-plan");
        let rev_use = tid("rev-use");
        let rev_plan = tid("rev-plan");

        let mk_provider = |name: &str, host: &str, account: Option<Id>| WireProvider {
            name: name.into(),
            filler: Name::new("wire_chat"),
            locality: WireLocality::ThirdParty,
            host: Some(host.into()),
            base_path: "/v1".into(),
            login: account.map(|a| WireLoginHandle {
                login: tid(name),
                account: a,
            }),
            codecs: BTreeMap::from([(WireCallKind::Generate, "openai.chat".into())]),
            requests_a_minute: 0,
            cache: WireCacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        let mk_model = |id: &str, input: u64, output: u64| WireModel {
            id: id.into(),
            kinds: vec![WireCallKind::Generate],
            takes_images: false,
            takes_audio: false,
            context_tokens: 32_768,
            max_output_tokens: 4_096,
            prices: WirePrices {
                input,
                output,
                ..WirePrices::default()
            },
            descriptions: [id.into(), String::new(), String::new(), String::new()],
            scores: vec![],
            retires_at: None,
            abilities: vec![],
        };

        let names = vec!["offer-use".to_string(), "offer-plan".to_string()];
        let able_use = WireOfferAble {
            offer: "offer-use".into(),
            model: "fam/use".into(),
            provider: "prov-use".into(),
            locality: WireLocality::ThirdParty,
            paid: WirePaidBy::Use,
        };
        let able_plan = WireOfferAble {
            offer: "offer-plan".into(),
            model: "fam/plan".into(),
            provider: "prov-plan".into(),
            locality: WireLocality::ThirdParty,
            paid: WirePaidBy::Plan,
        };
        let route_use = WireOfferRoute {
            offer: "offer-use".into(),
            route_name: route_name_of("offer-use"),
            host: Some("use.invalid".into()),
        };
        let route_plan = WireOfferRoute {
            offer: "offer-plan".into(),
            route_name: route_name_of("offer-plan"),
            host: Some("plan.invalid".into()),
        };
        let shown = WireOffersShownOnRoutes {
            offers: WireOffersShown {
                role: "build.hard".into(),
                able: vec![able_use.clone(), able_plan.clone()],
                unable: vec![],
            },
            routes: vec![route_use.clone(), route_plan.clone()],
        };
        let offers = BTreeMap::from([
            (
                "offer-use".into(),
                (
                    rev_use,
                    WireOfferRow {
                        name: "offer-use".into(),
                        model: "fam/use".into(),
                        provider: "prov-use".into(),
                        wire_model: "use".into(),
                        kinds: vec![WireCallKind::Generate],
                        paid: WirePaidBy::Use,
                        outside_agent: false,
                    },
                ),
            ),
            (
                "offer-plan".into(),
                (
                    rev_plan,
                    WireOfferRow {
                        name: "offer-plan".into(),
                        model: "fam/plan".into(),
                        provider: "prov-plan".into(),
                        wire_model: "plan".into(),
                        kinds: vec![WireCallKind::Generate],
                        paid: WirePaidBy::Plan,
                        outside_agent: false,
                    },
                ),
            ),
        ]);
        let providers = BTreeMap::from([
            (
                "prov-use".into(),
                mk_provider("prov-use", "use.invalid", None),
            ),
            (
                "prov-plan".into(),
                mk_provider("prov-plan", "plan.invalid", Some(acct_plan)),
            ),
        ]);
        let models = BTreeMap::from([
            ("fam/use".into(), mk_model("fam/use", 0, 0)),
            ("fam/plan".into(), mk_model("fam/plan", 0, 0)),
        ]);

        let valid = WireSelection {
            role: "build".into(),
            person: tid("lead"),
            rule_revision: tid("rule-rev"),
            revision: rev_plan,
            skips: vec![("offer-use".into(), WireExclusion::Cost)],
            selected: able_plan.clone(),
            route: route_plan.clone(),
            auto: "offer-plan".into(),
            requested: None,
            effort: Some("high".into()),
            account: acct_plan.to_hex(),
            maximum_ms: 8_000,
            at: Moment(10_000),
        };
        verify_plan_bindings(&valid, &names, &shown, &offers, &providers, &models)
            .expect("legitimate plan skipping carried PaidBy::Use as Cost succeeds");

        // Even when prov-use carries a login and non-zero prices, PaidBy::Use skips with Cost.
        let mut providers_with_login = providers.clone();
        providers_with_login.insert(
            "prov-use".into(),
            mk_provider("prov-use", "use.invalid", Some(tid("acct-use"))),
        );
        let mut priced_models = models.clone();
        priced_models.insert("fam/use".into(), mk_model("fam/use", 500, 1_500));
        verify_plan_bindings(
            &valid,
            &names,
            &shown,
            &offers,
            &providers_with_login,
            &priced_models,
        )
        .expect("priced PaidBy::Use with login still skips as Cost");

        // Forged selection omitting Cost skip and claiming auto == offer-use is refused.
        let mut forged_auto_use = valid.clone();
        forged_auto_use.skips.clear();
        forged_auto_use.auto = "offer-use".into();
        forged_auto_use.requested = Some("offer-plan".into());
        let err = verify_plan_bindings(
            &forged_auto_use,
            &names,
            &shown,
            &offers,
            &providers,
            &models,
        )
        .expect_err("forged auto == offer-use without Cost skip must fail");
        assert_eq!(err.word, words::INVALID_BINDING);

        // Forged selection omitting Cost skip while keeping auto == offer-plan is refused.
        let mut forged_no_skip = valid.clone();
        forged_no_skip.skips.clear();
        let err = verify_plan_bindings(
            &forged_no_skip,
            &names,
            &shown,
            &offers,
            &providers,
            &models,
        )
        .expect_err("forged omission of Cost skip must fail");
        assert_eq!(err.word, words::INVALID_BINDING);

        // Forged selection claiming selected == offer-use is refused.
        let mut forged_select_use = valid;
        forged_select_use.skips.clear();
        forged_select_use.auto = "offer-use".into();
        forged_select_use.selected = able_use;
        forged_select_use.route = route_use;
        forged_select_use.revision = rev_use;
        forged_select_use.account = String::new();
        let err = verify_plan_bindings(
            &forged_select_use,
            &names,
            &shown,
            &offers,
            &providers,
            &models,
        )
        .expect_err("forged selected == offer-use must fail");
        assert_eq!(err.word, words::INVALID_BINDING);
    }
}
