//! Pure linked [`WindowCodec`] for `pack-model-routing`: resolves winning catalogue rows from a
//! Gate-supplied current view, proves the exact `call -> rung -> slot` transformation on all
//! direct, walked, and choice entries, and validates/projects atomic `CallAsked` fragments in plan
//! order without granting any new read or privilege.

use super::catalogue::{fill_turn_key, key_at};
use super::{attempt, bounded_name, encode, exactly, walk};
use crate::forms::{
    AttemptAsked, CallAsked, CallKind, ChooseAsked, Here, Model, OWN_SERVER_ONLY_PARAM, OfferRow,
    Part, Provider,
};
use crate::{kinds, verbs};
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
    params: BTreeMap<String, String>,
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

type Catalogue<'a> = BTreeMap<&'a RowKey, &'a Row>;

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
    let mut rows = Catalogue::new();
    for (key, row) in catalogue {
        if rows.insert(key, row).is_some_and(|prev| prev != row) {
            return None;
        }
    }
    let resolved = resolve_call(
        &entry_verb,
        &entry_args,
        &admitted_offer,
        &attempt_verb,
        &attempt_args,
    )?;
    let (offer_source, offer) =
        resolve_nearest::<OfferRow>(&rows, place, kinds::OFFER, &admitted_offer, |row| &row.name)?;
    if !offer_admits(&offer, &resolved, &attempt_verb) {
        return None;
    }
    let offer = offer.offer();
    let (provider_source, provider) =
        resolve_nearest::<Provider>(&rows, place, kinds::PROVIDER, &offer.provider, |row| {
            &row.name
        })?;
    if provider.filler != selected_filler {
        return None;
    }
    let codec = provider.codecs.get(&resolved.kind)?;
    let (model_source, model) =
        resolve_nearest::<Model>(&rows, place, kinds::MODEL, &offer.model, |row| &row.id)?;
    if !model.kinds.contains(&resolved.kind)
        || !attempt::voice_matches(&resolved.call, &offer.provider)
        || attempt::unsupported(&resolved.params, Some(&model)).is_some()
    {
        return None;
    }
    let report = resolve_report(&rows, &offer.wire_model, &provider, &resolved)?;
    let turn = resolve_turn(&rows, place)?;
    let expected = attempt::slot_request(
        resolved.kind,
        resolved.call,
        resolved.params,
        &offer,
        &provider,
        codec,
        Some(&model),
    );
    (!expected.route_name.is_empty() && encode(&expected) == slot_bytes).then_some(Facts {
        offer: offer_source,
        provider: provider_source,
        model: model_source,
        report,
        turn,
    })
}

fn offer_admits(offer: &OfferRow, resolved: &ResolvedCall, attempt_verb: &Name) -> bool {
    !offer.wire_model.is_empty()
        && attempt_verb == &attempt::verb(offer.paid, resolved.unkept)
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
    if verbs::ATTEMPTS.contains(entry_verb) {
        if attempt_verb != entry_verb || attempt_args != entry_args {
            return None;
        }
        let asked: AttemptAsked = exactly_canonical(entry_args)?;
        if asked.offer != admitted_offer {
            return None;
        }
        return Some(ResolvedCall {
            kind: asked.kind,
            params: walk::check(&asked.call).ok()?,
            call: asked.call,
            unkept: attempt::unkept(entry_verb),
            rung_of_walk: false,
        });
    }

    let (kind, call) = if entry_verb == &verbs::CHOOSE {
        let asked: ChooseAsked = exactly_canonical(entry_args)?;
        (CallKind::Generate, walk::choice_call(&asked).ok()?)
    } else {
        let (_, kind) = verbs::CALLS.into_iter().find(|(verb, _)| verb == entry_verb)?;
        (kind, exactly_canonical(entry_args)?)
    };
    let params = walk::check(&call).ok()?;
    let rung = walk::rung(admitted_offer, kind, call);
    (encode(&rung) == attempt_args).then_some(ResolvedCall {
        kind,
        call: rung.call,
        params,
        unkept: verbs::UNKEPT_CALLS.contains(entry_verb),
        rung_of_walk: true,
    })
}

// An in-scope claim by either key or body must agree with both. Outside the
// caller's scope check claimed keys only, without decoding their bodies.
fn named_rows<'a, T: Serialize + DeserializeOwned>(
    rows: &Catalogue<'a>,
    kind: Name,
    target: &str,
    name_of: fn(&T) -> &str,
    visible: impl Fn(&Place) -> bool,
) -> Option<Vec<(&'a RowKey, &'a Row, T)>> {
    let mut matches = Vec::new();
    for (&key, &row) in rows {
        if key.table != kind && row.kind != kind {
            continue;
        }
        let key_claims = key.table == kind && key_prefix_matches(&key.key, target);
        let canonical = || row.kind == kind && *key == key_at(&kind, target, &row.place);
        if !visible(&row.place) {
            if key_claims && !canonical() {
                return None;
            }
            continue;
        }
        let body = row.read_in_form::<T>().ok();
        let body_claims = body.as_ref().is_some_and(|v| name_of(v) == target);
        if body_claims || key_claims {
            if !body_claims || !canonical() {
                return None;
            }
            matches.push((key, row, body?));
        }
    }
    Some(matches)
}

fn resolve_nearest<T: Serialize + DeserializeOwned>(
    rows: &Catalogue<'_>,
    place: &Place,
    kind: Name,
    target: &str,
    name_of: fn(&T) -> &str,
) -> Option<(Source, T)> {
    if target.is_empty() || target.contains('\0') {
        return None;
    }
    let mut candidates = named_rows(rows, kind, target, name_of, |p| place.is_inside(p))?;
    let mut winner = 0;
    for (idx, (_, row, _)) in candidates.iter().enumerate().skip(1) {
        if row.place.is_inside(&candidates[winner].1.place) {
            winner = idx;
        }
    }
    let place = candidates.get(winner)?.1.place;
    if !candidates
        .iter()
        .all(|(_, row, _)| place.is_inside(&row.place))
    {
        return None;
    }
    let (key, row, value) = candidates.swap_remove(winner);
    Some((source_of(key, row), value))
}

fn resolve_report(
    rows: &Catalogue<'_>,
    wire_model: &str,
    provider: &Provider,
    resolved: &ResolvedCall,
) -> Option<Option<Source>> {
    let hostless = provider.host.is_none();
    if !resolved.unkept && !hostless {
        return Some(None);
    }
    // Reports apply machine-wide. Two distinct reports tied for newest are ambiguous.
    let reports = named_rows::<Here>(
        rows,
        kinds::HERE,
        provider.filler.as_str(),
        |here| here.filler.as_str(),
        |_| true,
    )?;
    let latest = reports.iter().map(|(_, _, here)| here.seen_at).max()?;
    let mut winners = reports
        .into_iter()
        .filter(|(_, _, here)| here.seen_at == latest);
    let (key, row, here) = winners.next()?;
    if winners.next().is_some()
        || (resolved.unkept && !here.serve_keeps_no_answer)
        || (hostless && !here.ready_for(wire_model, resolved.kind))
    {
        return None;
    }
    Some(Some(source_of(key, row)))
}

fn resolve_turn(rows: &Catalogue<'_>, place: &Place) -> Option<Option<Source>> {
    let expected = fill_turn_key(place);
    let mut found = None;
    for (&key, &row) in rows {
        if key.table != kinds::FILL && row.kind != kinds::FILL {
            continue;
        }
        if *key == expected {
            if row.kind != kinds::FILL || row.place != *place {
                return None;
            }
            found = Some(source_of(key, row));
        } else if row.place == *place
            || (key.table == kinds::FILL && key.key.starts_with(&expected.key))
        {
            return None;
        }
    }
    Some(found)
}

fn project_selection(selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>> {
    let plan = selection.plan();
    if selection.indices().is_empty() || !valid_plan(plan) {
        return None;
    }
    let roots = root_values(plan, values)?;
    let mut all_call_ids = BTreeSet::new();
    let mut joined = None;
    for &idx in selection.indices() {
        let fragment: CallAsked = exactly_canonical(roots.get(idx).copied().flatten()?)?;
        walk::check(&fragment).ok()?;
        if !check_fragment_tool_pairs(&fragment, &mut all_call_ids)
            || !check_fragment_own_only(&fragment)
        {
            return None;
        }
        match &mut joined {
            Some(combined) => {
                if !merge_fragment(combined, fragment) {
                    return None;
                }
            }
            None => joined = Some(fragment),
        }
    }
    let joined = joined?;
    walk::check(&joined).ok()?;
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

// A valid plan has exactly one ingress root per group. Other values can
// only witness dependencies. Repeated inputs must agree byte for byte.
fn root_values<'a>(plan: &Plan, values: &'a [(Input, Vec<u8>)]) -> Option<Vec<Option<&'a [u8]>>> {
    let mut roots = vec![None; plan.groups.len()];
    for (idx, (input, bytes)) in values.iter().enumerate() {
        if let Input::Ingress(n) = input
            && let Some(root) = roots.get_mut(*n as usize)
        {
            if root
                .replace(bytes.as_slice())
                .is_some_and(|prev| prev != bytes.as_slice())
            {
                return None;
            }
        } else {
            let known = plan
                .groups
                .iter()
                .flat_map(|g| &g.dependencies)
                .any(|dep| input_contains(dep, input));
            if !known
                || values[..idx]
                    .iter()
                    .any(|(prev, b)| prev == input && b != bytes)
            {
                return None;
            }
        }
    }
    Some(roots)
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
