//! The built-in primitive catalog, surface capability negotiation, and prebuilt card expansion.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/generated_ui/genui_catalog.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use super::genui_app_catalog::catalog_version_or_kit;
use super::genui_expr::props_for_surface;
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
    Deserialize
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
        todo!()
    }

    /// The catalog version a surface must negotiate before this primitive may be
    /// rendered. Every pre-v3 primitive is pinned to the literal `2` it shipped at, so
    /// bumping [`LENS_ATOM_KIT_VERSION`] can never raise an existing minimum.
    #[must_use]
    pub const fn minimum_catalog_version(self) -> u16 {
        todo!()
    }
}

/// A surface's capability profile (ARCH-0048 G3): the catalog it draws and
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
    /// (ARCH-0048 G5 #2): `$state` reads, `$cond`, `$template`, and the
    /// `$computed` functions it registered. Without it, a component whose props
    /// hold an expression lowers to text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expressions: Option<GeneratedUiExpressionProfile>,
    #[serde(default)]
    pub stream: GeneratedUiStreamProfile,
}

const fn lens_atom_kit_stamp() -> u16 {
        todo!()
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
}

impl TryFrom<GeneratedUiSurfaceCapabilitiesWire> for GeneratedUiSurfaceCapabilities {
    type Error = Error;

    fn try_from(wire: GeneratedUiSurfaceCapabilitiesWire) -> Result<Self> {
        todo!()
    }
}

impl GeneratedUiSurfaceCapabilities {
    #[must_use]
    pub fn new(
        catalog: GeneratedUiCatalog,
        max_catalog_version: u16,
        primitives: Vec<GeneratedUiPrimitive>,
    ) -> Self {
        todo!()
    }

    /// A surface drawing an app's declared catalog, beside the built-in
    /// `primitives` it also draws at the current kit stamp.
    #[must_use]
    pub fn for_catalog(
        descriptor: GeneratedUiCatalogDescriptor,
        primitives: Vec<GeneratedUiPrimitive>,
    ) -> Self {
        todo!()
    }

    #[must_use]
    pub fn all_atom_kit() -> Self {
        todo!()
    }

    #[must_use]
    pub fn text_only() -> Self {
        todo!()
    }

    #[must_use]
    pub fn with_stream(mut self, stream: GeneratedUiStreamProfile) -> Self {
        todo!()
    }

    /// The same surface, resolving the expression tier `expressions` names.
    #[must_use]
    pub fn with_expressions(mut self, expressions: GeneratedUiExpressionProfile) -> Self {
        todo!()
    }

    /// The descriptor this profile names inline: its catalog, semver and
    /// declared components.
    #[must_use]
    pub fn descriptor(&self) -> GeneratedUiCatalogDescriptor {
        todo!()
    }

    /// Whether this surface draws a built-in primitive. Text always renders.
    /// An app component is decided by [`Self::supports_atom`].
    #[must_use]
    pub fn supports(&self, primitive: GeneratedUiPrimitive) -> bool {
        todo!()
    }

    /// Whether this surface draws `atom` as it is on a card holding `state`: a
    /// built-in primitive it supports, or a component its own catalog declares
    /// whose props meet the declared schema. Props that hold an expression need
    /// the surface's expression tier with every function they call, and it is
    /// the props resolved against `state` that meet the schema.
    #[must_use]
    pub fn supports_atom(&self, atom: &LensAtom, state: &GeneratedUiStateSnapshot) -> bool {
        todo!()
    }

    fn supports_component(
        &self,
        component: &GeneratedUiComponentAtom,
        state: &GeneratedUiStateSnapshot,
    ) -> bool {
        todo!()
    }
}

impl Default for GeneratedUiSurfaceCapabilities {
    fn default() -> Self {
        todo!()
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
        todo!()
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
        todo!()
    }
}
