//! Pure linked [`WindowCodec`] for `pack-model-routing`: resolves winning catalogue rows from a
//! Gate-supplied current view, proves the exact `call -> rung -> slot` transformation on all
//! direct, walked, and choice entries, and validates/projects atomic `CallAsked` fragments in plan
//! order without granting any new read or privilege.

use super::catalogue::{ATTESTED_ROUTE, fill_turn_key, key_at};
use super::{bounded_name, encode, exactly};
use crate::forms::{
    AttemptAsked, Bind, CallAsked, CallKind, ChooseAsked, Here, Locality, Model, ModelLimits,
    OWN_SERVER_ONLY_PARAM, OfferRow, PaidBy, Part, Provider, Route, RungAsked, SlotRequest,
    SlotRequestOnRoute, bounds, limits_of, raw_control_needs, raw_controls_admitted, route_name_of,
    wire_params,
};
use crate::{kinds, model_facts, verbs};
use core_pack_api::base::register::Name;
use core_pack_api::leave::{Facts, Input, Plan, Selection, Source, WindowCodec};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};

const RECIPE_CALL: Name = Name::new("model.call");
const PART_FRAGMENT: Name = Name::new("model.fragment");

/// Pure linked codec exposed by [`super::ModelBody::window_codec`].
pub(super) struct ModelWindowCodec;

pub(super) static CODEC: ModelWindowCodec = ModelWindowCodec;

type ResolveInput = (Name, Vec<u8>, String, Name, Vec<u8>, Name, Vec<u8>);

struct ResolvedCall {
    kind: CallKind,
    call: CallAsked,
    unkept: bool,
    rung_of_walk: bool,
}

impl WindowCodec for ModelWindowCodec {
    fn resolve(&self, place: &Place, input: &[u8], catalogue: &[(RowKey, Row)]) -> Option<Facts> {
        let evidence: ResolveInput = exactly_canonical(input)?;
        resolve_evidence(place, evidence, catalogue)
    }

    fn project(&self, selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>> {
        project_selection(selection, values)
    }
}

/// Decodes exact canonical postcard bytes with no trailing tail.
fn exactly_canonical<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let value = exactly::<T>(bytes).ok()?;
    (encode(&value) == bytes).then_some(value)
}

fn source_of(key: &RowKey, row: &Row) -> Source {
    Source {
        key: key.clone(),
        revision: row.version(),
    }
}

fn key_prefix_matches(key_bytes: &[u8], name: &str) -> bool {
    key_bytes.len() > name.len()
        && key_bytes.starts_with(name.as_bytes())
        && key_bytes[name.len()] == 0
}

fn no_conflicting_rows(catalogue: &[(RowKey, Row)]) -> bool {
    let mut seen: BTreeMap<&RowKey, &Row> = BTreeMap::new();
    for (key, row) in catalogue {
        if let Some(prev) = seen.insert(key, row)
            && prev != row
        {
            return false;
        }
    }
    true
}

fn resolve_evidence(
    place: &Place,
    evidence: ResolveInput,
    catalogue: &[(RowKey, Row)],
) -> Option<Facts> {
    let (
        entry_verb,
        entry_args,
        admitted_offer,
        attempt_verb,
        attempt_args,
        selected_filler,
        slot_bytes,
    ) = evidence;
    if !no_conflicting_rows(catalogue) {
        return None;
    }
    let resolved = resolve_call(
        &entry_verb,
        &entry_args,
        &admitted_offer,
        &attempt_verb,
        &attempt_args,
    )?;
    let (offer_source, offer) =
        resolve_nearest::<OfferRow>(catalogue, place, kinds::OFFER, &admitted_offer, |row| {
            &row.name
        })?;
    if !offer_admits(&offer, &resolved) {
        return None;
    }
    let route_name = route_name_of(&offer.name);
    if route_name.is_empty() {
        return None;
    }
    let (provider_source, provider) =
        resolve_nearest::<Provider>(catalogue, place, kinds::PROVIDER, &offer.provider, |row| {
            &row.name
        })?;
    if provider.filler != selected_filler {
        return None;
    }
    let codec = provider.codecs.get(&resolved.kind)?.clone();
    let (model_source, model) =
        resolve_nearest::<Model>(catalogue, place, kinds::MODEL, &offer.model, |row| &row.id)?;
    if !model.kinds.contains(&resolved.kind) {
        return None;
    }
    let report = resolve_report(catalogue, &offer, &provider, &resolved)?;
    let turn = resolve_turn(catalogue, place)?;
    let expected_slot =
        build_expected_slot(&resolved, &offer, &provider, &model, codec, route_name)?;
    (encode(&expected_slot) == slot_bytes).then_some(Facts {
        offer: offer_source,
        provider: provider_source,
        model: model_source,
        report,
        turn,
    })
}

fn offer_admits(offer: &OfferRow, resolved: &ResolvedCall) -> bool {
    !offer.wire_model.is_empty()
        && offer.paid != PaidBy::Use
        && offer.kinds.contains(&resolved.kind)
        && !(resolved.rung_of_walk && offer.outside_agent)
}

fn resolve_call(
    entry_verb: &Name,
    entry_args: &[u8],
    admitted_offer: &str,
    attempt_verb: &Name,
    attempt_args: &[u8],
) -> Option<ResolvedCall> {
    bounded_name(admitted_offer, "the offer's name").ok()?;
    if admitted_offer.contains('\0') {
        return None;
    }
    if entry_verb == &verbs::ATTEMPT_FREE || entry_verb == &verbs::ATTEMPT_FREE_UNKEPT {
        return resolve_direct(
            entry_verb,
            entry_args,
            admitted_offer,
            attempt_verb,
            attempt_args,
        );
    }
    if let Some((_, kind)) = verbs::CALLS.iter().find(|(verb, _)| verb == entry_verb) {
        return resolve_walked(
            entry_verb,
            *kind,
            entry_args,
            admitted_offer,
            attempt_verb,
            attempt_args,
        );
    }
    if entry_verb == &verbs::CHOOSE {
        return resolve_choose(entry_args, admitted_offer, attempt_verb, attempt_args);
    }
    None
}

fn resolve_direct(
    entry_verb: &Name,
    entry_args: &[u8],
    admitted_offer: &str,
    attempt_verb: &Name,
    attempt_args: &[u8],
) -> Option<ResolvedCall> {
    if attempt_verb != entry_verb || attempt_args != entry_args {
        return None;
    }
    let asked: AttemptAsked = exactly_canonical(entry_args)?;
    if asked.offer != admitted_offer {
        return None;
    }
    super::walk::check(&asked.call).ok()?;
    Some(ResolvedCall {
        kind: asked.kind,
        call: asked.call,
        unkept: entry_verb == &verbs::ATTEMPT_FREE_UNKEPT,
        rung_of_walk: false,
    })
}

fn resolve_walked(
    entry_verb: &Name,
    kind: CallKind,
    entry_args: &[u8],
    admitted_offer: &str,
    attempt_verb: &Name,
    attempt_args: &[u8],
) -> Option<ResolvedCall> {
    let call: CallAsked = exactly_canonical(entry_args)?;
    super::walk::check(&call).ok()?;
    let unkept = verbs::UNKEPT_CALLS.contains(entry_verb);
    verify_walked_rung(
        admitted_offer,
        kind,
        call,
        unkept,
        attempt_verb,
        attempt_args,
    )
}

fn resolve_choose(
    entry_args: &[u8],
    admitted_offer: &str,
    attempt_verb: &Name,
    attempt_args: &[u8],
) -> Option<ResolvedCall> {
    let asked: ChooseAsked = exactly_canonical(entry_args)?;
    if asked.models.is_empty() || asked.models.len() > bounds::LIST_ENTRIES {
        return None;
    }
    let call = CallAsked {
        bind: Bind::Role("choose".to_string()),
        messages: model_facts::choice_messages(&asked.task, &asked.models),
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: false,
        voice: None,
    };
    super::walk::check(&call).ok()?;
    verify_walked_rung(
        admitted_offer,
        CallKind::Generate,
        call,
        false,
        attempt_verb,
        attempt_args,
    )
}

fn verify_walked_rung(
    offer: &str,
    kind: CallKind,
    call: CallAsked,
    unkept: bool,
    attempt_verb: &Name,
    attempt_args: &[u8],
) -> Option<ResolvedCall> {
    let expected_verb = if unkept {
        verbs::ATTEMPT_FREE_UNKEPT
    } else {
        verbs::ATTEMPT_FREE
    };
    if attempt_verb != &expected_verb {
        return None;
    }
    let expected_rung = RungAsked {
        offer: offer.to_string(),
        kind,
        call: call.clone(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    (encode(&expected_rung) == attempt_args).then_some(ResolvedCall {
        kind,
        call,
        unkept,
        rung_of_walk: true,
    })
}

fn resolve_nearest<T: Serialize + DeserializeOwned>(
    catalogue: &[(RowKey, Row)],
    place: &Place,
    kind: Name,
    target: &str,
    name_of: fn(&T) -> &str,
) -> Option<(Source, T)> {
    if target.is_empty() || target.contains('\0') {
        return None;
    }
    let mut candidates: Vec<(&RowKey, &Row, T)> = Vec::new();
    for (key, row) in catalogue {
        if let Some(candidate) = match_named_row(key, row, place, &kind, target, name_of)?
            && !candidates.iter().any(|(seen, _, _)| *seen == candidate.0)
        {
            candidates.push(candidate);
        }
    }
    pick_innermost(candidates)
}

fn is_canonical_named_key(key: &RowKey, row: &Row, kind: &Name, target: &str) -> bool {
    key.table == *kind && row.kind == *kind && *key == key_at(kind, target, &row.place)
}

fn match_named_row<'a, T: Serialize + DeserializeOwned>(
    key: &'a RowKey,
    row: &'a Row,
    place: &Place,
    kind: &Name,
    target: &str,
    name_of: fn(&T) -> &str,
) -> Option<Option<(&'a RowKey, &'a Row, T)>> {
    let key_claims = key.table == *kind && key_prefix_matches(&key.key, target);
    if !place.is_inside(&row.place) {
        return (!key_claims || is_canonical_named_key(key, row, kind, target)).then_some(None);
    }
    if key.table != *kind && row.kind != *kind {
        return Some(None);
    }
    let decoded = row.read_in_form::<T>().ok();
    let body_claims = decoded.as_ref().is_some_and(|val| name_of(val) == target);
    if !key_claims && !body_claims {
        return Some(None);
    }
    let value = decoded?;
    let canonical = is_canonical_named_key(key, row, kind, target) && name_of(&value) == target;
    canonical.then_some(Some((key, row, value)))
}

fn pick_innermost<T>(candidates: Vec<(&RowKey, &Row, T)>) -> Option<(Source, T)> {
    if candidates.is_empty() {
        return None;
    }
    let mut best_idx = 0usize;
    for (idx, (_, row, _)) in candidates.iter().enumerate().skip(1) {
        if row.place.is_inside(&candidates[best_idx].1.place) {
            best_idx = idx;
        }
    }
    let best_place = candidates[best_idx].1.place;
    if !candidates
        .iter()
        .all(|(_, row, _)| best_place.is_inside(&row.place))
    {
        return None;
    }
    let (key, row, value) = candidates.into_iter().nth(best_idx)?;
    Some((source_of(key, row), value))
}

fn resolve_report(
    catalogue: &[(RowKey, Row)],
    offer: &OfferRow,
    provider: &Provider,
    resolved: &ResolvedCall,
) -> Option<Option<Source>> {
    let hostless = provider.host.is_none();
    if !resolved.unkept && !hostless {
        return Some(None);
    }
    let (source, here) = resolve_latest_here(catalogue, &provider.filler)?;
    let kept_ok = !resolved.unkept || here.serve_keeps_no_answer;
    let ready_ok = !hostless || here_is_ready(&here, &offer.wire_model, resolved.kind);
    (kept_ok && ready_ok).then_some(Some(source))
}

fn here_is_ready(here: &Here, wire_model: &str, kind: CallKind) -> bool {
    here.models
        .iter()
        .any(|model| model.model == wire_model && model.ready && model.kinds.contains(&kind))
}

fn resolve_latest_here(catalogue: &[(RowKey, Row)], filler: &Name) -> Option<(Source, Here)> {
    let target = filler.as_str();
    let mut candidates: Vec<(&RowKey, &Row, Here)> = Vec::new();
    for (key, row) in catalogue {
        if let Some(candidate) = match_here_row(key, row, filler, target)?
            && !candidates.iter().any(|(seen, _, _)| *seen == candidate.0)
        {
            candidates.push(candidate);
        }
    }
    pick_latest_here(candidates)
}

fn match_here_row<'a>(
    key: &'a RowKey,
    row: &'a Row,
    filler: &Name,
    target: &str,
) -> Option<Option<(&'a RowKey, &'a Row, Here)>> {
    if key.table != kinds::HERE && row.kind != kinds::HERE {
        return Some(None);
    }
    let key_claims = key.table == kinds::HERE && key_prefix_matches(&key.key, target);
    let decoded = row.read_in_form::<Here>().ok();
    let body_claims = decoded.as_ref().is_some_and(|here| here.filler == *filler);
    if !key_claims && !body_claims {
        return Some(None);
    }
    let here = decoded?;
    let canonical =
        is_canonical_named_key(key, row, &kinds::HERE, target) && here.filler == *filler;
    canonical.then_some(Some((key, row, here)))
}

fn pick_latest_here(candidates: Vec<(&RowKey, &Row, Here)>) -> Option<(Source, Here)> {
    let max_seen = candidates.iter().map(|(_, _, here)| here.seen_at).max()?;
    let mut winners = candidates
        .into_iter()
        .filter(|(_, _, here)| here.seen_at == max_seen);
    let (key, row, here) = winners.next()?;
    winners
        .next()
        .is_none()
        .then_some((source_of(key, row), here))
}

fn resolve_turn(catalogue: &[(RowKey, Row)], place: &Place) -> Option<Option<Source>> {
    let expected = fill_turn_key(place);
    let mut found: Option<Source> = None;
    for (key, row) in catalogue {
        if let Some(source) = check_turn_entry(key, row, &expected, place)? {
            found = Some(source);
        }
    }
    Some(found)
}

fn check_turn_entry(
    key: &RowKey,
    row: &Row,
    expected: &RowKey,
    place: &Place,
) -> Option<Option<Source>> {
    if key.table != kinds::FILL && row.kind != kinds::FILL {
        return Some(None);
    }
    if *key == *expected {
        return (row.kind == kinds::FILL && row.place == *place)
            .then_some(Some(source_of(key, row)));
    }
    let tampers_place =
        row.place == *place || (key.table == kinds::FILL && key.key.starts_with(&expected.key));
    (!tampers_place).then_some(None)
}

fn build_expected_slot(
    resolved: &ResolvedCall,
    offer: &OfferRow,
    provider: &Provider,
    model: &Model,
    codec: String,
    route_name: String,
) -> Option<SlotRequestOnRoute> {
    let voice = resolve_voice(resolved.call.voice.as_deref(), &offer.provider)?;
    let params = wire_params(
        &resolved.call.params,
        ATTESTED_ROUTE.unwrap_or(Locality::ThirdParty),
    )?;
    if params.iter().any(|(name, value)| {
        raw_control_needs(name, value).is_some_and(|need| !model.abilities.contains(&need))
    }) {
        return None;
    }
    let limits = ModelLimits {
        provider_max_output_tokens: provider.max_output_tokens,
        ..limits_of(model)
    };
    let route = Route {
        provider: provider.name.clone(),
        codec,
        host: provider.host.clone(),
        base_path: provider.base_path.clone(),
        login: provider.login,
    };
    let request = SlotRequest {
        kind: resolved.kind,
        model: offer.wire_model.clone(),
        route,
        messages: resolved.call.messages.clone(),
        tools: resolved.call.tools.clone(),
        params,
        provider_options: BTreeMap::new(),
        schema: resolved.call.schema.clone(),
        deadline: resolved.call.deadline,
        limits,
        voice,
        raw_controls: raw_controls_admitted(&limits),
    };
    Some(SlotRequestOnRoute {
        request,
        route_name,
    })
}

fn resolve_voice(voice: Option<&str>, provider: &str) -> Option<Option<String>> {
    let Some(voice) = voice else {
        return Some(None);
    };
    match voice.split_once('/') {
        Some((named, own)) if named == provider => Some(Some(own.to_string())),
        Some(_) => None,
        None => Some(Some(voice.to_string())),
    }
}

fn project_selection(selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>> {
    let plan = selection.plan();
    if selection.indices().is_empty() || !valid_plan(plan) || !values_valid(plan, values) {
        return None;
    }
    let mut all_call_ids = BTreeSet::new();
    let mut fragments = Vec::with_capacity(selection.indices().len());
    for &idx in selection.indices() {
        let group = plan.groups.get(idx)?;
        let bytes = lookup_value(values, &group.root)?;
        let fragment: CallAsked = exactly_canonical(bytes)?;
        super::walk::check(&fragment).ok()?;
        if !check_fragment_atomics(&fragment, &mut all_call_ids) {
            return None;
        }
        fragments.push(fragment);
    }
    let joined = join_fragments(fragments)?;
    Some(encode(&joined))
}

fn valid_plan(plan: &Plan) -> bool {
    if plan.recipe != RECIPE_CALL || plan.groups.is_empty() {
        return false;
    }
    plan.groups.iter().enumerate().all(|(idx, group)| {
        u32::try_from(idx).is_ok_and(|occ| {
            group.part == PART_FRAGMENT
                && group.occurrence == occ
                && group.root == Input::Ingress(occ)
        })
    })
}

fn values_valid(plan: &Plan, values: &[(Input, Vec<u8>)]) -> bool {
    for (idx, (left_key, left_bytes)) in values.iter().enumerate() {
        if !input_in_plan(left_key, plan) {
            return false;
        }
        if values[idx + 1..]
            .iter()
            .any(|(right_key, right_bytes)| right_key == left_key && right_bytes != left_bytes)
        {
            return false;
        }
    }
    true
}

fn input_in_plan(needle: &Input, plan: &Plan) -> bool {
    plan.groups.iter().any(|group| {
        input_contains(&group.root, needle)
            || group
                .dependencies
                .iter()
                .any(|dep| input_contains(dep, needle))
    })
}

fn input_contains(haystack: &Input, needle: &Input) -> bool {
    if haystack == needle {
        return true;
    }
    match haystack {
        Input::Joint(items) => items.iter().any(|item| input_contains(item, needle)),
        _ => false,
    }
}

fn lookup_value<'a>(values: &'a [(Input, Vec<u8>)], wanted: &Input) -> Option<&'a [u8]> {
    values
        .iter()
        .find(|(input, _)| input == wanted)
        .map(|(_, bytes)| bytes.as_slice())
}

fn check_fragment_atomics(fragment: &CallAsked, all_call_ids: &mut BTreeSet<String>) -> bool {
    check_fragment_tool_pairs(fragment, all_call_ids) && check_fragment_own_only(fragment)
}

fn check_fragment_tool_pairs(fragment: &CallAsked, all_call_ids: &mut BTreeSet<String>) -> bool {
    let mut open_calls: BTreeSet<&str> = BTreeSet::new();
    let ok = fragment
        .messages
        .iter()
        .flat_map(|message| &message.parts)
        .all(|part| apply_tool_part(part, &mut open_calls, all_call_ids));
    ok && open_calls.is_empty()
}

fn apply_tool_part<'a>(
    part: &'a Part,
    open_calls: &mut BTreeSet<&'a str>,
    all_call_ids: &mut BTreeSet<String>,
) -> bool {
    match part {
        Part::ToolCall { call_id, .. } => {
            !call_id.is_empty()
                && all_call_ids.insert(call_id.clone())
                && open_calls.insert(call_id.as_str())
        }
        Part::ToolResult { call_id, .. } => {
            !call_id.is_empty() && open_calls.remove(call_id.as_str())
        }
        _ => true,
    }
}

fn check_fragment_own_only(fragment: &CallAsked) -> bool {
    let Some(raw) = fragment.params.get(OWN_SERVER_ONLY_PARAM) else {
        return true;
    };
    let Ok(names) = serde_json::from_str::<Vec<String>>(raw) else {
        return false;
    };
    names
        .iter()
        .all(|name| name != OWN_SERVER_ONLY_PARAM && fragment.params.contains_key(name))
}

fn join_fragments(fragments: Vec<CallAsked>) -> Option<CallAsked> {
    let mut iter = fragments.into_iter();
    let mut joined = iter.next()?;
    if !iter.all(|fragment| merge_fragment(&mut joined, fragment)) {
        return None;
    }
    super::walk::check(&joined).ok()?;
    Some(joined)
}

fn merge_fragment(joined: &mut CallAsked, fragment: CallAsked) -> bool {
    let same_common = fragment.bind == joined.bind
        && fragment.deadline == joined.deadline
        && fragment.nobody_waits == joined.nobody_waits;
    if !same_common {
        return false;
    }
    joined.messages.extend(fragment.messages);
    joined.tools.extend(fragment.tools);
    merge_params(&mut joined.params, fragment.params)
        && merge_single(&mut joined.schema, fragment.schema)
        && merge_single(&mut joined.voice, fragment.voice)
}

fn merge_params(dst: &mut BTreeMap<String, String>, src: BTreeMap<String, String>) -> bool {
    src.into_iter()
        .all(|(key, value)| dst.insert(key, value).is_none())
}

fn merge_single<T>(dst: &mut Option<T>, incoming: Option<T>) -> bool {
    match incoming {
        None => true,
        Some(value) => dst.replace(value).is_none(),
    }
}
