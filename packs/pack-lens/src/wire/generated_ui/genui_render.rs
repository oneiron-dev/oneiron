// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_render.rs @ fc850abbb26
//! Flat render validation, segment framing and reassembly, and segment wire validators.

use super::genui_app_catalog::catalog_version_or_kit;
use super::genui_state::{
    validate_generated_ui_interactivity, validate_generated_ui_state_bindings,
};
use super::{
    GENERATED_UI_WIRE_VERSION, GeneratedUiActionDeclaration, GeneratedUiCardLifecycle,
    GeneratedUiCardReady, GeneratedUiCardStatePatch, GeneratedUiCardStateSnapshot,
    GeneratedUiCatalog, GeneratedUiCatalogVersion, GeneratedUiStateSnapshot, GeneratedUiStream,
    GeneratedUiStreamProfile, LensElementRef, SelfUiBinding,
};
use crate::wire::atom::{LensAtom, LensText};
use crate::wire::validate::{
    validate_generated_ui_node_count, validate_generated_ui_protocol_version,
    validate_required_lens_text,
};
use crate::wire::wire_ids::{LensAtomId, LensHandleRef, LensRenderId};
use crate::{Error, Result};
use serde::{Deserialize, Deserializer, Serialize, de};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedUiRender {
    pub protocol_version: u16,
    pub catalog: GeneratedUiCatalog,
    /// The semver of the component set this render targets (FIX 9893), apart
    /// from the lens body's kit and apps-contract stamps.
    pub catalog_version: GeneratedUiCatalogVersion,
    pub card_id: LensRenderId,
    pub root: LensAtomId,
    /// The whole card as text: what a reader that does not know this
    /// `protocolVersion` shows (FIX 7967). The root node's `fallbackText`.
    pub fallback_text: LensText,
    pub nodes: Vec<GeneratedUiNode>,
    pub actions: Vec<GeneratedUiActionDeclaration>,
    #[serde(rename = "$state")]
    pub state: GeneratedUiStateSnapshot,
    pub lifecycle: GeneratedUiCardLifecycle,
}

impl GeneratedUiRender {
    pub fn new(
        card_id: LensRenderId,
        catalog: GeneratedUiCatalog,
        catalog_version: GeneratedUiCatalogVersion,
        root: LensAtomId,
        nodes: Vec<GeneratedUiNode>,
    ) -> Result<Self> {
        Self::interactive(
            card_id,
            catalog,
            catalog_version,
            root,
            nodes,
            Vec::new(),
            GeneratedUiStateSnapshot::default(),
            GeneratedUiCardLifecycle::initial(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn interactive(
        card_id: LensRenderId,
        catalog: GeneratedUiCatalog,
        catalog_version: GeneratedUiCatalogVersion,
        root: LensAtomId,
        nodes: Vec<GeneratedUiNode>,
        actions: Vec<GeneratedUiActionDeclaration>,
        state: GeneratedUiStateSnapshot,
        lifecycle: GeneratedUiCardLifecycle,
    ) -> Result<Self> {
        let render = Self {
            protocol_version: GENERATED_UI_WIRE_VERSION,
            catalog,
            catalog_version,
            card_id,
            fallback_text: root_fallback_text(&nodes, &root),
            root,
            nodes,
            actions,
            state,
            lifecycle,
        };
        render.validate()?;
        Ok(render)
    }

    /// Today's full-model stream: `card_start`, one `card_element` per node,
    /// then `card_state_update` with the whole data model.
    #[must_use]
    pub fn segments(&self) -> Vec<GeneratedUiSegment> {
        let mut segments = Vec::with_capacity(self.nodes.len() + 2);
        segments.push(GeneratedUiSegment::CardStart(GeneratedUiCardStart {
            protocol_version: self.protocol_version,
            catalog: self.catalog.clone(),
            catalog_version: self.catalog_version.clone(),
            card_id: self.card_id.clone(),
            root: self.root.clone(),
            node_count: self.nodes.len(),
            fallback_text: self.fallback_text.clone(),
        }));
        segments.extend(self.nodes.iter().cloned().map(|node| {
            GeneratedUiSegment::CardElement(Box::new(GeneratedUiCardElement {
                protocol_version: self.protocol_version,
                card_id: self.card_id.clone(),
                node,
            }))
        }));
        segments.push(GeneratedUiSegment::CardStateUpdate(
            GeneratedUiCardStateUpdate {
                protocol_version: self.protocol_version,
                card_id: self.card_id.clone(),
                data_model: GeneratedUiDataModel {
                    root: self.root.clone(),
                    node_count: self.nodes.len(),
                    catalog: self.catalog.clone(),
                    catalog_version: self.catalog_version.clone(),
                    actions: self.actions.clone(),
                    state: self.state.clone(),
                    lifecycle: self.lifecycle.clone(),
                },
            },
        ));
        segments
    }

    /// The stream `profile` frames this render as (FIX 7968). The patch
    /// profile sends today's full-model stream, then `card_ready`; the card
    /// renders at its `card_state_update` as before, and ready waits on
    /// nothing.
    #[must_use]
    pub fn segments_for_profile(
        &self,
        profile: GeneratedUiStreamProfile,
    ) -> Vec<GeneratedUiSegment> {
        let mut segments = self.segments();
        if profile == GeneratedUiStreamProfile::Patch {
            segments.push(GeneratedUiSegment::CardReady(GeneratedUiCardReady {
                protocol_version: self.protocol_version,
                card_id: self.card_id.clone(),
            }));
        }
        segments
    }

    pub fn json_lines(&self) -> Result<Vec<String>> {
        self.segments()
            .iter()
            .map(GeneratedUiSegment::to_json_line)
            .collect()
    }

    /// Reassemble a complete stream: exactly one `card_start`, its elements,
    /// one `card_state_update`, then any `card_ready`, `card_state_patch` and
    /// `card_state_snapshot` refinements, through the one incremental
    /// [`GeneratedUiStream`] a partial reader also uses.
    pub fn from_segments(segments: &[GeneratedUiSegment]) -> Result<Self> {
        let mut stream = GeneratedUiStream::new();
        for segment in segments {
            stream.push(segment.clone())?;
        }
        stream.into_render()
    }

    pub(in crate::wire) fn validate(&self) -> Result<()> {
        if self.protocol_version != GENERATED_UI_WIRE_VERSION {
            return Err(Error::InvalidConfig(format!(
                "unsupported generated-ui wire version {}",
                self.protocol_version
            )));
        }
        self.lifecycle.validate()?;
        validate_required_lens_text("generated-ui render fallbackText", &self.fallback_text)?;
        if self.nodes.is_empty() {
            return Err(Error::InvalidConfig(
                "generated-ui flat tree must contain at least one node".to_string(),
            ));
        }

        let mut ids = HashSet::with_capacity(self.nodes.len());
        let mut id_to_index = HashMap::with_capacity(self.nodes.len());
        for node in &self.nodes {
            node.validate()?;
            if !ids.insert(node.id.as_str()) {
                return Err(Error::InvalidConfig(
                    "generated-ui flat nodes must not contain duplicate ids".to_string(),
                ));
            }
            id_to_index.insert(node.id.as_str(), id_to_index.len());
        }
        let root_index = *id_to_index.get(self.root.as_str()).ok_or_else(|| {
            Error::InvalidConfig("generated-ui root must reference a declared node".to_string())
        })?;

        let mut rootless_count = 0usize;
        let mut claimed_parents = HashMap::with_capacity(self.nodes.len().saturating_sub(1));
        for node in &self.nodes {
            match node.parent.as_ref() {
                Some(parent) => {
                    if !ids.contains(parent.as_str()) {
                        return Err(Error::InvalidConfig(
                            "generated-ui parent refs must reference declared nodes".to_string(),
                        ));
                    }
                }
                None => {
                    rootless_count += 1;
                    if node.id != self.root {
                        return Err(Error::InvalidConfig(
                            "generated-ui flat tree must have exactly one root".to_string(),
                        ));
                    }
                }
            }

            let mut local_children = HashSet::with_capacity(node.child_refs.len());
            for child_ref in &node.child_refs {
                let Some(child_index) = id_to_index.get(child_ref.as_str()) else {
                    return Err(Error::InvalidConfig(
                        "generated-ui child refs must reference declared nodes".to_string(),
                    ));
                };
                if child_ref == &node.id {
                    return Err(Error::InvalidConfig(
                        "generated-ui child refs must not reference their own node".to_string(),
                    ));
                }
                if !local_children.insert(child_ref.as_str()) {
                    return Err(Error::InvalidConfig(
                        "generated-ui child refs must not contain duplicates".to_string(),
                    ));
                }
                let child = &self.nodes[*child_index];
                if child.parent.as_ref().map(LensAtomId::as_str) != Some(node.id.as_str()) {
                    return Err(Error::InvalidConfig(
                        "generated-ui child refs must agree with child parent refs".to_string(),
                    ));
                }
                if claimed_parents
                    .insert(child_ref.as_str(), node.id.as_str())
                    .is_some()
                {
                    return Err(Error::InvalidConfig(
                        "generated-ui flat nodes must have at most one parent".to_string(),
                    ));
                }
            }
        }
        if rootless_count != 1 || self.nodes[root_index].parent.is_some() {
            return Err(Error::InvalidConfig(
                "generated-ui flat tree must have exactly one root".to_string(),
            ));
        }
        for node in &self.nodes {
            if let Some(parent) = node.parent.as_ref() {
                // Every child ref already named its child's own parent above, so the
                // parent lists this node exactly when some node claimed it: one lookup,
                // not a scan of the parent's child refs per child.
                if claimed_parents.get(node.id.as_str()) != Some(&parent.as_str()) {
                    return Err(Error::InvalidConfig(
                        "generated-ui parent refs must agree with parent child refs".to_string(),
                    ));
                }
            }
        }

        let mut visited = HashSet::with_capacity(self.nodes.len());
        let mut stack = vec![root_index];
        while let Some(node_index) = stack.pop() {
            let node = &self.nodes[node_index];
            if !visited.insert(node.id.as_str()) {
                return Err(Error::InvalidConfig(
                    "generated-ui flat tree must not contain cycles".to_string(),
                ));
            }
            for child_ref in node.child_refs.iter().rev() {
                stack.push(id_to_index[child_ref.as_str()]);
            }
        }
        if visited.len() != self.nodes.len() {
            return Err(Error::InvalidConfig(
                "generated-ui flat tree must not contain orphan nodes".to_string(),
            ));
        }
        validate_generated_ui_interactivity(
            &LensElementRef::collect_flat(&self.nodes),
            &self.actions,
            &self.state,
        )
    }

    /// Carries `previous`, the `$state` of the card this render replaces,
    /// into this render's `$state`, key by key: a live re-render of the same subscription keeps
    /// what the person set. A key carries where this render declares it
    /// with a value of the same kind and every `$bind` on the card accepts
    /// the carried value, so a control never draws an option it no longer
    /// offers or a step off its grid. Any other key keeps this render's
    /// initial value, and a key only `previous` holds is dropped. Answers
    /// how many keys carried.
    pub fn carry_state(&mut self, previous: &GeneratedUiStateSnapshot) -> usize {
        let elements = LensElementRef::collect_flat(&self.nodes);
        // Every `$bind` of the card by the key it reads, made once: a carried value is asked of the controls bound
        // to its own key alone, so the work is linear in the keys and the bindings.
        let mut bound = std::collections::BTreeMap::<_, Vec<_>>::new();
        for node in &self.nodes {
            if let LensAtom::SelfUi(control) = &node.atom {
                for binding in &node.state_bindings {
                    bound.entry(&binding.state_key).or_default().push((control, binding.property));
                }
            }
        }
        let mut values = self.state.values().clone();
        let mut carried = 0;
        for (key, value) in previous.values() {
            let same_kind = values.get(key).is_some_and(|declared| std::mem::discriminant(declared) == std::mem::discriminant(value));
            let fits = bound.get(key).into_iter().flatten().all(|(control, property)| property.accepts(value) && control.accepts_bound_value(*property, value).is_ok());
            if same_kind && fits {
                values.insert(key.clone(), value.clone());
                carried += 1;
            }
        }
        // The whole card is proved ONCE against what carried: an app component's expressions read `$state` too.
        let candidate: GeneratedUiStateSnapshot = values.into_iter().collect();
        if validate_generated_ui_state_bindings(&elements, &candidate).is_ok() {
            self.state = candidate;
            return carried;
        }
        // Only when that proof fails is each key tried by itself against the whole card, as the old wire did.
        let mut state = self.state.clone();
        let mut carried = 0;
        for (key, value) in previous.values() {
            let Some(declared) = state.get(key) else {
                continue;
            };
            if std::mem::discriminant(declared) != std::mem::discriminant(value) {
                continue;
            }
            let mut values = state.values().clone();
            values.insert(key.clone(), value.clone());
            let candidate: GeneratedUiStateSnapshot = values.into_iter().collect();
            if validate_generated_ui_state_bindings(&elements, &candidate).is_ok() {
                state = candidate;
                carried += 1;
            }
        }
        self.state = state;
        carried
    }
}

impl<'de> Deserialize<'de> for GeneratedUiRender {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiRenderWire {
            protocol_version: u16,
            catalog: GeneratedUiCatalog,
            #[serde(default)]
            catalog_version: Option<GeneratedUiCatalogVersion>,
            card_id: LensRenderId,
            root: LensAtomId,
            #[serde(default)]
            fallback_text: Option<LensText>,
            nodes: Vec<GeneratedUiNode>,
            #[serde(default)]
            actions: Vec<GeneratedUiActionDeclaration>,
            #[serde(rename = "$state", default)]
            state: GeneratedUiStateSnapshot,
            lifecycle: GeneratedUiCardLifecycle,
        }

        let wire = GeneratedUiRenderWire::deserialize(deserializer)?;
        let catalog_version = catalog_version_or_kit(&wire.catalog, wire.catalog_version)
            .map_err(de::Error::custom)?;
        let render = Self {
            protocol_version: wire.protocol_version,
            catalog: wire.catalog,
            catalog_version,
            card_id: wire.card_id,
            fallback_text: wire
                .fallback_text
                .unwrap_or_else(|| root_fallback_text(&wire.nodes, &wire.root)),
            root: wire.root,
            nodes: wire.nodes,
            actions: wire.actions,
            state: wire.state,
            lifecycle: wire.lifecycle,
        };
        render.validate().map_err(de::Error::custom)?;
        Ok(render)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiNode {
    pub id: LensAtomId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<LensAtomId>,
    pub atom: LensAtom,
    pub fallback_text: LensText,
    #[serde(default)]
    pub bindings: Vec<LensHandleRef>,
    #[serde(rename = "$bind", default)]
    pub state_bindings: Vec<SelfUiBinding>,
    #[serde(default)]
    pub child_refs: Vec<LensAtomId>,
}

/// The root node's `fallbackText`: the whole card as text.
fn root_fallback_text(nodes: &[GeneratedUiNode], root: &LensAtomId) -> LensText {
    nodes.iter().find(|node| &node.id == root).map_or_else(
        || LensText::new("generated ui").expect("static fallback is valid"),
        |node| node.fallback_text.clone(),
    )
}

impl GeneratedUiNode {
    pub(super) fn validate(&self) -> Result<()> {
        validate_required_lens_text("generated-ui node fallbackText", &self.fallback_text)?;
        self.atom.validate()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "segment", content = "payload", rename_all = "snake_case")]
pub enum GeneratedUiSegment {
    CardStart(GeneratedUiCardStart),
    CardElement(Box<GeneratedUiCardElement>),
    CardStateUpdate(GeneratedUiCardStateUpdate),
    /// The patch profile's end of generation (FIX 7968).
    CardReady(GeneratedUiCardReady),
    /// An RFC-6902 refinement of the card, its nodes keyed by stable id.
    CardStatePatch(GeneratedUiCardStatePatch),
    /// The whole card again, replacing what the reader holds.
    CardStateSnapshot(Box<GeneratedUiCardStateSnapshot>),
}

impl GeneratedUiSegment {
    pub(in crate::wire) fn validate(&self) -> Result<()> {
        match self {
            Self::CardStart(payload) => payload.validate(),
            Self::CardElement(payload) => payload.validate(),
            Self::CardStateUpdate(payload) => payload.validate(),
            Self::CardReady(payload) => payload.validate(),
            Self::CardStatePatch(payload) => payload.validate(),
            Self::CardStateSnapshot(payload) => payload.validate(),
        }
    }

    /// The card this segment belongs to.
    #[must_use]
    pub fn card_id(&self) -> &LensRenderId {
        match self {
            Self::CardStart(payload) => &payload.card_id,
            Self::CardElement(payload) => &payload.card_id,
            Self::CardStateUpdate(payload) => &payload.card_id,
            Self::CardReady(payload) => &payload.card_id,
            Self::CardStatePatch(payload) => &payload.card_id,
            Self::CardStateSnapshot(payload) => &payload.card_id,
        }
    }

    pub fn to_json_line(&self) -> Result<String> {
        serde_json::to_string(self).map_err(|error| {
            Error::InvalidConfig(format!(
                "generated-ui segment serialization failed: {error}"
            ))
        })
    }
}

impl<'de> Deserialize<'de> for GeneratedUiSegment {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(tag = "segment", content = "payload", rename_all = "snake_case")]
        enum GeneratedUiSegmentWire {
            #[serde(rename = "card_start")]
            Start(GeneratedUiCardStart),
            #[serde(rename = "card_element")]
            Element(Box<GeneratedUiCardElement>),
            #[serde(rename = "card_state_update")]
            StateUpdate(GeneratedUiCardStateUpdate),
            #[serde(rename = "card_ready")]
            Ready(GeneratedUiCardReady),
            #[serde(rename = "card_state_patch")]
            StatePatch(GeneratedUiCardStatePatch),
            #[serde(rename = "card_state_snapshot")]
            StateSnapshot(Box<GeneratedUiCardStateSnapshot>),
        }

        let wire = GeneratedUiSegmentWire::deserialize(deserializer)?;
        let segment = match wire {
            GeneratedUiSegmentWire::Start(payload) => Self::CardStart(payload),
            GeneratedUiSegmentWire::Element(payload) => Self::CardElement(payload),
            GeneratedUiSegmentWire::StateUpdate(payload) => Self::CardStateUpdate(payload),
            GeneratedUiSegmentWire::Ready(payload) => Self::CardReady(payload),
            GeneratedUiSegmentWire::StatePatch(payload) => Self::CardStatePatch(payload),
            GeneratedUiSegmentWire::StateSnapshot(payload) => Self::CardStateSnapshot(payload),
        };
        segment.validate().map_err(de::Error::custom)?;
        Ok(segment)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardStart {
    pub protocol_version: u16,
    pub catalog: GeneratedUiCatalog,
    pub catalog_version: GeneratedUiCatalogVersion,
    pub card_id: LensRenderId,
    pub root: LensAtomId,
    pub node_count: usize,
    pub fallback_text: LensText,
}

impl GeneratedUiCardStart {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)?;
        validate_generated_ui_node_count("generated-ui segment node count", self.node_count)?;
        validate_required_lens_text("generated-ui segment fallbackText", &self.fallback_text)
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCardStart {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiCardStartWire {
            protocol_version: u16,
            catalog: GeneratedUiCatalog,
            #[serde(default)]
            catalog_version: Option<GeneratedUiCatalogVersion>,
            card_id: LensRenderId,
            root: LensAtomId,
            node_count: usize,
            fallback_text: LensText,
        }

        let wire = GeneratedUiCardStartWire::deserialize(deserializer)?;
        let catalog_version = catalog_version_or_kit(&wire.catalog, wire.catalog_version)
            .map_err(de::Error::custom)?;
        let payload = Self {
            protocol_version: wire.protocol_version,
            catalog: wire.catalog,
            catalog_version,
            card_id: wire.card_id,
            root: wire.root,
            node_count: wire.node_count,
            fallback_text: wire.fallback_text,
        };
        payload.validate().map_err(de::Error::custom)?;
        Ok(payload)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardElement {
    pub protocol_version: u16,
    pub card_id: LensRenderId,
    pub node: GeneratedUiNode,
}

impl GeneratedUiCardElement {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)?;
        self.node.validate()
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCardElement {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiCardElementWire {
            protocol_version: u16,
            card_id: LensRenderId,
            node: GeneratedUiNode,
        }

        let wire = GeneratedUiCardElementWire::deserialize(deserializer)?;
        let payload = Self {
            protocol_version: wire.protocol_version,
            card_id: wire.card_id,
            node: wire.node,
        };
        payload.validate().map_err(de::Error::custom)?;
        Ok(payload)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiCardStateUpdate {
    pub protocol_version: u16,
    pub card_id: LensRenderId,
    pub data_model: GeneratedUiDataModel,
}

impl GeneratedUiCardStateUpdate {
    pub(super) fn validate(&self) -> Result<()> {
        validate_generated_ui_protocol_version(self.protocol_version)?;
        self.data_model.validate()
    }
}

impl<'de> Deserialize<'de> for GeneratedUiCardStateUpdate {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiCardStateUpdateWire {
            protocol_version: u16,
            card_id: LensRenderId,
            data_model: GeneratedUiDataModel,
        }

        let wire = GeneratedUiCardStateUpdateWire::deserialize(deserializer)?;
        let payload = Self {
            protocol_version: wire.protocol_version,
            card_id: wire.card_id,
            data_model: wire.data_model,
        };
        payload.validate().map_err(de::Error::custom)?;
        Ok(payload)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiDataModel {
    pub root: LensAtomId,
    pub node_count: usize,
    pub catalog: GeneratedUiCatalog,
    pub catalog_version: GeneratedUiCatalogVersion,
    pub actions: Vec<GeneratedUiActionDeclaration>,
    #[serde(rename = "$state")]
    pub state: GeneratedUiStateSnapshot,
    pub lifecycle: GeneratedUiCardLifecycle,
}

impl GeneratedUiDataModel {
    pub(in crate::wire) fn validate(&self) -> Result<()> {
        self.lifecycle.validate()?;
        validate_generated_ui_node_count("generated-ui data model node count", self.node_count)?;
        for declaration in &self.actions {
            declaration.validate()?;
        }
        Ok(())
    }
}

impl<'de> Deserialize<'de> for GeneratedUiDataModel {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct GeneratedUiDataModelWire {
            root: LensAtomId,
            node_count: usize,
            catalog: GeneratedUiCatalog,
            #[serde(default)]
            catalog_version: Option<GeneratedUiCatalogVersion>,
            #[serde(default)]
            actions: Vec<GeneratedUiActionDeclaration>,
            #[serde(rename = "$state", default)]
            state: GeneratedUiStateSnapshot,
            lifecycle: GeneratedUiCardLifecycle,
        }

        let wire = GeneratedUiDataModelWire::deserialize(deserializer)?;
        let catalog_version = catalog_version_or_kit(&wire.catalog, wire.catalog_version)
            .map_err(de::Error::custom)?;
        let data_model = Self {
            root: wire.root,
            node_count: wire.node_count,
            catalog: wire.catalog,
            catalog_version,
            actions: wire.actions,
            state: wire.state,
            lifecycle: wire.lifecycle,
        };
        data_model.validate().map_err(de::Error::custom)?;
        Ok(data_model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::GeneratedUiCard;
    use crate::wire::atom::{CollectionAtom, LensNode, ThrobberAtom};

    fn id(value: &str) -> LensAtomId {
        LensAtomId::new(value).expect("a node id")
    }

    fn text(value: &str) -> LensText {
        LensText::new(value).expect("a lens text")
    }

    /// A root with `children` throbbers under it, rendered flat.
    fn wide_render(children: usize) -> GeneratedUiRender {
        let mut root = LensNode::with_fallback_text(
            id("root"),
            LensAtom::Sheet(CollectionAtom { title: text("Card"), rows: Vec::new() }),
            text("Card fallback"),
        );
        for index in 0..children {
            root.children.push(LensNode::with_fallback_text(
                id(&format!("child-{index}")),
                LensAtom::Throbber(ThrobberAtom { label: text("loading") }),
                text("Child"),
            ));
        }
        GeneratedUiCard::card(LensRenderId::new("card-1").unwrap(), root).unwrap().render().unwrap()
    }

    fn refusal(render: &GeneratedUiRender) -> String {
        render.validate().unwrap_err().to_string()
    }

    #[test]
    fn flat_tree_refuses_every_broken_link_with_the_old_text() {
        let render = wide_render(2);
        render.validate().unwrap();
        let mut duplicate = render.clone();
        duplicate.nodes[2].id = id("child-0");
        assert!(refusal(&duplicate).contains("must not contain duplicate ids"));
        let mut unlisted = render.clone();
        unlisted.nodes[0].child_refs.pop();
        assert!(refusal(&unlisted).contains("parent refs must agree with parent child refs"));
        let mut foreign_child = render.clone();
        foreign_child.nodes[1].child_refs.push(id("child-1"));
        assert!(refusal(&foreign_child).contains("child refs must agree with child parent refs"));
        let mut self_child = render.clone();
        self_child.nodes[0].child_refs.push(id("root"));
        assert!(refusal(&self_child).contains("must not reference their own node"));
        let mut two_roots = render.clone();
        two_roots.nodes[2].parent = None;
        two_roots.nodes[0].child_refs.pop();
        assert!(refusal(&two_roots).contains("must have exactly one root"));
        let mut missing_root = render.clone();
        missing_root.root = id("nowhere");
        assert!(refusal(&missing_root).contains("root must reference a declared node"));
        let mut empty = render;
        empty.nodes.clear();
        assert!(refusal(&empty).contains("must contain at least one node"));
    }

    #[test]
    fn wide_tree_validates_and_round_trips_through_json_lines() {
        let render = wide_render(200);
        render.validate().unwrap();
        let lines = render.json_lines().unwrap();
        assert_eq!(lines.len(), 201 + 2, "card_start, one element per node, card_state_update");
        let segments = lines
            .iter()
            .map(|line| serde_json::from_str::<GeneratedUiSegment>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(GeneratedUiRender::from_segments(&segments).unwrap(), render);
        let decoded: GeneratedUiRender =
            serde_json::from_str(&serde_json::to_string(&render).unwrap()).unwrap();
        assert_eq!(decoded, render);
        assert_eq!(
            render.segments_for_profile(GeneratedUiStreamProfile::Patch).len(),
            render.segments().len() + 1
        );
    }

    mod carry_state {
        //! A live re-render of the same card carries the replaced card's `$state` over, key by key, where the new
        //! render declares the key with the same kind and its `$bind`s accept the value; any other key keeps the
        //! new render's initial value, and a key the new render does not declare is dropped.
        use super::{id, text};
        use crate::wire::atom::{CollectionAtom, FiniteF64, LensAtom, LensNode};
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiActionDeclaration, GeneratedUiActionTier, GeneratedUiCard,
            GeneratedUiRender, GeneratedUiStateSnapshot, SelfUiBindableProperty, SelfUiBinding,
            SelfUiStateValue,
        };
        use crate::wire::self_ui::{SegmentedControl, SelfUiAction, SelfUiControl, SelfUiOption};
        use crate::wire::wire_ids::{LensRenderId, SelfUiActionId, SelfUiControlId, SelfUiOptionValue, SelfUiStateKey};

        fn token(value: &str) -> SelfUiStateValue {
            SelfUiStateValue::Token(SelfUiOptionValue::new(value).expect("option value"))
        }

        fn note(value: &str) -> SelfUiStateValue {
            SelfUiStateValue::Text(text(value))
        }

        fn state(entries: Vec<(&str, SelfUiStateValue)>) -> GeneratedUiStateSnapshot {
            entries.into_iter().map(|(key, value)| (SelfUiStateKey::new(key).expect("state key"), value)).collect()
        }

        fn pace_action() -> SelfUiAction {
            SelfUiAction { command: SelfUiActionId::new("pace.set").expect("action id"), args: Vec::new() }
        }

        /// A walk-planner card: a segmented control offering `paces`, its selection bound to the `pace` key.
        fn planner(paces: &[&str], initial: GeneratedUiStateSnapshot) -> GeneratedUiRender {
            let mut pace = LensNode::with_fallback_text(
                id("pace"),
                LensAtom::SelfUi(SelfUiControl::Segmented(SegmentedControl {
                    id: SelfUiControlId::new("pace").expect("control id"),
                    label: text("Pace"),
                    options: paces
                        .iter()
                        .map(|value| SelfUiOption { value: SelfUiOptionValue::new(*value).expect("option value"), label: text(value) })
                        .collect(),
                    selected: None,
                    action: pace_action(),
                })),
                text("Pace"),
            );
            pace.state_bindings = vec![SelfUiBinding {
                state_key: SelfUiStateKey::new("pace").expect("state key"),
                property: SelfUiBindableProperty::Selected,
            }];
            let mut root = LensNode::with_fallback_text(
                id("root"),
                LensAtom::Sheet(CollectionAtom { title: text("Walk"), rows: Vec::new() }),
                text("Walk"),
            );
            root.children = vec![pace];
            GeneratedUiCard::interactive(
                LensRenderId::new("walk-planner").expect("card id"),
                GeneratedLens::new(root).expect("generated lens"),
                vec![GeneratedUiActionDeclaration {
                    element_id: id("pace"),
                    action_id: SelfUiActionId::new("pace.set").expect("action id"),
                    tier: GeneratedUiActionTier::Local,
                    action: pace_action(),
                }],
                initial,
            )
            .expect("a planner card")
            .render()
            .expect("render")
        }

        /// What the person set on the card the re-render replaces.
        fn previous() -> GeneratedUiStateSnapshot {
            state(vec![("pace", token("brisk")), ("note", note("after lunch"))])
        }

        #[test]
        fn many_keys_carry_in_one_pass_and_a_value_a_control_no_longer_offers_stays_behind() {
            let names: Vec<String> = (0..300).map(|n| format!("note{n}")).collect();
            let with = |pace: &str, words: &str| state(names.iter().map(|name| (name.as_str(), note(words))).chain([("pace", token(pace))]).collect());
            let mut render = planner(&["easy"], with("easy", "none yet"));
            assert_eq!(render.carry_state(&with("brisk", "after lunch")), 300);
            assert_eq!(render.state, with("easy", "after lunch"));
        }

        #[test]
        fn a_re_render_carries_each_key_it_declares_with_the_same_kind() {
            let mut render = planner(&["easy", "brisk"], state(vec![("pace", token("easy")), ("note", note("none yet"))]));
            assert_eq!(render.carry_state(&previous()), 2);
            assert_eq!(render.state, previous());
            let wire = serde_json::to_value(&render).expect("serialize render");
            let decoded: GeneratedUiRender = serde_json::from_value(wire).expect("the carried render decodes");
            assert_eq!(decoded.state, previous());
        }

        #[test]
        fn a_key_whose_kind_changed_keeps_the_new_renders_value() {
            let count = SelfUiStateValue::Number(FiniteF64::new(3.0).expect("finite"));
            let mut render = planner(&["easy", "brisk"], state(vec![("pace", token("easy")), ("note", count.clone())]));
            assert_eq!(render.carry_state(&previous()), 1);
            assert_eq!(render.state, state(vec![("pace", token("brisk")), ("note", count)]));
        }

        #[test]
        fn a_value_the_new_control_no_longer_offers_is_not_carried() {
            let mut render = planner(&["easy", "steady"], state(vec![("pace", token("easy")), ("note", note("none yet"))]));
            assert_eq!(render.carry_state(&previous()), 1);
            assert_eq!(render.state, state(vec![("pace", token("easy")), ("note", note("after lunch"))]));
        }

        #[test]
        fn a_key_the_new_render_does_not_declare_is_dropped() {
            let mut render = planner(&["easy", "brisk"], state(vec![("pace", token("easy")), ("north", SelfUiStateValue::Bool(false))]));
            assert_eq!(render.carry_state(&previous()), 1);
            assert_eq!(render.state, state(vec![("pace", token("brisk")), ("north", SelfUiStateValue::Bool(false))]));
        }
    }

    mod interpolation_state_key {
        //! A text block's interpolation reads one `$state` key the card declares, of a kind with one text form
        //! (a number, a text, a token); a card, or a decoded render, whose text reads any other key is refused.
        use crate::wire::atom::{FiniteF64, LensAtom, LensNode, LensText, LensTextSpan, TextBlockAtom};
        use crate::wire::generated_ui::{
            GeneratedLens, GeneratedUiCard, GeneratedUiRender, GeneratedUiStateSnapshot, SelfUiStateValue,
        };
        use crate::wire::wire_ids::{LensAtomId, LensHandleName, LensRenderId, SelfUiStateKey};
        use serde_json::json;

        fn text(value: &str) -> LensText {
            LensText::new(value).expect("lens text")
        }

        fn number(value: f64) -> SelfUiStateValue {
            SelfUiStateValue::Number(FiniteF64::new(value).expect("finite number"))
        }

        /// The designed foot of a store table: `12 of 14 in`, where 12 follows the picks.
        fn foot_count_root(key: &str) -> LensNode {
            LensNode::new(
                LensAtomId::new("foot").expect("atom id"),
                LensAtom::TextBlock(TextBlockAtom {
                    spans: vec![
                        LensTextSpan::Interpolation {
                            key: LensHandleName::new(key).expect("interpolation key"),
                            fallback: text("12"),
                        },
                        LensTextSpan::Literal(text(" of 14 in")),
                    ],
                }),
            )
        }

        fn state(entries: Vec<(&str, SelfUiStateValue)>) -> GeneratedUiStateSnapshot {
            entries
                .into_iter()
                .map(|(key, value)| (SelfUiStateKey::new(key).expect("state key"), value))
                .collect()
        }

        fn foot_count_card(
            key: &str,
            state: GeneratedUiStateSnapshot,
        ) -> Result<GeneratedUiCard, impl std::fmt::Debug> {
            let tree = GeneratedLens::new(foot_count_root(key)).expect("generated lens");
            GeneratedUiCard::interactive(
                LensRenderId::new("stores-card").expect("card id"),
                tree,
                Vec::new(),
                state,
            )
        }

        fn foot_count_render() -> GeneratedUiRender {
            foot_count_card("picked", state(vec![("picked", number(12.0))]))
                .expect("a card whose interpolation reads a declared $state key")
                .render()
                .expect("render")
        }

        #[test]
        fn interpolation_reading_a_declared_state_key_renders() {
            let render = foot_count_render();
            let wire = serde_json::to_value(&render).expect("serialize render");
            assert_eq!(
                wire["nodes"][0]["atom"]["props"]["spans"][0],
                json!({ "type": "interpolation", "value": { "key": "picked", "fallback": "12" } }),
                "the span keeps its key: the client reads $state[key]"
            );
            assert_eq!(
                wire["$state"]["picked"],
                json!({ "type": "number", "value": 12.0 })
            );
            serde_json::from_value::<GeneratedUiRender>(wire).expect("the render decodes again");
        }

        #[test]
        fn interpolation_of_an_undeclared_state_key_is_refused() {
            assert!(
                foot_count_card("picked", GeneratedUiStateSnapshot::default()).is_err(),
                "a card whose text reads a $state key it never declared must not assemble"
            );
            assert!(
                foot_count_card("picked", state(vec![("total", number(14.0))])).is_err(),
                "the interpolation key must be the declared key itself"
            );
        }

        #[test]
        fn interpolation_of_a_bool_state_value_is_refused() {
            let card = foot_count_card(
                "picked",
                state(vec![("picked", SelfUiStateValue::Bool(true))]),
            );
            assert!(card.is_err(), "a bool $state value has no single text form");
        }

        #[test]
        fn interpolation_reading_text_or_token_state_assembles() {
            let as_text = foot_count_card(
                "picked",
                state(vec![("picked", SelfUiStateValue::Text(text("twelve")))]),
            );
            assert!(as_text.is_ok(), "a text value draws as itself");
            let as_token = serde_json::from_value::<SelfUiStateValue>(json!({
                "type": "token",
                "value": "reading-b"
            }))
            .expect("token state value");
            assert!(
                foot_count_card("picked", state(vec![("picked", as_token)])).is_ok(),
                "a token value draws as itself"
            );
        }

        #[test]
        fn decoded_render_naming_an_undeclared_key_is_refused() {
            let mut wire = serde_json::to_value(foot_count_render()).expect("serialize render");
            wire["$state"] = json!({});
            assert!(
                serde_json::from_value::<GeneratedUiRender>(wire).is_err(),
                "a render whose text reads an undeclared $state key must not decode"
            );
        }
    }
}
