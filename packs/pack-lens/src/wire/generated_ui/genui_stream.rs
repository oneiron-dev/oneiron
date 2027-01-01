// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_stream.rs @ fc850abbb26
//! Stream profiles and the one incremental stream state (FIX 7968, 7970).
//!
//! The full-model profile is today's stream: `card_start`, one `card_element`
//! per node, then `card_state_update` with the whole data model. The patch
//! profile sends the same, then `card_ready`, and refines the card in place
//! with `card_state_patch` (RFC-6902 operations over the card with its nodes
//! keyed by stable id) and `card_state_snapshot` (the whole card again). A
//! card renders at its `card_state_update` under either profile; nothing
//! waits on `card_ready`.
//!
//! [`GeneratedUiStream`] reads either profile one segment at a time. Before a
//! card completes it yields the partial tree its complete elements make,
//! walked from the root: a child whose element has not arrived is listed as
//! unavailable, never invented. A `card_start` of a protocol version this
//! build does not know turns the stream into its whole-card fallback text, and
//! nothing after it is read. Lines that are no segment are kept as the
//! stream's free text.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::genui_decode::GeneratedUiSegmentHead;
use super::genui_json_patch::{GeneratedUiJsonPatchOperation, apply_json_patch_with_limits};
use super::{
    GENERATED_UI_WIRE_VERSION, GeneratedUiCardStart, GeneratedUiCardStateUpdate,
    GeneratedUiCatalog, GeneratedUiCatalogVersion, GeneratedUiFallback, GeneratedUiNode,
    GeneratedUiRender, GeneratedUiSegment,
};
use crate::wire::atom::LensText;
use crate::wire::bounds::LensLimits;
use crate::wire::validate::validate_generated_ui_protocol_version;
use crate::wire::wire_ids::{LensAtomId, LensRenderId};
use crate::{Error, Result};

/// How a surface takes a card's stream (FIX 7968). A surface that
/// negotiated none takes today's full-model stream.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedUiStreamProfile {
    #[default]
    FullModel,
    Patch,
}

/// The patch profile's end of generation: every element and the data model
/// have been sent. Refinements may follow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardReady {
    pub protocol_version: u16,
    pub card_id: LensRenderId,
}

impl GeneratedUiCardReady {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)
    }
}

/// An RFC-6902 refinement of the card a reader holds. The document it
/// addresses is the flat render with `nodes` keyed by stable node id, so
/// `/nodes/<id>/...` and `/$state/<key>` stay put however the tree grows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardStatePatch {
    pub protocol_version: u16,
    pub card_id: LensRenderId,
    pub patch: Vec<GeneratedUiJsonPatchOperation>,
}

impl GeneratedUiCardStatePatch {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)
    }
}

/// The whole card again, replacing what the reader holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardStateSnapshot {
    pub protocol_version: u16,
    pub card_id: LensRenderId,
    pub render: GeneratedUiRender,
}

impl GeneratedUiCardStateSnapshot {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)?;
        same_card(&self.card_id, &self.render.card_id)?;
        self.render.validate()
    }
}

fn same_card(held: &LensRenderId, named: &LensRenderId) -> Result<()> {
    if held != named {
        return Err(Error::InvalidConfig(
            "generated-ui segment card_id must match card_start".to_string(),
        ));
    }
    Ok(())
}

impl GeneratedUiSegment {
    /// Add the retry identity without changing the legacy typed segment.
    pub fn to_numbered_json_line(&self, generation: u64, sequence: u64) -> Result<String> {
        #[derive(Serialize)]
        struct Frame<'a> {
            generation: u64,
            sequence: u64,
            #[serde(flatten)]
            segment: &'a GeneratedUiSegment,
        }
        serde_json::to_string(&Frame {
            generation,
            sequence,
            segment: self,
        })
        .map_err(|why| Error::InvalidConfig(format!("generated-ui segment: {why}")))
    }
}

/// A refinement may add parts but cannot substitute a different tree for
/// previously published IDs in the same generation.
fn stable_parts(
    root: &LensAtomId,
    previous: &[GeneratedUiNode],
    next: &GeneratedUiRender,
) -> Result<()> {
    let ids = next
        .nodes
        .iter()
        .map(|node| &node.id)
        .collect::<HashSet<_>>();
    if root != &next.root || previous.iter().any(|node| !ids.contains(&node.id)) {
        return Err(Error::InvalidConfig(
            "refinement must preserve stable node ids".into(),
        ));
    }
    Ok(())
}

impl GeneratedUiRender {
    /// This render with `patch` applied, decoded and validated whole: a
    /// patched card meets every rule a complete one does, its actions
    /// included, and keeps its card id.
    pub fn apply_state_patch(&self, patch: &[GeneratedUiJsonPatchOperation]) -> Result<Self> {
        self.apply_patch_with_limits(patch, &LensLimits::SEED)
    }

    pub fn apply_patch_with_limits(
        &self,
        patch: &[GeneratedUiJsonPatchOperation],
        limits: &LensLimits,
    ) -> Result<Self> {
        let mut document = patch_document(self)?;
        apply_json_patch_with_limits(&mut document, patch, limits)?;
        let patched = render_from_patch_document(document)?;
        same_card(&self.card_id, &patched.card_id)?;
        stable_parts(&self.root, &self.nodes, &patched)?;
        limits.check(&patched)?;
        Ok(patched)
    }
}

fn encoding(error: serde_json::Error) -> Error {
    Error::InvalidConfig(format!("generated-ui card_state_patch document: {error}"))
}

/// The render as a patch addresses it: `nodes` keyed by stable id.
fn patch_document(render: &GeneratedUiRender) -> Result<Value> {
    let mut document = serde_json::to_value(render).map_err(encoding)?;
    let nodes = render
        .nodes
        .iter()
        .map(|node| {
            let value = serde_json::to_value(node).map_err(encoding)?;
            Ok((node.id.as_str().to_owned(), value))
        })
        .collect::<Result<serde_json::Map<_, _>>>()?;
    document["nodes"] = Value::Object(nodes);
    Ok(document)
}

/// A patched document back into a render: its keyed nodes in the order a
/// walk from the root meets them, each key its node's own id.
fn render_from_patch_document(mut document: Value) -> Result<GeneratedUiRender> {
    let Some(Value::Object(mut keyed)) = document.get_mut("nodes").map(Value::take) else {
        return Err(Error::InvalidConfig(
            "generated-ui card_state_patch must leave nodes keyed by id".to_string(),
        ));
    };
    for (key, node) in &keyed {
        if node.get("id").and_then(Value::as_str) != Some(key.as_str()) {
            return Err(Error::InvalidConfig(
                "generated-ui card_state_patch node keys must equal their node ids".to_string(),
            ));
        }
    }
    let mut ordered = Vec::with_capacity(keyed.len());
    let mut stack = document
        .get("root")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .into_iter()
        .collect::<Vec<_>>();
    while let Some(id) = stack.pop() {
        let Some(node) = keyed.remove(&id) else {
            continue;
        };
        if let Some(children) = node.get("childRefs").and_then(Value::as_array) {
            stack.extend(
                children
                    .iter()
                    .rev()
                    .filter_map(Value::as_str)
                    .map(str::to_owned),
            );
        }
        ordered.push(node);
    }
    // Nodes no walk reached stay, so the render's own orphan rule judges them.
    ordered.extend(keyed.into_iter().map(|(_, node)| node));
    document["nodes"] = Value::Array(ordered);
    serde_json::from_value(document).map_err(encoding)
}

/// One node of a partial tree, exactly as its element supplied it, with the
/// child refs whose elements have not arrived listed as unavailable.
/// `provisional` is part of the tree's wire form and always false: only whole
/// elements are read.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedUiPartialNode {
    pub node: GeneratedUiNode,
    pub unavailable: Vec<LensAtomId>,
    pub provisional: bool,
}

/// The usable part of a card still arriving: the nodes a walk from the root
/// reaches through arrived elements. It has no action manifest and no
/// `$state` yet, so nothing on it can be acted on; its whole-card
/// `fallbackText` is there from `card_start` on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedUiPartialTree {
    pub card_id: LensRenderId,
    pub catalog: GeneratedUiCatalog,
    pub catalog_version: GeneratedUiCatalogVersion,
    pub root: LensAtomId,
    pub fallback_text: LensText,
    pub nodes: Vec<GeneratedUiPartialNode>,
}

/// What a stream has made so far, or made when it ended.
#[derive(Debug, Clone, PartialEq)]
pub enum GeneratedUiStreamOutcome {
    /// A complete, validated card, with every refinement applied.
    Render(Box<GeneratedUiRender>),
    /// A card whose elements or data model have not all arrived.
    Partial(GeneratedUiPartialTree),
    /// A card of a protocol version this build does not know: its text only.
    Fallback(GeneratedUiFallback),
    /// No card started: the stream's free text.
    Text(String),
}

struct Arriving {
    start: GeneratedUiCardStart,
    nodes: Vec<GeneratedUiNode>,
    ids: HashMap<LensAtomId, usize>,
    parent_of: HashMap<LensAtomId, LensAtomId>,
    waiting_for: HashMap<LensAtomId, usize>,
    work_left: usize,
    referenced: usize,
}

enum Phase {
    Awaiting,
    Arriving(Box<Arriving>),
    Complete(Box<GeneratedUiRender>),
    Fallback(GeneratedUiFallback),
}

#[cfg(test)]
const STREAM_TEXT_CEILING_BYTES: usize = 4 * 1024 * 1024;

/// The incremental reader of one card's segment stream, under either
/// profile.
pub struct GeneratedUiStream {
    limits: LensLimits,
    // One reader per generation. Never infer retries from identical *unnumbered*
    // patches: they are distinct operations on the legacy wire.
    generation: Option<u64>,
    accepted: Vec<String>,
    phase: Phase,
    text: String,
}

impl Default for GeneratedUiStream {
    fn default() -> Self {
        Self::new()
    }
}

impl GeneratedUiStream {
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(LensLimits::SEED)
    }

    pub fn with_limits(limits: LensLimits) -> Self {
        Self {
            limits,
            generation: None,
            accepted: Vec::new(),
            phase: Phase::Awaiting,
            text: String::new(),
        }
    }

    /// One typed segment, in stream order.
    pub fn push(&mut self, segment: GeneratedUiSegment) -> Result<()> {
        if self.generation.is_some() {
            return Err(Error::InvalidConfig("missing stream sequence".into()));
        }
        self.accept(segment)
    }

    fn accept(&mut self, segment: GeneratedUiSegment) -> Result<()> {
        segment.validate()?;
        let available = match (&self.phase, &segment) {
            (Phase::Arriving(tree), GeneratedUiSegment::CardElement(_)) => tree.work_left,
            _ => self.limits.expression_work_max,
        };
        let work_left = self.limits.remaining_work(&segment, available)?;
        let next = match (&mut self.phase, segment) {
            (Phase::Fallback(_), _) => None,
            (Phase::Awaiting, GeneratedUiSegment::CardStart(start)) => {
                Some(Phase::Arriving(Box::new(Arriving {
                    start,
                    nodes: Vec::new(),
                    ids: HashMap::new(),
                    parent_of: HashMap::new(),
                    waiting_for: HashMap::new(),
                    work_left,
                    referenced: 1,
                })))
            }
            (Phase::Awaiting, _) => {
                return Err(Error::InvalidConfig(
                    "generated-ui segment stream must start with card_start".to_string(),
                ));
            }
            (_, GeneratedUiSegment::CardStart(_)) => {
                return Err(Error::InvalidConfig(
                    "generated-ui segment stream must contain exactly one card_start".to_string(),
                ));
            }
            (Phase::Arriving(arriving), GeneratedUiSegment::CardElement(element)) => {
                let element = *element;
                arriving.element(element.card_id, element.node)?;
                arriving.work_left = work_left;
                None
            }
            (Phase::Arriving(arriving), GeneratedUiSegment::CardStateUpdate(update)) => {
                let render = arriving.complete(&update)?;
                Some(Phase::Complete(Box::new(render)))
            }
            (Phase::Arriving(arriving), GeneratedUiSegment::CardStateSnapshot(snapshot)) => {
                let snapshot = *snapshot;
                same_card(&arriving.start.card_id, &snapshot.card_id)?;
                stable_parts(&arriving.start.root, &arriving.nodes, &snapshot.render)?;
                Some(Phase::Complete(Box::new(snapshot.render)))
            }
            (Phase::Arriving(_), _) => {
                return Err(Error::InvalidConfig(
                    "generated-ui card_ready and card_state_patch must follow card_state_update"
                        .to_string(),
                ));
            }
            (Phase::Complete(_), GeneratedUiSegment::CardElement(_)) => {
                return Err(Error::InvalidConfig(
                    "generated-ui card_element segments must precede card_state_update".to_string(),
                ));
            }
            (Phase::Complete(_), GeneratedUiSegment::CardStateUpdate(_)) => {
                return Err(Error::InvalidConfig(
                    "generated-ui segment stream must contain exactly one card_state_update"
                        .to_string(),
                ));
            }
            (Phase::Complete(render), GeneratedUiSegment::CardReady(payload)) => {
                same_card(&render.card_id, &payload.card_id)?;
                None
            }
            (Phase::Complete(render), GeneratedUiSegment::CardStatePatch(payload)) => {
                same_card(&render.card_id, &payload.card_id)?;
                let patched = render.apply_patch_with_limits(&payload.patch, &self.limits)?;
                **render = patched;
                None
            }
            (Phase::Complete(render), GeneratedUiSegment::CardStateSnapshot(snapshot)) => {
                let snapshot = *snapshot;
                same_card(&render.card_id, &snapshot.card_id)?;
                stable_parts(&render.root, &render.nodes, &snapshot.render)?;
                **render = snapshot.render;
                None
            }
        };
        if let Some(next) = next {
            self.phase = next;
        }
        Ok(())
    }

    pub(crate) fn next_sequence(&self) -> Option<usize> {
        self.generation.map(|_| self.accepted.len())
    }

    /// One whole line of the stream as it arrived. A segment of this build's
    /// protocol version is pushed typed; a `card_start` of another version
    /// turns the stream into its fallback text, and every later line is
    /// left unread; a line that is no segment is kept as free text.
    pub fn push_json(&mut self, line: &str) -> Result<()> {
        let fallback = matches!(self.phase, Phase::Fallback(_));
        if fallback && self.generation.is_none() {
            return Ok(());
        }
        // The first pass reads the segment name and the payload's version
        // and fallback text only; the rest of the line is skipped unread.
        let head = match serde_json::from_str::<GeneratedUiSegmentHead>(line) {
            Ok(head) if head.segment.is_some() => head,
            _ if fallback => return Ok(()),
            _ if line.trim_start().starts_with('{')
                && (line.contains("\"segment\"")
                    || line.contains("\"sequence\"")
                    || line.contains("\"generation\"")) =>
            {
                return Err(Error::InvalidConfig("malformed stream segment".into()));
            }
            _ => {
                let limit = self.limits.stream_text_bytes_max;
                let separator = usize::from(!self.text.is_empty());
                let next_len = self
                    .text
                    .len()
                    .saturating_add(separator)
                    .saturating_add(line.len());
                if next_len > limit {
                    return Err(Error::InvalidConfig(format!(
                        "generated-ui stream free text must be at most {limit} bytes (lens.stream.text_bytes_max)"
                    )));
                }
                if !self.text.is_empty() {
                    self.text.push('\n');
                }
                self.text.push_str(line);
                return Ok(());
            }
        };
        let position = match (head.generation, head.sequence) {
            (None, None) if self.generation.is_none() => None,
            (Some(generation), Some(sequence)) => {
                if self
                    .generation
                    .map_or(!matches!(self.phase, Phase::Awaiting), |g| g != generation)
                {
                    return Err(Error::InvalidConfig("different stream generation".into()));
                }
                let next = self.accepted.len() as u64;
                if sequence < next {
                    if self.accepted[sequence as usize] == line {
                        return Ok(());
                    }
                    return Err(Error::InvalidConfig(format!(
                        "conflicting duplicate sequence {sequence}"
                    )));
                }
                if sequence != next {
                    return Err(Error::InvalidConfig(format!(
                        "sequence gap: expected {next}, received {sequence}"
                    )));
                }
                Some(generation)
            }
            _ => {
                return Err(Error::InvalidConfig(
                    "missing generation or sequence".into(),
                ));
            }
        };
        if !fallback {
            self.accept_frame(head, line)?;
        }
        if let Some(generation) = position {
            self.generation = Some(generation);
            self.accepted.push(line.to_owned());
        }
        Ok(())
    }

    fn accept_frame(&mut self, head: GeneratedUiSegmentHead, line: &str) -> Result<()> {
        let kind = head.segment.as_deref().unwrap_or_default();
        let start = kind == "card_start" && matches!(self.phase, Phase::Awaiting);
        if !start
            && let Some(version) = head.payload.protocol_version()
            && version != u64::from(GENERATED_UI_WIRE_VERSION)
        {
            return Err(Error::InvalidConfig(format!(
                "unsupported generated-ui wire version {version}"
            )));
        }
        let mut unsupported = head.payload.unsupported_fallback(kind)?;
        if kind == "card_state_snapshot" && unsupported.is_none() {
            #[derive(Deserialize)]
            struct Snapshot {
                payload: SnapshotHead,
            }
            #[derive(Deserialize)]
            #[serde(rename_all = "camelCase")]
            struct SnapshotHead {
                card_id: LensRenderId,
                render: super::genui_decode::GeneratedUiEnvelopeHead,
            }
            let snapshot = serde_json::from_str::<Snapshot>(line)
                .map_err(|e| Error::InvalidConfig(format!("generated-ui snapshot: {e}")))?;
            unsupported = snapshot.payload.render.unsupported_fallback("render")?;
            let held = match &self.phase {
                Phase::Complete(render) => &render.card_id,
                Phase::Arriving(tree) => &tree.start.card_id,
                _ => return Err(Error::InvalidConfig("snapshot before card_start".into())),
            };
            same_card(held, &snapshot.payload.card_id)?;
        } else if unsupported.is_some() && !start {
            return Err(Error::InvalidConfig(
                "unsupported segment version in card".into(),
            ));
        }
        if let Some(fallback) = unsupported {
            self.limits.check(&fallback.fallback_text)?;
            self.phase = Phase::Fallback(fallback);
            return Ok(());
        }
        let segment = serde_json::from_str::<GeneratedUiSegment>(line)
            .map_err(|error| Error::InvalidConfig(format!("generated-ui segment: {error}")))?;
        self.accept(segment)
    }

    /// What the stream has made so far.
    #[must_use]
    pub fn outcome(&self) -> GeneratedUiStreamOutcome {
        match &self.phase {
            Phase::Awaiting => GeneratedUiStreamOutcome::Text(self.text.clone()),
            Phase::Arriving(arriving) => GeneratedUiStreamOutcome::Partial(arriving.partial()),
            Phase::Complete(render) => GeneratedUiStreamOutcome::Render(render.clone()),
            Phase::Fallback(fallback) => GeneratedUiStreamOutcome::Fallback(fallback.clone()),
        }
    }

    /// Consumes the stream without cloning a completed render or fallback payload.
    #[must_use]
    pub fn into_outcome(self) -> GeneratedUiStreamOutcome {
        match self.phase {
            Phase::Awaiting => GeneratedUiStreamOutcome::Text(self.text),
            Phase::Arriving(arriving) => GeneratedUiStreamOutcome::Partial(arriving.partial()),
            Phase::Complete(render) => GeneratedUiStreamOutcome::Render(render),
            Phase::Fallback(fallback) => GeneratedUiStreamOutcome::Fallback(fallback),
        }
    }

    /// The complete card, or the error a stream that ended short of one gets.
    pub fn into_render(self) -> Result<GeneratedUiRender> {
        match self.phase {
            Phase::Complete(render) => Ok(*render),
            Phase::Awaiting => Err(Error::InvalidConfig(
                "generated-ui segment stream must contain card_start".to_string(),
            )),
            Phase::Arriving(_) => Err(Error::InvalidConfig(
                "generated-ui segment stream must end with card_state_update".to_string(),
            )),
            Phase::Fallback(fallback) => Err(Error::InvalidConfig(format!(
                "generated-ui: {}",
                fallback.reason
            ))),
        }
    }
}

impl Arriving {
    fn element(&mut self, card_id: LensRenderId, node: GeneratedUiNode) -> Result<()> {
        // The first element past the declared count is refused before it is
        // copied, not after the whole stream.
        if self.nodes.len() >= self.start.node_count {
            return Err(Error::InvalidConfig(
                "generated-ui card_element count must match card_start node count".to_string(),
            ));
        }
        if card_id != self.start.card_id {
            return Err(Error::InvalidConfig(
                "generated-ui card_element card_id must match card_start".to_string(),
            ));
        }
        let mut children = HashSet::new();
        if (node.id == self.start.root) != node.parent.is_none()
            || node.parent.as_ref() == Some(&node.id)
            || node.child_refs.len() >= self.start.node_count
            || node
                .child_refs
                .iter()
                .any(|id| id == &node.id || *id == self.start.root || !children.insert(id))
        {
            return Err(Error::InvalidConfig(
                "invalid segment parent or child refs".into(),
            ));
        }
        if self.ids.contains_key(&node.id) {
            return Err(Error::InvalidConfig(
                "generated-ui flat nodes must not contain duplicate ids".to_string(),
            ));
        }
        let mut arrived = 0;
        for child in &node.child_refs {
            if self.parent_of.contains_key(child) {
                return Err(Error::InvalidConfig("duplicate child claim".into()));
            }
            if let Some(&index) = self.ids.get(child) {
                if self.nodes[index].parent.as_ref() != Some(&node.id) {
                    return Err(Error::InvalidConfig("conflicting child parent".into()));
                }
                arrived += 1;
            }
        }
        let claimed = self.parent_of.get(&node.id);
        let parent = node.parent.as_ref();
        if (claimed.is_some() || parent.is_some_and(|id| self.ids.contains_key(id)))
            && claimed != parent
            || self.waiting_for.get(&node.id).copied().unwrap_or(0) != arrived
        {
            return Err(Error::InvalidConfig("conflicting segment parent".into()));
        }
        // Reserve a slot for every distinct reference, including the declared root.
        let known = |id: &LensAtomId| {
            id == &self.start.root
                || self.ids.contains_key(id)
                || self.parent_of.contains_key(id)
                || self.waiting_for.contains_key(id)
        };
        if parent.is_some_and(|id| children.contains(id)) {
            return Err(Error::InvalidConfig("cycle in segment tree".into()));
        }
        let extra = node
            .child_refs
            .iter()
            .chain(parent)
            .chain([&node.id])
            .filter(|id| !known(id))
            .count();
        if self.referenced + extra > self.start.node_count {
            return Err(Error::InvalidConfig(
                "segment references exceed node count".into(),
            ));
        }
        // Only a child already named in the tree could close a longer cycle.
        if node.child_refs.iter().any(known) {
            let mut cursor = parent;
            while let Some(id) = cursor {
                if children.contains(id) {
                    return Err(Error::InvalidConfig("cycle in segment tree".into()));
                }
                cursor = self
                    .ids
                    .get(id)
                    .and_then(|&i| self.nodes[i].parent.as_ref())
                    .or_else(|| self.parent_of.get(id));
            }
        }
        // Publish both sides of the relationship only after checking the entire element.
        self.referenced += extra;
        if let Some(parent) = parent
            && !self.ids.contains_key(parent)
        {
            *self.waiting_for.entry(parent.clone()).or_default() += 1;
        }
        self.waiting_for.remove(&node.id);
        for id in &node.child_refs {
            self.parent_of.insert(id.clone(), node.id.clone());
        }
        self.ids.insert(node.id.clone(), self.nodes.len());
        self.nodes.push(node);
        Ok(())
    }

    fn complete(&self, update: &GeneratedUiCardStateUpdate) -> Result<GeneratedUiRender> {
        let start = &self.start;
        let model = &update.data_model;
        let mismatch = |what: &str| -> Result<GeneratedUiRender> {
            Err(Error::InvalidConfig(format!(
                "generated-ui card_state_update {what} must match card_start"
            )))
        };
        if update.card_id != start.card_id {
            return mismatch("card_id");
        }
        if model.root != start.root {
            return mismatch("root");
        }
        if model.catalog != start.catalog {
            return mismatch("catalog");
        }
        if model.catalog_version != start.catalog_version {
            return mismatch("catalogVersion");
        }
        if model.node_count != start.node_count {
            return mismatch("node count");
        }
        if self.nodes.len() != start.node_count {
            return Err(Error::InvalidConfig(
                "generated-ui card_element count must match card_start node count".to_string(),
            ));
        }
        let render = GeneratedUiRender {
            protocol_version: start.protocol_version,
            catalog: start.catalog.clone(),
            catalog_version: start.catalog_version.clone(),
            card_id: start.card_id.clone(),
            root: start.root.clone(),
            fallback_text: start.fallback_text.clone(),
            nodes: self.nodes.clone(),
            actions: model.actions.clone(),
            state: model.state.clone(),
            lifecycle: model.lifecycle.clone(),
        };
        render.validate()?;
        Ok(render)
    }

    fn partial(&self) -> GeneratedUiPartialTree {
        let arrived = self
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect::<HashMap<_, _>>();
        let mut nodes = Vec::new();
        let mut visited = HashSet::new();
        let mut stack = vec![self.start.root.as_str()];
        while let Some(id) = stack.pop() {
            let Some(node) = arrived.get(id) else {
                continue;
            };
            if !visited.insert(id) {
                continue;
            }
            let unavailable = node
                .child_refs
                .iter()
                .filter(|child| !arrived.contains_key(child.as_str()))
                .cloned()
                .collect();
            stack.extend(
                node.child_refs
                    .iter()
                    .rev()
                    .map(LensAtomId::as_str)
                    .filter(|child| arrived.contains_key(child)),
            );
            nodes.push(GeneratedUiPartialNode {
                node: (*node).clone(),
                unavailable,
                provisional: false,
            });
        }
        GeneratedUiPartialTree {
            card_id: self.start.card_id.clone(),
            catalog: self.start.catalog.clone(),
            catalog_version: self.start.catalog_version.clone(),
            root: self.start.root.clone(),
            fallback_text: self.start.fallback_text.clone(),
            nodes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::atom::{CollectionAtom, LensAtom, LensNode, ThrobberAtom};
    use super::super::GeneratedUiCard;

    fn id(value: &str) -> LensAtomId {
        LensAtomId::new(value).expect("a node id")
    }

    fn render_id(value: &str) -> LensRenderId {
        LensRenderId::new(value).expect("a render id")
    }

    fn two_node_render(card: &str) -> GeneratedUiRender {
        let text = |value: &str| LensText::new(value).expect("a lens text");
        let mut root = LensNode::with_fallback_text(
            id("root"),
            LensAtom::Sheet(CollectionAtom { title: text("Card"), rows: Vec::new() }),
            text("Card fallback"),
        );
        root.children.push(LensNode::with_fallback_text(
            id("body"),
            LensAtom::Throbber(ThrobberAtom { label: text("loading") }),
            text("Body"),
        ));
        GeneratedUiCard::card(render_id(card), root).unwrap().render().unwrap()
    }

    #[test]
    fn the_free_text_of_a_stream_is_held_to_its_ceiling_in_code() {
        let mut stream = GeneratedUiStream::new();
        let line = "a".repeat(STREAM_TEXT_CEILING_BYTES / 4);
        for _ in 0..3 {
            stream.push_json(&line).expect("free text under the ceiling");
        }
        let refused = stream.push_json(&line).expect_err("free text at the ceiling");
        assert_eq!(
            refused,
            Error::InvalidConfig(format!(
                "generated-ui stream free text must be at most {STREAM_TEXT_CEILING_BYTES} bytes (lens.stream.text_bytes_max)"
            ))
        );
        assert!(matches!(stream.outcome(), GeneratedUiStreamOutcome::Text(text) if text.len() < STREAM_TEXT_CEILING_BYTES), "a refused line is not kept");
    }

    #[test]
    fn free_text_ceiling_is_inclusive_and_counts_emitted_newlines() {
        use GeneratedUiStreamOutcome::Text;

        let limit = STREAM_TEXT_CEILING_BYTES;
        let line = "x".repeat(limit + 1);
        let mut single = GeneratedUiStream::new();
        assert!(single.push_json(&line).is_err());
        assert_eq!(single.outcome(), Text(String::new()));
        single.push_json(&line[..limit]).unwrap();
        assert!(matches!(single.outcome(), Text(text) if text.len() == limit));

        let mut pair = GeneratedUiStream::new();
        pair.push_json("a").unwrap();
        assert!(pair.push_json(&line[..limit - 1]).is_err());
        assert_eq!(pair.outcome(), Text("a".into()));
        pair.push_json(&line[..limit - 2]).unwrap();
        assert!(matches!(
            pair.outcome(),
            Text(text) if text.len() == limit && text.starts_with("a\n")
        ));
    }

    #[test]
    fn unsupported_card_start_turns_the_stream_into_its_fallback() {
        let mut stream = GeneratedUiStream::new();
        stream
            .push_json(r#"{"segment": "card_start", "payload": {"protocolVersion": 999, "fallbackText": "old card"}}"#)
            .unwrap();
        stream.push_json(r#"{"segment": "card_element", "payload": {"protocolVersion": 999}}"#).unwrap();
        let GeneratedUiStreamOutcome::Fallback(fallback) = stream.outcome() else {
            panic!("an unknown version reads as its fallback text");
        };
        assert_eq!(fallback.fallback_text.as_str(), "old card");
        let mut current = GeneratedUiStream::new();
        let error = current
            .push_json(r#"{"segment": "card_element", "payload": {"protocolVersion": 999}}"#)
            .unwrap_err();
        assert!(error.to_string().contains("unsupported generated-ui wire version 999"));
    }

    #[test]
    fn segment_stream_rejects_incoherent_sequences() {
        let segments = two_node_render("card-1").segments();
        let refused = |segments: Vec<GeneratedUiSegment>| {
            let mut stream = GeneratedUiStream::new();
            let taken = segments.into_iter().try_for_each(|segment| stream.push(segment));
            taken.and_then(|()| stream.into_render()).is_err()
        };
        assert!(!refused(segments.clone()), "the whole stream reads");
        let mut foreign_element = segments.clone();
        let GeneratedUiSegment::CardElement(element) = &mut foreign_element[1] else { panic!("an element") };
        element.card_id = render_id("foreign-card");
        assert!(refused(foreign_element), "an element of another card");
        let mut edits: Vec<fn(&mut GeneratedUiCardStateUpdate)> = Vec::new();
        edits.push(|state| state.data_model.root = LensAtomId::new("foreign-root").unwrap());
        edits.push(|state| state.card_id = LensRenderId::new("foreign-card").unwrap());
        edits.push(|state| state.data_model.node_count += 1);
        for edit in edits {
            let mut changed = segments.clone();
            let Some(GeneratedUiSegment::CardStateUpdate(state)) = changed.last_mut() else { panic!("a state update") };
            edit(state);
            assert!(refused(changed), "the state update must agree with card_start");
        }
        let mut duplicate_start = segments.clone();
        duplicate_start.insert(1, duplicate_start[0].clone());
        assert!(refused(duplicate_start), "exactly one card_start");
        let mut state_first = segments.clone();
        let state = state_first.pop().unwrap();
        state_first.insert(1, state);
        assert!(refused(state_first), "the state update comes after every element");
        let mut missing_element = segments.clone();
        missing_element.remove(1);
        assert!(refused(missing_element), "the element count matches node_count");
        let mut missing_state = segments;
        missing_state.pop();
        assert!(refused(missing_state), "the stream ends with card_state_update");
    }

    #[test]
    fn patch_profile_refines_in_place_and_keeps_the_card() {
        let before = two_node_render("card-1");
        let mut after = before.clone();
        after.nodes[1].fallback_text = LensText::new("Body refined").unwrap();
        let patch = |card: &str| GeneratedUiCardStatePatch {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            card_id: render_id(card),
            patch: vec![GeneratedUiJsonPatchOperation::Replace {
                path: "/nodes/body".to_string(),
                value: serde_json::to_value(&after.nodes[1]).unwrap(),
            }],
        };
        let mut stream = GeneratedUiStream::new();
        for segment in before.segments_for_profile(GeneratedUiStreamProfile::Patch) {
            stream.push(segment).unwrap();
        }
        let foreign = GeneratedUiSegment::CardStatePatch(patch("card-2"));
        assert!(stream.push(foreign).is_err(), "a patch never crosses cards");
        stream.push(GeneratedUiSegment::CardStatePatch(patch("card-1"))).unwrap();
        assert_eq!(stream.into_render().unwrap(), after);
    }

    #[test]
    fn fallback_ignores_later_non_segment_lines_without_spending_text_budget() {
        let mut stream = GeneratedUiStream::new();
        stream
            .push_json(
                r#"{"segment": "card_start", "payload": {"protocolVersion": 999, "fallbackText": "old card"}}"#,
            )
            .unwrap();
        let huge = "x".repeat(STREAM_TEXT_CEILING_BYTES);
        for _ in 0..2 {
            stream
                .push_json(&huge)
                .expect("fallback leaves later non-segment lines unread");
        }
        stream
            .push_json("{not valid json")
            .expect("fallback ignores later non-JSON lines");
        assert!(
            stream.text.is_empty(),
            "fallback must not spend free-text budget"
        );
        let GeneratedUiStreamOutcome::Fallback(fallback) = stream.outcome() else {
            panic!("stream stays in fallback");
        };
        assert_eq!(fallback.fallback_text.as_str(), "old card");
    }
}
