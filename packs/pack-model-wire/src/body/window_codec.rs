//! Pinned window codec and deterministic outside-request planner for fixed-endpoint model wires.
//!
//! Reuses each wire's existing request builders, admission rules, deadline checks, cloner route
//! checks, and multi-request batch/pagination logic without changing any declared port form.

use super::{
    Scores, Target, VoicePages, WireBody, embed_documents, has_window, kinds, read_vectors,
};
use crate::forms::{
    CloneDelete, CloneLook, CloneMake, Message, Part, Role, Route, SlotRequest, WireRequest,
    names as form_names,
};
use crate::requests::hosts;
use crate::{Wire, keys, ports, rerank, speech_hosted};
use core_pack_api::base::register::Name;
use core_pack_api::decls::secret::RequestShape;
use core_pack_api::decls::setting::Value;
use core_pack_api::leave::{Facts, Input, Selection, WindowCodec};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use core_pack_api::{ActContext, FarAnswer, PortCall};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeSet;
use std::ops::Range;

/// Exact outside dispatch tuple:
/// `(PortCall, RequestFrame::encode(), compact_range, original_positions)`.
type WindowDispatch = (PortCall, Vec<u8>, Range<usize>, Vec<usize>);

// Both projection and dispatch must use the same validated request.
enum Projection {
    Serve(SlotRequest),
    CloneMake(CloneMake),
    CloneLook(CloneLook),
    CloneDelete(CloneDelete),
}

fn decode_canonical<T: DeserializeOwned + Serialize>(bytes: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(bytes).ok()?;
    let encoded = postcard::to_allocvec(&value).ok()?;
    (encoded == bytes).then_some(value)
}

fn tool_pairs_closed(messages: &[Message]) -> bool {
    let mut called = BTreeSet::new();
    let mut open = BTreeSet::new();
    for part in messages.iter().flat_map(|message| &message.parts) {
        match part {
            Part::ToolCall { call_id, .. } => {
                if call_id.is_empty() || !called.insert(call_id) {
                    return false;
                }
                open.insert(call_id);
            }
            Part::ToolResult { call_id, .. } if !open.remove(call_id) => return false,
            _ => {}
        }
    }
    open.is_empty()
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

impl WireBody {
    fn projected(
        &self,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
    ) -> Option<Projection> {
        if !has_window(self.wire) || selection.indices().is_empty() {
            return None;
        }
        let plan = selection.plan();
        let recipe = &plan.recipe;
        if recipe == &self.wire.serve() {
            return self.project_slot(selection, values).map(Projection::Serve);
        }
        if !self.wire.fills_cloner() || selection.indices() != [0] {
            return None;
        }

        // An atomic cloner invocation has exactly one group, one root, and no dependencies.
        let [group] = plan.groups.as_slice() else {
            return None;
        };
        let [(Input::Ingress(0), bytes)] = values else {
            return None;
        };
        if group.occurrence != 0
            || group.root != Input::Ingress(0)
            || !group.dependencies.is_empty()
        {
            return None;
        }
        if recipe == &self.wire.clone_entry("clone_make") && group.part == form_names::CLONE_MAKE {
            decode_canonical(bytes).map(Projection::CloneMake)
        } else if recipe == &self.wire.clone_entry("clone_look")
            && group.part == form_names::CLONE_LOOK
        {
            decode_canonical(bytes).map(Projection::CloneLook)
        } else if recipe == &self.wire.clone_entry("clone_delete")
            && group.part == form_names::CLONE_DELETE
        {
            decode_canonical(bytes).map(Projection::CloneDelete)
        } else {
            None
        }
    }

    fn valid_slot_group(&self, request: &SlotRequest) -> bool {
        if !kinds(self.wire).contains(&request.kind)
            || request.messages.is_empty()
            || request
                .messages
                .iter()
                .any(|message| message.parts.is_empty())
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

    fn project_slot(
        &self,
        selection: &Selection<'_>,
        values: &[(Input, Vec<u8>)],
    ) -> Option<SlotRequest> {
        let groups = &selection.plan().groups;
        let indices = selection.indices();
        let rerank = self.wire == Wire::Rerank;
        if groups.is_empty()
            || (rerank && (groups.len() < 2 || indices.len() < 2 || indices[0] != 0))
        {
            return None;
        }
        for (idx, group) in groups.iter().enumerate() {
            let ordinal = u32::try_from(idx).ok()?;
            let valid_dependencies = if rerank && idx > 0 {
                group.dependencies.as_slice() == [Input::Ingress(0)]
            } else {
                group.dependencies.is_empty()
            };
            if group.part != form_names::SLOT_REQUEST
                || group.occurrence != ordinal
                || group.root != Input::Ingress(ordinal)
                || !valid_dependencies
            {
                return None;
            }
        }

        // Validate every supplied group, even if withheld. Comparing the empty
        // envelopes includes future fields without copying messages or attachments.
        let mut envelope = None;
        let mut messages = vec![None; groups.len()];
        for (input, bytes) in values {
            let Input::Ingress(idx) = input else {
                return None;
            };
            let slot = messages.get_mut(usize::try_from(*idx).ok()?)?;
            if slot.is_some() {
                return None;
            }
            let mut fragment: SlotRequest = decode_canonical(bytes)?;
            if self.wire == Wire::Chat {
                fragment.messages.retain(|m| !m.parts.is_empty());
            }
            if !self.valid_slot_group(&fragment) {
                return None;
            }
            *slot = Some(std::mem::take(&mut fragment.messages));
            if envelope.as_ref().is_some_and(|base| base != &fragment) {
                return None;
            }
            envelope = Some(fragment);
        }
        let mut combined = envelope?;
        for &idx in indices {
            combined.messages.extend(messages.get_mut(idx)?.take()?);
        }
        tool_pairs_closed(&combined.messages).then_some(combined)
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
        // A named endpoint is never a fixed host, even when their names coincide.
        let Target::Legacy(host) = self.target(cx, request, None).ok()? else {
            return None;
        };
        if !self.host_admitted(cx, &host)
            || !codec_matches_host(self.wire, &request.route.codec, &host)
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
        let (call, frame) = self.dispatch(route, host, op, built, until);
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
                let built = self.build(cx, request, &Default::default()).ok()?;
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
        let (shape, documents) = embed_documents(request).ok()?;
        let mut iter = documents.into_iter();
        let mut offset = 0usize;
        for far in prior {
            let doc = iter.next()?;
            read_vectors(shape, doc.count, far).ok()?;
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
        let mut batches = rerank::batches(&documents, self.rerank_size(cx));
        let mut scores = Scores::new(documents.len());
        for far in prior {
            scores.read(&batches.next()?, far).ok()?;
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
        let op = if range.end < documents.len() {
            super::intermediate(self.wire)?
        } else {
            ports::OP_SEND
        };
        Some(self.dispatch_tuple(
            &request.route,
            host,
            op,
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
        Some(self.single_dispatch(&make.route, &host, ports::OP_CLONE_MAKE, built, None))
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
        let mut pages = VoicePages::new(vendor, look);
        if prior.iter().any(|far| pages.read(far).is_some()) {
            return None;
        }
        let built = pages.request(&look.route).ok()?;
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
        match self.projected(selection, values)? {
            Projection::Serve(request) => self.serve_window_request(cx, selection, &request, prior),
            Projection::CloneMake(make) => self.clone_make_window_request(&make, prior),
            Projection::CloneLook(look) => self.clone_look_window_request(cx, &look, prior),
            Projection::CloneDelete(delete) => self.clone_delete_window_request(&delete, prior),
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
        match self.projected(selection, values)? {
            Projection::Serve(request) => postcard::to_allocvec(&request).ok(),
            Projection::CloneMake(make) => postcard::to_allocvec(&make).ok(),
            Projection::CloneLook(look) => postcard::to_allocvec(&look).ok(),
            Projection::CloneDelete(delete) => postcard::to_allocvec(&delete).ok(),
        }
    }
}
