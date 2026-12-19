//! Model-window leave contract: typed recipe inputs, checked presentation of served rows and
//! committed plain marks, ordered per-rung leave totals, an opaque call-local selection handle,
//! typed window outcomes, and the pure codec hook implemented by compiled producers.
//!
//! No authority crosses serialization: [`Selection`] borrows the call's [`Plan`], has private
//! fields, and implements neither `Serialize` nor `Deserialize`. Caller-facing [`Report`] carries
//! counts per part and reason only.

use crate::declaration::ContentHash;
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{BlobHash, ByteRange, Row, RowKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One concrete served row at an exact revision.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Source {
    pub key: RowKey,
    pub revision: Id,
}

/// A Gate-committed plain mark binding a served row's key, revision, kind, and exact body bytes.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PlainMark {
    pub source: Source,
    pub kind: Name,
    /// Hash over the exact bytes of [`Row::body`].
    pub body: ContentHash,
}

/// Typed reference to one witnessed recipe input.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Input {
    /// Authenticated caller ingress by index.
    Ingress(u32),
    /// A served vault row at a concrete revision.
    Row(Source),
    /// A byte range within a nested call's served output.
    Nested { call: u32, range: ByteRange },
    /// Fixed recipe syntax or scaffolding (never payload, never counted).
    Fixed(u32),
    /// Indivisible joint atom depending on every member input.
    Joint(Vec<Input>),
    /// A byte range of a blob owned by a served row.
    Blob {
        owner: Source,
        hash: BlobHash,
        range: ByteRange,
    },
}

/// One ordered payload or framing group in a model-window [`Plan`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub part: Name,
    pub occurrence: u32,
    pub root: Input,
    pub dependencies: Vec<Input>,
}

/// Recipe plan describing every payload root, dependency, work source, and committed plain mark
/// that a model-window call relies on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub recipe: Name,
    pub groups: Vec<Group>,
    pub marks: Vec<PlainMark>,
    pub work: Vec<Source>,
}

impl Plan {
    /// Checks that every row source referenced by `groups` (roots and dependencies, including
    /// blob owners and joint atoms), every `work` source, and every `marks` entry was actually
    /// served at its exact revision in `shown`, and that every `PlainMark` matches an
    /// independently committed mark in `committed` plus the served row's kind and exact body hash.
    pub fn present(&self, shown: &[(RowKey, Row)], committed: &[PlainMark]) -> bool {
        let groups_ok = self.groups.iter().all(|group| {
            input_present(&group.root, shown)
                && group
                    .dependencies
                    .iter()
                    .all(|dep| input_present(dep, shown))
        });
        let work_ok = self
            .work
            .iter()
            .all(|source| row_served(source, shown).is_some());
        let marks_ok = self
            .marks
            .iter()
            .all(|mark| mark_present(mark, shown, committed));
        groups_ok && work_ok && marks_ok
    }
}

/// Whether a model-window stage may wait for holds/delayed I/O or must finish synchronously.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub enum WaitMode {
    #[default]
    Ordinary,
    Immediate,
}

/// Why a visible root was withheld from a route rung.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Reason {
    Outside,
    Level,
}

/// Count of distinct rejected visible roots for one part and one reason within a rung.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Total {
    pub part: Name,
    pub reason: Reason,
    pub count: u64,
}

/// Ordered per-rung leave totals across a walk. Carries counts only, never indices or content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub rungs: Vec<Vec<Total>>,
}

impl Report {
    /// Appends one judged rung for `plan` from zero-based original group indices in `rejected` and
    /// returns the opaque surviving payload [`Selection`]. Returns `None` without appending a rung
    /// if any rejected index is out of range for `plan.groups`.
    ///
    /// Totals are emitted in producer part display order, [`Reason::Outside`] before
    /// [`Reason::Level`], with no zero entries. Distinct rejected roots per part are counted once
    /// at `(key, revision)` (not chunks, occurrences, or ancestors), `Outside` beats `Level`, and
    /// fixed scaffolding never counts.
    pub fn record<'p>(
        &mut self,
        plan: &'p Plan,
        rejected: &[(usize, Reason)],
    ) -> Option<Selection<'p>> {
        let group_count = plan.groups.len();
        if rejected.iter().any(|&(idx, _)| idx >= group_count) {
            return None;
        }
        let mut rejected_mask = vec![false; group_count];
        for &(idx, _) in rejected {
            rejected_mask[idx] = true;
        }
        let rung = build_rung_totals(plan, rejected);
        self.rungs.push(rung);
        let indices = surviving_payload_indices(plan, &rejected_mask);
        Some(Selection { plan, indices })
    }
}

/// Opaque call-local borrow naming the surviving payload group indices of a [`Plan`] in plan
/// order. Cannot be constructed directly or serialized across boundaries.
#[derive(Debug, PartialEq, Eq)]
pub struct Selection<'p> {
    plan: &'p Plan,
    indices: Vec<usize>,
}

impl<'p> Selection<'p> {
    /// The plan this selection borrows from.
    pub fn plan(&self) -> &'p Plan {
        self.plan
    }

    /// Zero-based indices into `self.plan().groups` for surviving payload groups in plan order.
    pub fn indices(&self) -> &[usize] {
        &self.indices
    }

    /// Runs `attempt` only when at least one payload group survived, returning a local outcome
    /// carrying this selection. When no payload survives (all withheld or fixed scaffolding only),
    /// does not invoke `attempt` and returns [`Window::NoSend`].
    pub fn finish<T>(self, report: Report, attempt: impl FnOnce(&Self) -> T) -> Window<'p, T> {
        if self.indices.is_empty() {
            return Window::NoSend(report);
        }
        let answer = attempt(&self);
        Window::Outcome {
            answer,
            report,
            selection: Some(self),
        }
    }

    fn all_payload(plan: &'p Plan) -> Option<Selection<'p>> {
        let mask = vec![false; plan.groups.len()];
        let indices = surviving_payload_indices(plan, &mask);
        (!indices.is_empty()).then_some(Selection { plan, indices })
    }
}

/// Outcome of a model-window call or port fill.
#[derive(Debug, PartialEq, Eq)]
pub enum Window<'p, T> {
    /// Model-window support or a bound target is absent; fails closed.
    Unavailable,
    /// An immediate-mode stage cannot complete synchronously without waiting.
    ImmediateUnavailable,
    /// Route was known, but no payload survived; nothing was sent or reserved.
    NoSend(Report),
    /// Ordinary outcome with the caller-facing report and optional local selection handle.
    Outcome {
        answer: T,
        report: Report,
        selection: Option<Selection<'p>>,
    },
}

/// Resolved catalogue facts for a model attempt, each pinned to a served `(key, revision)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    pub offer: Source,
    pub provider: Source,
    pub model: Source,
    pub report: Option<Source>,
    pub turn: Option<Source>,
}

/// Pure installed-codec hook for resolving catalogue facts and projecting/validating request bytes
/// from Gate-witnessed inputs alone without granting new reads.
pub trait WindowCodec {
    /// Resolves winning offer, provider, model, and optional report/turn sources from the
    /// Gate-supplied narrowed catalogue and place.
    fn resolve(&self, place: &Place, input: &[u8], catalogue: &[(RowKey, Row)]) -> Option<Facts>;

    /// Projects request bytes for `selection` from Gate-witnessed `values` and fixed recipe syntax.
    fn project(&self, selection: &Selection<'_>, values: &[(Input, Vec<u8>)]) -> Option<Vec<u8>>;

    /// Reproduces the full proposed bytes from `plan` and `values` and checks exact byte equality.
    fn validate(&self, plan: &Plan, values: &[(Input, Vec<u8>)], proposed: &[u8]) -> bool {
        if has_conflicting_values(values) {
            return false;
        }
        let Some(selection) = Selection::all_payload(plan) else {
            return false;
        };
        self.project(&selection, values).as_deref() == Some(proposed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum RootKey {
    Ingress(u32),
    Source(Source),
    Nested { call: u32, from: u64, len: u64 },
    Joint(Vec<RootKey>),
}

fn row_served<'a>(source: &Source, shown: &'a [(RowKey, Row)]) -> Option<&'a Row> {
    shown
        .iter()
        .find(|(key, row)| key == &source.key && row.version() == source.revision)
        .map(|(_, row)| row)
}

fn input_present(input: &Input, shown: &[(RowKey, Row)]) -> bool {
    match input {
        Input::Row(source) | Input::Blob { owner: source, .. } => {
            row_served(source, shown).is_some()
        }
        Input::Joint(parts) => parts.iter().all(|part| input_present(part, shown)),
        Input::Ingress(_) | Input::Nested { .. } | Input::Fixed(_) => true,
    }
}

fn mark_present(mark: &PlainMark, shown: &[(RowKey, Row)], committed: &[PlainMark]) -> bool {
    committed.contains(mark)
        && row_served(&mark.source, shown)
            .is_some_and(|row| row.kind == mark.kind && ContentHash::of(&row.body) == mark.body)
}

fn is_fixed_input(input: &Input) -> bool {
    match input {
        Input::Fixed(_) => true,
        Input::Joint(items) => items.iter().all(is_fixed_input),
        Input::Ingress(_) | Input::Row(_) | Input::Nested { .. } | Input::Blob { .. } => false,
    }
}

fn collect_joint_keys(items: &[Input], out: &mut Vec<RootKey>) {
    for item in items {
        match item {
            Input::Joint(nested) => collect_joint_keys(nested, out),
            other => out.extend(root_key(other)),
        }
    }
}

fn joint_root_key(items: &[Input]) -> Option<RootKey> {
    let mut keys = Vec::new();
    collect_joint_keys(items, &mut keys);
    keys.sort();
    keys.dedup();
    match keys.len() {
        0 => None,
        1 => keys.pop(),
        _ => Some(RootKey::Joint(keys)),
    }
}

fn root_key(input: &Input) -> Option<RootKey> {
    match input {
        Input::Ingress(id) => Some(RootKey::Ingress(*id)),
        Input::Row(source) | Input::Blob { owner: source, .. } => {
            Some(RootKey::Source(source.clone()))
        }
        Input::Nested { call, range } => Some(RootKey::Nested {
            call: *call,
            from: range.from,
            len: range.len,
        }),
        Input::Fixed(_) => None,
        Input::Joint(items) => joint_root_key(items),
    }
}

fn stronger_reason(current: Reason, incoming: Reason) -> Reason {
    match (current, incoming) {
        (Reason::Outside, _) | (_, Reason::Outside) => Reason::Outside,
        (Reason::Level, Reason::Level) => Reason::Level,
    }
}

fn surviving_payload_indices(plan: &Plan, rejected_mask: &[bool]) -> Vec<usize> {
    plan.groups
        .iter()
        .enumerate()
        .filter(|&(idx, group)| !rejected_mask[idx] && !is_fixed_input(&group.root))
        .map(|(idx, _)| idx)
        .collect()
}

fn ordered_parts(plan: &Plan) -> Vec<Name> {
    let mut parts: Vec<Name> = Vec::new();
    for group in &plan.groups {
        if !parts.contains(&group.part) {
            parts.push(group.part.clone());
        }
    }
    parts
}

fn build_rung_totals(plan: &Plan, rejected: &[(usize, Reason)]) -> Vec<Total> {
    let parts = ordered_parts(plan);
    let mut per_part: Vec<BTreeMap<RootKey, Reason>> = vec![BTreeMap::new(); parts.len()];
    for &(idx, reason) in rejected {
        let group = &plan.groups[idx];
        let Some(key) = root_key(&group.root) else {
            continue;
        };
        let Some(slot) = parts.iter().position(|part| part == &group.part) else {
            continue;
        };
        per_part[slot]
            .entry(key)
            .and_modify(|existing| *existing = stronger_reason(*existing, reason))
            .or_insert(reason);
    }
    collect_part_totals(&parts, &per_part)
}

fn collect_part_totals(parts: &[Name], per_part: &[BTreeMap<RootKey, Reason>]) -> Vec<Total> {
    let mut totals = Vec::new();
    for (part, reasons) in parts.iter().zip(per_part) {
        let outside = reasons
            .values()
            .filter(|&&reason| reason == Reason::Outside)
            .count() as u64;
        let level = reasons
            .values()
            .filter(|&&reason| reason == Reason::Level)
            .count() as u64;
        if outside > 0 {
            totals.push(Total {
                part: part.clone(),
                reason: Reason::Outside,
                count: outside,
            });
        }
        if level > 0 {
            totals.push(Total {
                part: part.clone(),
                reason: Reason::Level,
                count: level,
            });
        }
    }
    totals
}

fn has_conflicting_values(values: &[(Input, Vec<u8>)]) -> bool {
    for (i, (left_key, left_bytes)) in values.iter().enumerate() {
        for (right_key, right_bytes) in &values[i + 1..] {
            if left_key == right_key && left_bytes != right_bytes {
                return true;
            }
        }
    }
    false
}
