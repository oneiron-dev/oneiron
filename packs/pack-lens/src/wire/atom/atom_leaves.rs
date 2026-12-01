//! Leaf payload structs with per-atom validate and fallback impls.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/atom/atom_leaves.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, de};

use super::LensText;
use crate::wire::generated_ui::{
    GeneratedUiActionDeclaration, GeneratedUiActionEvent, GeneratedUiActionTier,
};
use crate::wire::self_ui::{SelfUiAction, SelfUiOption};
use crate::wire::validate::{
    validate_required_lens_text, validate_selected_option, validate_self_ui_options,
};
use crate::wire::wire_ids::{
    LensHandleName, LensHandleRef, LensMediaHandle, LensResultSetRowId, SelfUiActionId,
    SelfUiControlId, SelfUiOptionValue,
};
use crate::{Error, Result};

/// One rendered row of a result set. `id` is an opaque echo token the client hands
/// back to name a row; it is never authority, and `label` is display data the host
/// never parses. The reach a row can prove is `target_handle`, which the node itself
/// has to advertise as one of its declared backing handles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedUiResultSetRow {
    pub id: LensResultSetRowId,
    pub label: LensText,
    pub target_handle: LensHandleName,
}

/// The closed select-all vocabulary. `WithinFilter` names one *host-declared*
/// predicate handle; there is no place to express a query, expression, `where`
/// clause, entity id, or replacement handle, so a client can never widen the
/// filter a select-all resolves against.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedUiResultSetSelectAll {
    Disabled {},
    WithinFilter { predicate_handle: LensHandleName },
}

/// The selectable result-set atom. `action_bar` is an *eligibility allowlist* of
/// card-declared, `self.ui`-hosted, deterministic-tier action ids: the atom hosts no
/// action of its own, so the landed one-action-per-element and
/// declarations-name-a-self.ui-control gates keep deciding what is interactive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedUiResultSetAtom {
    pub rows: Vec<GeneratedUiResultSetRow>,
    pub select_all: GeneratedUiResultSetSelectAll,
    #[serde(default)]
    pub action_bar: Vec<SelfUiActionId>,
}

/// Client-authored selection payload. It rides on the `self.ui`-hosted action event
/// and names *which rendered rows were ticked* and nothing else: `AllWithinFilter`
/// carries no fields at all, so the predicate can only come from the rendered atom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum GeneratedUiResultSetSelection {
    Explicit { row_ids: Vec<LensResultSetRowId> },
    AllWithinFilter {},
}

/// A `self.ui`-hosted action event plus the result-set selection it carries. Selection
/// is not approval: this is still only *what was touched*.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GeneratedUiResultSetActionEvent {
    pub action: GeneratedUiActionEvent,
    pub selection: GeneratedUiResultSetSelection,
}

impl GeneratedUiResultSetAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }

    /// Atom/action membership only: every allowlisted id has to be one the card's own
    /// manifest declares exactly once at the deterministic-tool tier. Which element
    /// *hosts* that declaration stays the landed interactivity gate's decision, so this
    /// never lets a result set claim an action for itself.
    pub fn validate_against_actions(&self, actions: &[GeneratedUiActionDeclaration]) -> Result<()> {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TextBlockAtom {
    pub spans: Vec<LensTextSpan>,
}

impl<'de> Deserialize<'de> for TextBlockAtom {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum LensTextSpan {
    Literal(LensText),
    /// The text block's one escaped interpolation point. In a generated card the
    /// key names a declared `$state` key, which the client draws; in the engine's
    /// instrument renderer it names a host-bound backing handle, read under the
    /// viewer's scoped read. The fallback is drawn where the value is withheld or
    /// the surface draws no state.
    Interpolation {
        key: LensHandleName,
        fallback: LensText,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaAtom {
    pub handle: LensMediaHandle,
    pub alt: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerRowAtom {
    pub cells: Vec<LedgerCell>,
    #[serde(default)]
    pub status: Option<StatusDotAtom>,
    #[serde(default)]
    pub seal: Option<SealAtom>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LedgerCell {
    pub label: LensText,
    pub value: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClaimLineAtom {
    pub subject: LensText,
    pub predicate: LensText,
    pub value: LensText,
    pub status: StatusDotAtom,
    #[serde(default)]
    pub seal: Option<SealAtom>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusDotAtom {
    pub status: LensStatus,
    #[serde(default)]
    pub label: Option<LensText>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LensStatus {
    Proposed,
    Auto,
    Approved,
    Rejected,
    Stale,
    Missing,
    Running,
    Complete,
}

impl LensStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SealAtom {
    pub level: SealLevel,
    pub label: LensText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SealLevel {
    None,
    Local,
    Actor,
    Authority,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetaLineAtom {
    pub label: LensText,
    pub value: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionAtom {
    pub title: LensText,
    #[serde(default)]
    pub lines: Vec<LensText>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThreadEntryAtom {
    pub author: LensText,
    pub body: LensText,
    #[serde(default)]
    pub timestamp: Option<LensText>,
    #[serde(default)]
    pub seal: Option<SealAtom>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CollectionAtom {
    pub title: LensText,
    #[serde(default)]
    pub rows: Vec<LedgerRowAtom>,
}

impl<'de> Deserialize<'de> for CollectionAtom {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReceiptAtom {
    pub title: LensText,
    #[serde(default)]
    pub lines: Vec<MetaLineAtom>,
    #[serde(default)]
    pub seal: Option<SealAtom>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostmarkAtom {
    pub label: LensText,
    pub timestamp: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackLineAtom {
    pub pack: LensText,
    pub summary: LensText,
    pub status: LensStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnswerSheetAtom {
    pub question: LensText,
    pub answer: LensText,
    #[serde(default)]
    pub citations: Vec<LensHandleRef>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TwoClocksAtom {
    pub occurred_at: LensText,
    pub learned_at: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NeighborhoodGraphAtom {
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
}

impl<'de> Deserialize<'de> for NeighborhoodGraphAtom {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphNode {
    pub id: LensHandleName,
    pub label: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GraphEdge {
    pub from: LensHandleName,
    pub to: LensHandleName,
    pub label: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AsofScrubberAtom {
    pub value: LensText,
    #[serde(default)]
    pub min: Option<LensText>,
    #[serde(default)]
    pub max: Option<LensText>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThrobberAtom {
    pub label: LensText,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceLineAtom {
    pub speaker: LensText,
    pub text: LensText,
    #[serde(default)]
    pub vad: Option<VadBadge>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VadBadge {
    Low,
    Neutral,
    High,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct QuickFilterAtom {
    pub id: SelfUiControlId,
    pub label: LensText,
    #[serde(default)]
    pub options: Vec<SelfUiOption>,
    #[serde(default)]
    pub selected: Vec<SelfUiOptionValue>,
    pub action: SelfUiAction,
}

impl<'de> Deserialize<'de> for QuickFilterAtom {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct InspectorAtom {
    pub title: LensText,
    #[serde(default)]
    pub sections: Vec<SectionAtom>,
}

impl<'de> Deserialize<'de> for InspectorAtom {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>, {
        todo!()
    }
}

impl TextBlockAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }

    pub(crate) fn fallback_text(&self) -> String {
        todo!()
    }
}

impl MediaAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl LedgerRowAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl SectionAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl CollectionAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl ReceiptAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl AnswerSheetAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl NeighborhoodGraphAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl QuickFilterAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}

impl InspectorAtom {
    pub(super) fn validate(&self) -> Result<()> {
        todo!()
    }
}
