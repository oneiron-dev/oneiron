// PORTED FROM crates/oneiron-lens-wire/src/lens/generated_ui/genui_catalog.rs @ fc850abbb26
//! The built-in primitive catalog, surface capability negotiation, and prebuilt card expansion.

use super::genui_app_catalog::catalog_version_or_kit;
use super::genui_expr::{negotiated_props, state_value_json};
use super::{
    GeneratedUiCatalog, GeneratedUiCatalogDescriptor, GeneratedUiCatalogVersion,
    GeneratedUiComponentAtom, GeneratedUiComponentSchema, GeneratedUiExpressionProfile,
    GeneratedUiStateSnapshot, GeneratedUiStreamProfile,
};
use crate::wire::atom::{
    CollectionAtom, LENS_ATOM_KIT_VERSION, LensAtom, LensNode, LensText, LensTextSpan,
    MetaLineAtom, RESULT_SET_ATOM_KIND, TextBlockAtom,
};
use crate::wire::validate::{validate_lens_tree, validate_required_lens_text};
use crate::wire::wire_ids::LensAtomId;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Serialize,
    Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum GeneratedUiPrimitive {
    TextBlock,
    LedgerRow,
    ClaimLine,
    StatusDot,
    Seal,
    MetaLine,
    DossierSection,
    ThreadEntry,
    Sheet,
    Slip,
    Receipt,
    Charter,
    Postmark,
    PackLine,
    AnswerSheet,
    TwoClocks,
    NeighborhoodGraph,
    AsofScrubber,
    Throbber,
    VoiceLine,
    QuickFilter,
    InspectorSheet,
    InspectorRail,
    InspectorTrail,
    SelfUi,
    Media,
    ResultSet,
    /// A component an app catalog declares (FIX 9891). A surface supports one
    /// by declaring it ([`GeneratedUiSurfaceCapabilities::components`]), never
    /// through `primitives`.
    Component,
}

impl GeneratedUiPrimitive {
    /// Every built-in primitive. [`Self::Component`] is not among them: a
    /// surface supports a component by declaring it.
    pub const ALL: &'static [Self] = &[
        Self::TextBlock,
        Self::LedgerRow,
        Self::ClaimLine,
        Self::StatusDot,
        Self::Seal,
        Self::MetaLine,
        Self::DossierSection,
        Self::ThreadEntry,
        Self::Sheet,
        Self::Slip,
        Self::Receipt,
        Self::Charter,
        Self::Postmark,
        Self::PackLine,
        Self::AnswerSheet,
        Self::TwoClocks,
        Self::NeighborhoodGraph,
        Self::AsofScrubber,
        Self::Throbber,
        Self::VoiceLine,
        Self::QuickFilter,
        Self::InspectorSheet,
        Self::InspectorRail,
        Self::InspectorTrail,
        Self::SelfUi,
        Self::Media,
        Self::ResultSet,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TextBlock => "text_block",
            Self::LedgerRow => "ledger_row",
            Self::ClaimLine => "claim_line",
            Self::StatusDot => "status_dot",
            Self::Seal => "seal",
            Self::MetaLine => "meta_line",
            Self::DossierSection => "dossier_section",
            Self::ThreadEntry => "thread_entry",
            Self::Sheet => "sheet",
            Self::Slip => "slip",
            Self::Receipt => "receipt",
            Self::Charter => "charter",
            Self::Postmark => "postmark",
            Self::PackLine => "pack_line",
            Self::AnswerSheet => "answer_sheet",
            Self::TwoClocks => "two_clocks",
            Self::NeighborhoodGraph => "neighborhood_graph",
            Self::AsofScrubber => "asof_scrubber",
            Self::Throbber => "throbber",
            Self::VoiceLine => "voice_line",
            Self::QuickFilter => "quick_filter",
            Self::InspectorSheet => "inspector_sheet",
            Self::InspectorRail => "inspector_rail",
            Self::InspectorTrail => "inspector_trail",
            Self::SelfUi => "self_ui",
            Self::Media => "media",
            Self::ResultSet => RESULT_SET_ATOM_KIND,
            Self::Component => "component",
        }
    }

    /// The catalog version a surface must negotiate before this primitive may be
    /// rendered. Every pre-v3 primitive is pinned to the literal `2` it shipped at, so
    /// bumping [`LENS_ATOM_KIT_VERSION`] can never raise an existing minimum.
    #[must_use]
    pub const fn minimum_catalog_version(self) -> u16 {
        match self {
            Self::ResultSet | Self::Component => 3,
            Self::TextBlock
            | Self::LedgerRow
            | Self::ClaimLine
            | Self::StatusDot
            | Self::Seal
            | Self::MetaLine
            | Self::DossierSection
            | Self::ThreadEntry
            | Self::Sheet
            | Self::Slip
            | Self::Receipt
            | Self::Charter
            | Self::Postmark
            | Self::PackLine
            | Self::AnswerSheet
            | Self::TwoClocks
            | Self::NeighborhoodGraph
            | Self::AsofScrubber
            | Self::Throbber
            | Self::VoiceLine
            | Self::QuickFilter
            | Self::InspectorSheet
            | Self::InspectorRail
            | Self::InspectorTrail
            | Self::SelfUi
            | Self::Media => 2,
        }
    }
}

/// A surface's capability profile: the catalog it draws and
/// that catalog's semver, the built-in primitives it draws up to a kit
/// stamp, the app components it declares, the expression tier it resolves in
/// their props, and its stream profile. The engine lowers each card to it in
/// one pass; a profile nobody negotiated is [`Self::all_atom_kit`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    deny_unknown_fields,
    try_from = "GeneratedUiSurfaceCapabilitiesWire"
)]
pub struct GeneratedUiSurfaceCapabilities {
    pub catalog: GeneratedUiCatalog,
    /// The semver of the component set this surface declares (FIX 9893). It
    /// defaults to the built-in kit's [`GeneratedUiCatalogVersion::lens_atom_kit`];
    /// an app catalog names its own.
    #[serde(default)]
    pub catalog_version: GeneratedUiCatalogVersion,
    /// The highest built-in kit stamp whose primitives this surface draws.
    #[serde(default = "lens_atom_kit_stamp")]
    pub max_catalog_version: u16,
    #[serde(default)]
    pub primitives: Vec<GeneratedUiPrimitive>,
    /// The components the app catalog declares, with their props schemas
    /// (FIX 9891).
    #[serde(default)]
    pub components: Vec<GeneratedUiComponentSchema>,
    /// The expression tier this surface resolves in app-component props
    /// (the second tier of props): `$state` reads, `$cond`, `$template`, and the
    /// `$computed` functions it registered. Without it, a component whose props
    /// hold an expression lowers to text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expressions: Option<GeneratedUiExpressionProfile>,
    #[serde(default)]
    pub stream: GeneratedUiStreamProfile,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub functions: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub theme: Option<ComponentBindings>,
    // Effective pack policy is never a client capability.
    #[serde(skip)]
    limits: crate::wire::bounds::LensLimits,
}

const fn lens_atom_kit_stamp() -> u16 {
    LENS_ATOM_KIT_VERSION
}

/// The profile as it arrives: an app catalog must name its semver, the
/// built-in kit's defaults to its own.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct GeneratedUiSurfaceCapabilitiesWire {
    catalog: GeneratedUiCatalog,
    #[serde(default)]
    catalog_version: Option<GeneratedUiCatalogVersion>,
    #[serde(default = "lens_atom_kit_stamp")]
    max_catalog_version: u16,
    #[serde(default)]
    primitives: Vec<GeneratedUiPrimitive>,
    #[serde(default)]
    components: Vec<GeneratedUiComponentSchema>,
    #[serde(default)]
    expressions: Option<GeneratedUiExpressionProfile>,
    #[serde(default)]
    stream: GeneratedUiStreamProfile,
    #[serde(default)]
    functions: BTreeMap<String, String>,
    #[serde(default)]
    theme: Option<ComponentBindings>,
}

impl TryFrom<GeneratedUiSurfaceCapabilitiesWire> for GeneratedUiSurfaceCapabilities {
    type Error = Error;

    fn try_from(wire: GeneratedUiSurfaceCapabilitiesWire) -> Result<Self> {
        Ok(Self {
            catalog_version: catalog_version_or_kit(&wire.catalog, wire.catalog_version)?,
            catalog: wire.catalog,
            max_catalog_version: wire.max_catalog_version,
            primitives: wire.primitives,
            components: wire.components,
            expressions: wire.expressions,
            stream: wire.stream,
            functions: wire.functions,
            theme: wire.theme,
            limits: crate::wire::bounds::LensLimits::SEED,
        })
    }
}

impl GeneratedUiSurfaceCapabilities {
    #[must_use]
    pub fn new(
        catalog: GeneratedUiCatalog,
        max_catalog_version: u16,
        primitives: Vec<GeneratedUiPrimitive>,
    ) -> Self {
        Self {
            catalog,
            catalog_version: GeneratedUiCatalogVersion::lens_atom_kit(),
            max_catalog_version,
            primitives,
            components: Vec::new(),
            expressions: None,
            stream: GeneratedUiStreamProfile::default(),
            functions: BTreeMap::new(),
            theme: None,
            limits: crate::wire::bounds::LensLimits::SEED,
        }
    }

    #[must_use]
    pub fn all_atom_kit() -> Self {
        let mut surface = Self::new(
            GeneratedUiCatalog::LensAtomKit,
            LENS_ATOM_KIT_VERSION,
            GeneratedUiPrimitive::ALL.to_vec(),
        );
        surface.components = GeneratedUiCatalogDescriptor::lens_atom_kit().components;
        surface
    }

    #[must_use]
    pub fn text_only() -> Self {
        Self::new(
            GeneratedUiCatalog::LensAtomKit,
            LENS_ATOM_KIT_VERSION,
            vec![GeneratedUiPrimitive::TextBlock],
        )
    }

    /// The descriptor this profile names inline: its catalog, semver and
    /// declared components.
    #[must_use]
    pub fn descriptor(&self) -> GeneratedUiCatalogDescriptor {
        GeneratedUiCatalogDescriptor {
            catalog: self.catalog.clone(),
            catalog_version: self.catalog_version.clone(),
            components: self.components.clone(),
        }
    }

    /// Whether this surface draws a built-in primitive. Text always renders.
    /// An app component is decided by [`Self::supports_atom`].
    #[must_use]
    pub fn supports(&self, primitive: GeneratedUiPrimitive) -> bool {
        primitive == GeneratedUiPrimitive::TextBlock
            || (primitive != GeneratedUiPrimitive::Component
                && self.max_catalog_version >= primitive.minimum_catalog_version()
                && self.primitives.contains(&primitive))
    }

    /// Whether this surface draws `atom` as it is on a card holding `state`: a
    /// built-in primitive it supports, or a component its own catalog declares
    /// whose props meet the declared schema. Props that hold an expression need
    /// the surface's expression tier with every function they call, and it is
    /// the props resolved against `state` that meet the schema.
    #[must_use]
    pub fn supports_atom(&self, atom: &LensAtom, state: &GeneratedUiStateSnapshot) -> bool {
        match atom {
            LensAtom::Component(component) => self.supports_component(component, state),
            other => self.supports(other.primitive()),
        }
    }

    fn supports_component(
        &self,
        component: &GeneratedUiComponentAtom,
        state: &GeneratedUiStateSnapshot,
    ) -> bool {
        self.component_inputs(component, state).is_some()
    }

    pub(super) fn limits(&self) -> &crate::wire::bounds::LensLimits {
        &self.limits
    }

    pub fn with_limits(mut self, limits: crate::wire::bounds::LensLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Resolve only declared inputs. The final schema judges both bound and
    /// calculated values, including the domain of a value after a state patch.
    pub fn component_inputs(
        &self,
        component: &GeneratedUiComponentAtom,
        state: &GeneratedUiStateSnapshot,
    ) -> Option<serde_json::Value> {
        if self.catalog.as_str() != component.catalog.as_str() {
            return None;
        }
        let declared = self.components.iter().find(|d| d.name == component.name)?;
        if !component.props.is_object() {
            return None;
        }
        self.limits.check(component).ok()?;
        let mut props = negotiated_props(
            &component.props,
            self.expressions.as_ref(),
            state,
            Some(self),
        )?;
        for (property, key) in &component.bindings {
            if !props.is_object()
                || declared.schema["properties"][property]["bindable"] != true
                || props.get(property).is_some()
            {
                return None;
            }
            props.to_mut()[property] = state_value_json(state.get(key)?);
        }
        if self.catalog == GeneratedUiCatalog::LensAtomKit {
            let (idx, native) = super::genui_app_catalog::STOCK
                .iter()
                .enumerate()
                .find(|(_, d)| d.name == component.name)?;
            if self.max_catalog_version < GeneratedUiPrimitive::Component.minimum_catalog_version()
                || self.catalog_version != GeneratedUiCatalogVersion::lens_atom_kit()
                || native.schema != declared.schema
                || !super::valid_native_data(component.name.as_str(), &props, &self.limits)
            {
                return None;
            }
            return super::genui_app_catalog::stock_admits(idx, &props).then(|| props.into_owned());
        }
        declared.admits(&props).then(|| props.into_owned())
    }

    /// The fourth theme slot is data, shared by primitives and components.
    pub fn renderer_for(&self, slot: &str) -> Option<&str> {
        let theme = self.theme.as_ref()?;
        let pack = theme.components.get(slot).unwrap_or(&theme.component_pack);
        crate::wire::validate::validate_lens_token("component pack", pack).ok()?;
        Some(pack)
    }

    pub fn renderer_for_atom(&self, atom: &LensAtom) -> Option<&str> {
        let slot = match atom {
            LensAtom::Component(c) => {
                if self.catalog.as_str() != c.catalog.as_str() {
                    return None;
                }
                self.components.iter().find(|d| d.name == c.name)?.schema["component_slot"]
                    .as_str()
                    .unwrap_or(c.name.as_str())
            }
            other => other.primitive().as_str(),
        };
        self.renderer_for(slot)
    }
}

impl Default for GeneratedUiSurfaceCapabilities {
    fn default() -> Self {
        Self::all_atom_kit()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "name",
    content = "props",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum GeneratedUiPrebuilt {
    SummaryCard(GeneratedUiSummaryCardPrebuilt),
}

impl GeneratedUiPrebuilt {
    pub fn expand(&self) -> Result<LensNode> {
        match self {
            Self::SummaryCard(prebuilt) => prebuilt.expand(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GeneratedUiSummaryCardPrebuilt {
    pub title: LensText,
    pub body: LensText,
    #[serde(default)]
    pub details: Vec<MetaLineAtom>,
}

impl GeneratedUiSummaryCardPrebuilt {
    fn expand(&self) -> Result<LensNode> {
        validate_required_lens_text("generated-ui summary_card title", &self.title)?;
        validate_required_lens_text("generated-ui summary_card body", &self.body)?;

        let mut root = LensNode::with_fallback_text(
            LensAtomId::new("summary-card-root")?,
            LensAtom::Sheet(CollectionAtom {
                title: self.title.clone(),
                rows: Vec::new(),
            }),
            self.title.clone(),
        );
        root.children.push(LensNode::with_fallback_text(
            LensAtomId::new("summary-card-body")?,
            LensAtom::TextBlock(TextBlockAtom {
                spans: vec![LensTextSpan::Literal(self.body.clone())],
            }),
            self.body.clone(),
        ));
        for (index, detail) in self.details.iter().enumerate() {
            root.children.push(LensNode::new(
                LensAtomId::new(format!("summary-card-detail-{index}"))?,
                LensAtom::MetaLine(detail.clone()),
            ));
        }

        validate_lens_tree(&root)?;
        Ok(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn summary(title: &str, body: &str) -> GeneratedUiPrebuilt {
        serde_json::from_value(json!({
            "name": "summary_card",
            "props": { "title": title, "body": body, "details": [] },
        }))
        .unwrap()
    }

    #[test]
    fn a_summary_card_expands_to_a_sheet_with_its_body_and_refuses_an_empty_title() {
        let root = summary("Week", "Three things moved").expand().unwrap();
        assert_eq!(root.id.as_str(), "summary-card-root");
        assert!(matches!(root.atom, LensAtom::Sheet(_)));
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].fallback_text.as_str(), "Three things moved");
        assert_eq!(
            summary(" ", "body").expand(),
            Err(Error::InvalidConfig("generated-ui summary_card title must not be empty".into()))
        );
        assert_eq!(
            summary("Week", "").expand(),
            Err(Error::InvalidConfig("generated-ui summary_card body must not be empty".into()))
        );
    }

    #[test]
    fn every_primitive_but_the_component_is_in_the_kit_and_names_its_wire_kind() {
        assert_eq!(GeneratedUiPrimitive::ALL.len() + 1, crate::wire::atom::GENERATED_LENS_ATOM_KINDS.len());
        for (primitive, kind) in GeneratedUiPrimitive::ALL.iter().zip(crate::wire::atom::GENERATED_LENS_ATOM_KINDS) {
            assert_eq!(primitive.as_str(), *kind);
            assert_eq!(serde_json::to_value(primitive).unwrap(), json!(kind));
        }
        assert_eq!(GeneratedUiPrimitive::ResultSet.minimum_catalog_version(), 3);
        assert_eq!(GeneratedUiPrimitive::Media.minimum_catalog_version(), 2);
    }

    #[test]
    fn text_always_renders_and_a_primitive_needs_its_minimum_kit_stamp() {
        let text_only = GeneratedUiSurfaceCapabilities::text_only();
        assert!(text_only.supports(GeneratedUiPrimitive::TextBlock));
        assert!(!text_only.supports(GeneratedUiPrimitive::Sheet));
        let all = GeneratedUiSurfaceCapabilities::all_atom_kit();
        assert!(GeneratedUiPrimitive::ALL.iter().all(|primitive| all.supports(*primitive)));
        assert!(!all.supports(GeneratedUiPrimitive::Component), "a component is decided by supports_atom");
        let old_kit = GeneratedUiSurfaceCapabilities::new(GeneratedUiCatalog::LensAtomKit, 2, GeneratedUiPrimitive::ALL.to_vec());
        assert!(!old_kit.supports(GeneratedUiPrimitive::ResultSet));
        assert!(old_kit.supports(GeneratedUiPrimitive::Media));
        assert!(GeneratedUiSurfaceCapabilities::new(GeneratedUiCatalog::LensAtomKit, 0, Vec::new()).supports(GeneratedUiPrimitive::TextBlock));
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentBindings {
    pub component_pack: String,
    #[serde(default)]
    pub components: BTreeMap<String, String>,
}
