//! Pinned window codec and deterministic outside-request planner for fixed-endpoint model wires.
//!
//! Reuses each wire's existing request builders, admission rules, deadline checks, cloner route
//! checks, and multi-request batch/pagination logic without changing any declared port form.

use super::{WireBody, builds_requests, kinds};
use crate::forms::{
    CallKind, CloneDelete, CloneLook, CloneMake, Message, Part, Role, Route, SlotRequest,
    WireReply, WireRequest, names as form_names,
};
use crate::requests::hosts;
use crate::{Wire, embed, keys, ports, rerank, speech_hosted};
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::RequestShape;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Facts, Group, Input, Plan, Selection, WindowCodec};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActContext, FarAnswer, PortCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// Exact outside dispatch tuple:
/// `(PortCall, RequestFrame::encode(), compact_range, original_positions)`.
type WindowDispatch = (PortCall, Vec<u8>, Range<usize>, Vec<usize>);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Recipe {
    Serve,
    CloneMake,
    CloneLook,
    CloneDelete,
}

impl Recipe {
    fn part_name(self) -> Name {
        match self {
            Self::Serve => form_names::SLOT_REQUEST,
            Self::CloneMake => form_names::CLONE_MAKE,
            Self::CloneLook => form_names::CLONE_LOOK,
            Self::CloneDelete => form_names::CLONE_DELETE,
        }
    }
}

fn has_duplicate_input(values: &[(Input, Vec<u8>)]) -> bool {
    for (idx, (left_key, _)) in values.iter().enumerate() {
        if values[idx + 1..]
            .iter()
            .any(|(right_key, _)| left_key == right_key)
        {
            return true;
        }
    }
    false
}

fn all_values_in_plan(plan: &Plan, values: &[(Input, Vec<u8>)]) -> bool {
    values
        .iter()
        .all(|(input, _)| plan.groups.iter().any(|group| &group.root == input))
}

fn lookup_value<'a>(values: &'a [(Input, Vec<u8>)], root: &Input) -> Option<&'a [u8]> {
    values
        .iter()
        .find(|(input, _)| input == root)
        .map(|(_, bytes)| bytes.as_slice())
}

fn decode_canonical<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(bytes).ok()?;
    let encoded = postcard::to_allocvec(&value).ok()?;
    (encoded == bytes).then_some(value)
}

fn same_non_message_fields(left: &SlotRequest, right: &SlotRequest) -> bool {
    let SlotRequest {
        kind,
        model,
        route,
        messages: _,
        tools,
        params,
        provider_options,
        schema,
        deadline,
        limits,
        voice,
        raw_controls,
    } = left;
    *kind == right.kind
        && *model == right.model
        && *route == right.route
        && *tools == right.tools
        && *params == right.params
        && *provider_options == right.provider_options
        && *schema == right.schema
        && *deadline == right.deadline
        && *limits == right.limits
        && *voice == right.voice
        && *raw_controls == right.raw_controls
}

fn has_nonempty_messages(messages: &[Message]) -> bool {
    !messages.is_empty() && messages.iter().all(|message| !message.parts.is_empty())
}

fn tool_pairs_closed(messages: &[Message]) -> bool {
    let mut called = BTreeSet::new();
    let mut answered = BTreeSet::new();
    for part in messages.iter().flat_map(|message| &message.parts) {
        if !record_tool_part(part, &mut called, &mut answered) {
            return false;
        }
    }
    called.len() == answered.len()
}

fn record_tool_part<'a>(
    part: &'a Part,
    called: &mut BTreeSet<&'a str>,
    answered: &mut BTreeSet<&'a str>,
) -> bool {
    match part {
        Part::ToolCall { call_id, .. } => !call_id.is_empty() && called.insert(call_id.as_str()),
        Part::ToolResult { call_id, .. } => {
            called.contains(call_id.as_str()) && answered.insert(call_id.as_str())
        }
        _ => true,
    }
}

fn project_atomic<T: DeserializeOwned + Serialize>(
    selection: &Selection<'_>,
    values: &[(Input, Vec<u8>)],
) -> Option<T> {
    let group = selection.plan().groups.first()?;
    let bytes = lookup_value(values, &group.root)?;
    decode_canonical(bytes)
}

fn valid_embed_reply(shape: embed::EmbedShape, far: &FarAnswer, count: usize) -> bool {
    if !(200..300).contains(&far.status) {
        return false;
    }
    let reply = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
    shape.vectors(&reply, count).is_some()
}

fn next_look_cursor(
    vendor: speech_hosted::HostedWire,
    marker: &str,
    far: &FarAnswer,
) -> Option<String> {
    if !(200..300).contains(&far.status) {
        return None;
    }
    let json = serde_json::from_slice::<serde_json::Value>(&far.body).unwrap_or_default();
    match speech_hosted::voices_page(vendor, &json, marker) {
        (None, Some(next)) => Some(next),
        (Some(_), _) | (None, None) => None,
    }
}

fn codec_matches_host(wire: Wire, codec: &str, host: &str) -> bool {
    match wire {
        Wire::SpeechHosted => match codec {
            "openai.transcribe" | "openai.speech" => host == hosts::OPENAI,
            "cartesia.speech" => host == hosts::CARTESIA,
            "elevenlabs.speech" => host == hosts::ELEVENLABS,
            _ => false,
        },
        Wire::Embed => match codec {
            "cohere.embed" => host == hosts::COHERE,
            "openai.embed" | "infinity.embed" | "jina.embed" => host == hosts::OPENAI,
            _ => false,
        },
        _ => true,
    }
}

fn speech_hosted_kind_matches(codec: &str, kind: CallKind) -> bool {
    match codec {
        "openai.transcribe" => kind == CallKind::Transcribe,
        "openai.speech" | "cartesia.speech" | "elevenlabs.speech" => kind == CallKind::Speak,
        _ => false,
    }
}

impl WireBody {
    fn recipe_for(&self, name: &Name) -> Option<Recipe> {
        if !builds_requests(self.wire) {
            return None;
        }
        if name == &self.wire.serve() {
            return Some(Recipe::Serve);
        }
        if !self.wire.fills_cloner() {
            return None;
        }
        if name == &self.wire.clone_entry("clone_make") {
            Some(Recipe::CloneMake)
        } else if name == &self.wire.clone_entry("clone_look") {
            Some(Recipe::CloneLook)
        } else if name == &self.wire.clone_entry("clone_delete") {
            Some(Recipe::CloneDelete)
        } else {
            None
        }
    }

    fn valid_plan_groups(&self, recipe: Recipe, plan: &Plan) -> bool {
        let groups = &plan.groups;
        if groups.is_empty() {
            return false;
        }
        if recipe != Recipe::Serve && groups.len() != 1 {
            return false;
        }
        if recipe == Recipe::Serve && self.wire == Wire::Rerank && groups.len() < 2 {
            return false;
        }
        let expected_part = recipe.part_name();
        groups
            .iter()
            .enumerate()
            .all(|(idx, group)| self.valid_group(recipe, &expected_part, idx, group))
    }

    fn valid_group(&self, recipe: Recipe, expected_part: &Name, idx: usize, group: &Group) -> bool {
        let Ok(ordinal) = u32::try_from(idx) else {
            return false;
        };
        if group.part != *expected_part
            || group.occurrence != ordinal
            || group.root != Input::Ingress(ordinal)
        {
            return false;
        }
        let needs_query_dep = recipe == Recipe::Serve && self.wire == Wire::Rerank && idx > 0;
        if needs_query_dep {
            group.dependencies.as_slice() == [Input::Ingress(0)]
        } else {
            group.dependencies.is_empty()
        }
    }

    fn valid_selection(&self, recipe: Recipe, selection: &Selection<'_>) -> bool {
        let indices = selection.indices();
        if indices.is_empty() {
            return false;
        }
        if recipe == Recipe::Serve && self.wire == Wire::Rerank {
            return indices.first() == Some(&0) && indices.len() >= 2;
        }
        if recipe != Recipe::Serve {
            return indices == [0];
        }
        true
    }

    fn validated_recipe(
        &self,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
    ) -> Option<Recipe> {
        let plan = selection.plan();
        if has_duplicate_input(values) || !all_values_in_plan(plan, values) {
            return None;
        }
        let recipe = self.recipe_for(&plan.recipe)?;
        if !self.valid_plan_groups(recipe, plan) || !self.valid_selection(recipe, selection) {
            return None;
        }
        Some(recipe)
    }

    fn normalize_slot_fragment(&self, mut fragment: SlotRequest) -> SlotRequest {
        if self.wire == Wire::Chat {
            fragment
                .messages
                .retain(|message| !message.parts.is_empty());
        }
        fragment
    }

    fn valid_slot_group(&self, request: &SlotRequest) -> bool {
        if !kinds(self.wire).contains(&request.kind)
            || !has_nonempty_messages(&request.messages)
            || !tool_pairs_closed(&request.messages)
        {
            return false;
        }
        match self.wire {
            Wire::Rerank => matches!(
                request.messages.as_slice(),
                [Message { role, parts }]
                    if *role != Role::System
                        && matches!(parts.as_slice(), [Part::Text { .. }])
            ),
            Wire::Embed => matches!(
                request.messages.as_slice(),
                [Message { parts, .. }] if parts.len() == 1
            ),
            _ => true,
        }
    }

    fn decode_slot_values(
        &self,
        plan: &Plan,
        values: &[(Input, Vec<u8>)],
    ) -> Option<BTreeMap<usize, SlotRequest>> {
        let mut decoded = BTreeMap::new();
        let mut baseline: Option<SlotRequest> = None;
        for (idx, group) in plan.groups.iter().enumerate() {
            let Some(bytes) = lookup_value(values, &group.root) else {
                continue;
            };
            let fragment = self.normalize_slot_fragment(decode_canonical(bytes)?);
            if !self.valid_slot_group(&fragment) {
                return None;
            }
            if let Some(base) = &baseline {
                if !same_non_message_fields(base, &fragment) {
                    return None;
                }
            } else {
                baseline = Some(fragment.clone());
            }
            decoded.insert(idx, fragment);
        }
        Some(decoded)
    }

    fn project_slot(
        &self,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
    ) -> Option<SlotRequest> {
        let mut decoded = self.decode_slot_values(selection.plan(), values)?;
        let mut combined: Option<SlotRequest> = None;
        for &idx in selection.indices() {
            let fragment = decoded.remove(&idx)?;
            match &mut combined {
                None => combined = Some(fragment),
                Some(base) => base.messages.extend(fragment.messages),
            }
        }
        let combined = combined?;
        (has_nonempty_messages(&combined.messages) && tool_pairs_closed(&combined.messages))
            .then_some(combined)
    }

    fn host_admitted(&self, cx: &ActContext, host: &str) -> bool {
        self.declaration.requests.shapes.iter().any(|shape| {
            if let Some(key_name) = shape.setting_naming_the_host() {
                Name::parse(key_name)
                    .ok()
                    .and_then(|key| cx.settings.get(&key))
                    .and_then(Value::as_text)
                    .map(str::trim)
                    .is_some_and(|named| !named.is_empty() && named == host)
            } else {
                shape.host != RequestShape::BOUND_LOGIN_DESTINATION && shape.host == host
            }
        })
    }

    fn admit_window_serve(&self, cx: &ActContext, request: &SlotRequest) -> Option<String> {
        let host = self.admit(cx, request).ok()?;
        if !self.host_admitted(cx, &host)
            || !codec_matches_host(self.wire, &request.route.codec, &host)
        {
            return None;
        }
        if self.wire == Wire::SpeechHosted
            && !speech_hosted_kind_matches(&request.route.codec, request.kind)
        {
            return None;
        }
        Some(host)
    }

    fn admit_window_cloner(&self, route: &Route) -> Option<(speech_hosted::HostedWire, String)> {
        let (vendor, host) = self.cloner_route(route).ok()?;
        codec_matches_host(self.wire, &route.codec, &host).then_some((vendor, host))
    }

    fn dispatch_tuple(
        &self,
        route: &Route,
        host: &str,
        op: &str,
        built: WireRequest,
        until: Option<Moment>,
        range: Range<usize>,
        positions: Vec<usize>,
    ) -> WindowDispatch {
        let call = self.port_call(op, until);
        let frame = self.request_frame(route, host, built).encode();
        (call, frame, range, positions)
    }

    fn single_dispatch(
        &self,
        route: &Route,
        host: &str,
        op: &str,
        built: WireRequest,
        until: Option<Moment>,
    ) -> WindowDispatch {
        self.dispatch_tuple(route, host, op, built, until, 0..1, vec![0])
    }

    fn serve_window_request(
        &self,
        cx: &ActContext,
        selection: &Selection<'_>,
        request: &SlotRequest,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        let host = self.admit_window_serve(cx, request)?;
        if request.deadline.is_some_and(|deadline| cx.at >= deadline) {
            return None;
        }
        match self.wire {
            Wire::Embed => self.embed_window_request(selection, request, &host, prior),
            Wire::Rerank => self.rerank_window_request(cx, selection, request, &host, prior),
            _ => {
                if !prior.is_empty() {
                    return None;
                }
                let built = self.build(cx, request).ok()?;
                Some(self.single_dispatch(
                    &request.route,
                    &host,
                    ports::OP_SEND,
                    built,
                    request.deadline,
                ))
            }
        }
    }

    fn embed_window_request(
        &self,
        selection: &Selection<'_>,
        request: &SlotRequest,
        host: &str,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        let shape = embed::EmbedShape::of_codec(&request.route.codec)?;
        let documents = shape.documents(request, &request.model).ok()?;
        let mut iter = documents.into_iter();
        let mut offset = 0usize;
        for far in prior {
            let doc = iter.next()?;
            if !valid_embed_reply(shape, far, doc.count) {
                return None;
            }
            offset = offset.checked_add(doc.count)?;
        }
        let next = iter.next()?;
        let end = offset.checked_add(next.count)?;
        let positions = selection.indices().get(offset..end)?.to_vec();
        let built = Self::under_base(&request.route, next.request);
        Some(self.dispatch_tuple(
            &request.route,
            host,
            ports::OP_SEND,
            built,
            request.deadline,
            offset..end,
            positions,
        ))
    }

    fn rerank_window_request(
        &self,
        cx: &ActContext,
        selection: &Selection<'_>,
        request: &SlotRequest,
        host: &str,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        let (query, documents) = rerank::query_and_documents(request).ok()?;
        let size =
            usize::try_from(self.number(cx, &keys::RERANK_BATCH_DOCUMENTS)).unwrap_or(usize::MAX);
        let mut batches = rerank::batches(&documents, size);
        let mut scores = vec![None; documents.len()];
        for far in prior {
            let batch = batches.next()?;
            let reply = WireReply {
                status: far.status,
                headers: &far.headers,
                body: &far.body,
            };
            let (answered, _) = rerank::batch_answer(reply, batch.documents.len()).ok()?;
            rerank::merge(&mut scores, &batch, answered)?;
        }
        let next = batches.next()?;
        let range = next.offset..next.offset.checked_add(next.documents.len())?;
        let doc_groups = selection.indices().get(1..)?;
        let positions = doc_groups
            .get(range.clone())?
            .iter()
            .map(|&group_idx| group_idx.checked_sub(1))
            .collect::<Option<Vec<_>>>()?;
        let built = Self::under_base(
            &request.route,
            rerank::batch_request(&request.model, query, &next),
        );
        Some(self.dispatch_tuple(
            &request.route,
            host,
            ports::OP_SEND,
            built,
            request.deadline,
            range,
            positions,
        ))
    }

    fn clone_make_window_request(
        &self,
        make: &CloneMake,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        if !prior.is_empty() {
            return None;
        }
        let (vendor, host) = self.admit_window_cloner(&make.route)?;
        let marker = speech_hosted::act_marker(&make.act);
        let built =
            speech_hosted::clone_request(vendor, &make.name, &make.language, &marker, &make.clips)
                .ok()?;
        let built = Self::under_base(&make.route, built);
        Some(self.single_dispatch(&make.route, &host, ports::OP_SEND, built, None))
    }

    fn clone_look_window_request(
        &self,
        cx: &ActContext,
        look: &CloneLook,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        let (vendor, host) = self.admit_window_cloner(&look.route)?;
        let max_pages = self.cap(cx, &keys::CLONE_LOOK_PAGES_MAX);
        if u64::try_from(prior.len()).ok()? >= max_pages {
            return None;
        }
        let marker = speech_hosted::act_marker(&look.act);
        let mut after: Option<String> = None;
        let mut given = BTreeSet::new();
        for far in prior {
            let next = next_look_cursor(vendor, &marker, far)?;
            if !given.insert(next.clone()) {
                return None;
            }
            after = Some(next);
        }
        let built = speech_hosted::look_request(vendor, after.as_deref()).ok()?;
        let built = Self::under_base(&look.route, built);
        Some(self.single_dispatch(&look.route, &host, ports::OP_READ, built, None))
    }

    fn clone_delete_window_request(
        &self,
        delete: &CloneDelete,
        prior: &[FarAnswer],
    ) -> Option<WindowDispatch> {
        if !prior.is_empty() {
            return None;
        }
        let (vendor, host) = self.admit_window_cloner(&delete.route)?;
        let built = speech_hosted::delete_request(vendor, &delete.provider_voice_id).ok()?;
        let built = Self::under_base(&delete.route, built);
        Some(self.single_dispatch(&delete.route, &host, ports::OP_DELETE, built, None))
    }

    /// Rebuilds the next legal outside request for `selection` given `cx`, witnessed `values`,
    /// and the Gate-supplied ordered prefix `prior` of completed outside answers for this attempt.
    /// Returns `None` when unavailable, invalid, stopped, exhausted, or empty.
    pub fn window_request(
        &self,
        cx: &ActContext,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
        prior: &[FarAnswer],
    ) -> Option<(PortCall, Vec<u8>, Range<usize>, Vec<usize>)> {
        let recipe = self.validated_recipe(selection, values)?;
        match recipe {
            Recipe::Serve => {
                let request = self.project_slot(selection, values)?;
                self.serve_window_request(cx, selection, &request, prior)
            }
            Recipe::CloneMake => {
                let make: CloneMake = project_atomic(selection, values)?;
                self.clone_make_window_request(&make, prior)
            }
            Recipe::CloneLook => {
                let look: CloneLook = project_atomic(selection, values)?;
                self.clone_look_window_request(cx, &look, prior)
            }
            Recipe::CloneDelete => {
                let delete: CloneDelete = project_atomic(selection, values)?;
                self.clone_delete_window_request(&delete, prior)
            }
        }
    }

    /// Checks exact equality across every tuple field (`PortCall`, `RequestFrame::encode` bytes,
    /// compact zero-based half-open item range, and zero-based original input positions) against
    /// the next legal outside request rebuilt from `selection`, `values`, and `prior`.
    pub fn matches_window_request(
        &self,
        cx: &ActContext,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
        prior: &[FarAnswer],
        actual: &(PortCall, Vec<u8>, Range<usize>, Vec<usize>),
    ) -> bool {
        self.window_request(cx, selection, values, prior).as_ref() == Some(actual)
    }
}

impl WindowCodec for WireBody {
    fn resolve(
        &self,
        _place: &Place,
        _input: &[u8],
        _catalogue: &[(RowKey, Row)],
    ) -> Option<Facts> {
        None
    }

    fn project(&self, selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>> {
        let recipe = self.validated_recipe(selection, values)?;
        match recipe {
            Recipe::Serve => {
                let request = self.project_slot(selection, values)?;
                postcard::to_allocvec(&request).ok()
            }
            Recipe::CloneMake => {
                let value: CloneMake = project_atomic(selection, values)?;
                postcard::to_allocvec(&value).ok()
            }
            Recipe::CloneLook => {
                let value: CloneLook = project_atomic(selection, values)?;
                postcard::to_allocvec(&value).ok()
            }
            Recipe::CloneDelete => {
                let value: CloneDelete = project_atomic(selection, values)?;
                postcard::to_allocvec(&value).ok()
            }
        }
    }
}
