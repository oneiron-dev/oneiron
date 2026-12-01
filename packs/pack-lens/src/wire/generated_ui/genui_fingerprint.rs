//! Golden-corpus behavior fingerprint and structured behavior diff.
// STUB[ports]: the public types and the signatures only; the port fills every body from the old file
// `crates/oneiron-lens-wire/src/lens/generated_ui/genui_fingerprint.rs` and removes this line and the next.
#![allow(unused_variables, unused_imports, dead_code, unused_mut, clippy::all)]

use super::{GeneratedLens, GeneratedUiPrimitive};
use crate::wire::atom::{GeneratedUiResultSetSelectAll, LensAtom, LensNode};
use crate::wire::validate::validate_lens_token;
use crate::wire::wire_ids::{LensHandleName, LensHandleRole};
use crate::{Error, Result};
use std::collections::{BTreeMap, BTreeSet};

// ── Regen-on-update: behavior fingerprint, structured diff, adoption decision ──
//
// Everything below is a pure decision path over *rendered* lens bodies. It performs no
// store write, gate call, approval mutation, queue write, mount mutation, or model
// routing, and it never accepts prompt text, generated source, source bytes, or any
// hash of them. Only validated golden renders cross into the comparison.

/// The rendered behavior of one golden corpus, keyed by fixture id.
///
/// Fixture boundaries are part of the comparison domain: the corpus is never flattened
/// into one set, so a handle or atom moving between cases stays visible.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensBehaviorFingerprint {
    cases: BTreeMap<String, LensFixtureBehavior>,
}

/// The four semantic dimensions compared per fixture.
#[derive(Debug, Clone, PartialEq, Eq)]
struct LensFixtureBehavior {
    atom_tree: Vec<LensAtomTreeEntry>,
    bound_handles: BTreeSet<LensHandleBinding>,
    /// The subset of declared reach a result-set atom actually *points at*: every row
    /// `target_handle` and every select-all `predicate_handle`, resolved to the
    /// `(name, role)` pair its own node declared. This is not a second declared set —
    /// each pair here is by construction already in `bound_handles` — it is which of
    /// those declarations the host is really told to read.
    referenced_handles: BTreeSet<LensHandleBinding>,
    atom_inventory: BTreeMap<GeneratedUiPrimitive, u32>,
}

/// One ordered pre-order tree position. Primitive plus position plus child count encodes
/// the atom-kind shape without node ids or any text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct LensAtomTreeEntry {
    primitive: GeneratedUiPrimitive,
    child_count: usize,
}

/// The bound-read identity: the full `(name, role)` pair. Name equality alone is not
/// authority, and duplicate occurrences of an identical pair deduplicate in the set.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct LensHandleBinding {
    name: LensHandleName,
    role: LensHandleRole,
}

impl LensBehaviorFingerprint {
    /// Build behavior from already-rendered, validated golden-corpus outputs.
    ///
    /// The diff path accepts [`GeneratedLens`] values, not source text.
    pub fn from_golden_renders<'a>(
        renders: impl IntoIterator<Item = (&'a str, &'a GeneratedLens)>,
    ) -> Result<Self> {
        todo!()
    }

    pub fn fixture_ids(&self) -> impl ExactSizeIterator<Item = &str> {
        self.cases.keys().map(String::as_str)
    }

    #[must_use]
    pub fn fixture_count(&self) -> usize {
        todo!()
    }

    /// The canonical bytes of this behavior: every fixture in its order with its atom tree, its bound handles, its
    /// referenced handles and its atom inventory, and nothing else (no node id, no text). Equal behavior gives
    /// equal bytes; the pack's fingerprint is the core's id over them, purpose `lens.fingerprint`.
    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        todo!()
    }
}

/// Reduce one validated render to its four behavior dimensions.
///
/// Node ids, fallback text, literal/interpolated text values, labels, layout payloads,
/// and any source or prompt material are deliberately not inputs.
fn fingerprint_render(rendered: &GeneratedLens) -> Result<LensFixtureBehavior> {
        todo!()
    }

/// Resolve one result-set handle reference against the declaring node's own bindings.
///
/// The tree validator already proved every such reference names a handle this node
/// declares exactly once, so a missing or duplicated declaration is a broken invariant.
/// It fails the fingerprint rather than resolving to nothing: a reference silently
/// dropped here would read as "no reference changed" and could auto-adopt.
fn referenced_binding(node: &LensNode, handle: &LensHandleName) -> Result<LensHandleBinding> {
        todo!()
    }

/// One `(fixture, name, role)` data read that was added or removed — either a
/// declared binding or the reach a result-set reference resolves to.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LensBehaviorHandle {
    fixture_id: String,
    name: LensHandleName,
    role: LensHandleRole,
}

impl LensBehaviorHandle {
    #[must_use]
    pub fn fixture_id(&self) -> &str {
        todo!()
    }

    #[must_use]
    pub const fn name(&self) -> &LensHandleName {
        todo!()
    }

    #[must_use]
    pub const fn role(&self) -> LensHandleRole {
        todo!()
    }
}

/// A handle name whose role set changed. The old and new pairs are also present in
/// `removed_handles`/`added_handles`; this is the direct before/after evidence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensHandleRoleChange {
    fixture_id: String,
    name: LensHandleName,
    before: BTreeSet<LensHandleRole>,
    after: BTreeSet<LensHandleRole>,
}

impl LensHandleRoleChange {
    #[must_use]
    pub fn fixture_id(&self) -> &str {
        todo!()
    }

    #[must_use]
    pub const fn name(&self) -> &LensHandleName {
        todo!()
    }

    #[must_use]
    pub const fn before(&self) -> &BTreeSet<LensHandleRole> {
        todo!()
    }

    #[must_use]
    pub const fn after(&self) -> &BTreeSet<LensHandleRole> {
        todo!()
    }
}

/// An atom-kind count that changed in one fixture. Equal counts never produce an entry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LensAtomInventoryChange {
    fixture_id: String,
    primitive: GeneratedUiPrimitive,
    before: u32,
    after: u32,
}

impl LensAtomInventoryChange {
    #[must_use]
    pub fn fixture_id(&self) -> &str {
        todo!()
    }

    #[must_use]
    pub const fn primitive(&self) -> GeneratedUiPrimitive {
        todo!()
    }

    #[must_use]
    pub const fn before(&self) -> u32 {
        todo!()
    }

    #[must_use]
    pub const fn after(&self) -> u32 {
        todo!()
    }
}

/// The full behavior delta between two corpus fingerprints.
///
/// All four dimensions are reported, but only handle changes — declared *or*
/// referenced — drive the adoption lane: structure and inventory are evidence, not
/// approval authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LensBehaviorDiff {
    structural_cases: BTreeSet<String>,
    added_handles: BTreeSet<LensBehaviorHandle>,
    removed_handles: BTreeSet<LensBehaviorHandle>,
    added_referenced_handles: BTreeSet<LensBehaviorHandle>,
    removed_referenced_handles: BTreeSet<LensBehaviorHandle>,
    role_changes: Vec<LensHandleRoleChange>,
    inventory_changes: BTreeSet<LensAtomInventoryChange>,
}

impl LensBehaviorDiff {
    /// Compare two corpus fingerprints.
    ///
    /// The fixture-id sets must be equal; a missing render is never treated as empty
    /// behavior and the two sides are never intersected or position-matched.
    pub fn between(
        before: &LensBehaviorFingerprint,
        after: &LensBehaviorFingerprint,
    ) -> Result<Self> {
        todo!()
    }

    fn push_fixture(
        &mut self,
        fixture_id: &str,
        before: &LensFixtureBehavior,
        after: &LensFixtureBehavior,
    ) {
        todo!()
    }

    fn push_inventory_changes(
        &mut self,
        fixture_id: &str,
        before: &LensFixtureBehavior,
        after: &LensFixtureBehavior,
    ) {
        todo!()
    }

    fn push_handle_changes(
        &mut self,
        fixture_id: &str,
        before: &LensFixtureBehavior,
        after: &LensFixtureBehavior,
    ) {
        todo!()
    }

    /// The same set difference over the *referenced* dimension. A pair can appear here
    /// while `added_handles`/`removed_handles` stay empty: that is exactly a result set
    /// retargeted between two handles the node declares either way.
    fn push_referenced_handle_changes(
        &mut self,
        fixture_id: &str,
        before: &LensFixtureBehavior,
        after: &LensFixtureBehavior,
    ) {
        todo!()
    }

    fn push_role_changes(
        &mut self,
        fixture_id: &str,
        before: &LensFixtureBehavior,
        after: &LensFixtureBehavior,
    ) {
        todo!()
    }

    /// True when all seven collections are empty.
    #[must_use]
    pub fn is_identical(&self) -> bool {
        todo!()
    }

    /// The single adoption predicate: which reach is declared, *and* which of it a
    /// result set points at. Structural and inventory churn never forces a human stamp
    /// on its own, and `role_changes` stays evidence — every role move is already a
    /// removed/added pair here.
    #[must_use]
    pub fn has_data_read_change(&self) -> bool {
        todo!()
    }

    #[must_use]
    pub const fn structural_cases(&self) -> &BTreeSet<String> {
        todo!()
    }

    #[must_use]
    pub const fn added_handles(&self) -> &BTreeSet<LensBehaviorHandle> {
        todo!()
    }

    #[must_use]
    pub const fn removed_handles(&self) -> &BTreeSet<LensBehaviorHandle> {
        todo!()
    }

    /// Reach a result-set row or select-all predicate newly points at.
    #[must_use]
    pub const fn added_referenced_handles(&self) -> &BTreeSet<LensBehaviorHandle> {
        todo!()
    }

    /// Reach a result-set row or select-all predicate no longer points at.
    #[must_use]
    pub const fn removed_referenced_handles(&self) -> &BTreeSet<LensBehaviorHandle> {
        todo!()
    }

    #[must_use]
    pub fn role_changes(&self) -> &[LensHandleRoleChange] {
        todo!()
    }

    #[must_use]
    pub const fn inventory_changes(&self) -> &BTreeSet<LensAtomInventoryChange> {
        todo!()
    }
}

fn behavior_handle(fixture_id: &str, binding: &LensHandleBinding) -> LensBehaviorHandle {
        todo!()
    }

fn roles_by_handle_name(
    handles: &BTreeSet<LensHandleBinding>,
) -> BTreeMap<&LensHandleName, BTreeSet<LensHandleRole>> {
        todo!()
    }
