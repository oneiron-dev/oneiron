//! The layout's rules: an agent's own shares of the cap, folded sections and filters, and applying them to typed
//! sections. Pure: no row, no view, no clock; no rendered text is parsed.
//!
//! SIGNATURES ONLY: the bodies are ported behind them.
#![allow(unused_variables)]

use crate::forms::{LayoutEdit, WhoFilter};
use crate::frame::{RenderRules, Section};
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Ceilings in code on what a caller can put into a layout.
pub const FOLD_NOTE_MAX_BYTES: usize = 512;
pub const FOLD_KEEP_MAX: usize = 64;
pub const LAYOUT_SECTIONS_MAX: usize = 32;
pub const SECTION_KEY_MAX_BYTES: usize = 32;
pub const FILTER_STATUSES_MAX: usize = 8;

/// One agent's layout, by section key: the stored form of a `board.layout` row's applied part.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sections: BTreeMap<String, SectionLayout>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionLayout {
    /// The section's share of the cap, in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_pct: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fold: Option<SectionFold>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<SectionFilter>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionFold {
    /// The agent's own note on the fold line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The rows the fold keeps open, by key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep: Vec<RowKey>,
    /// The key's counts when the fold applied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<FoldBaseline>,
    /// Each section's counts when the fold applied, by section name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub section_baselines: BTreeMap<String, FoldBaseline>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldBaseline {
    pub total: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counts: BTreeMap<String, u64>,
}

/// A folded key's live counts: the sum over its sections, and each section's own.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldCounts {
    pub total: FoldBaseline,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub sections: BTreeMap<String, FoldBaseline>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SectionFilter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub who: Option<WhoFilter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub status: Vec<String>,
}

/// Why a layout is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    TooManySections { max: usize },
    InvalidKey { key: String },
    SharesPastCap { total: u32 },
    SharePastCap { key: String, share: u8 },
    NoteTooLong { key: String, bytes: usize, max: usize },
    TooManyKept { key: String, count: usize, max: usize },
    TooManyStatuses { key: String, count: usize, max: usize },
    InvalidStatus { key: String, status: String },
}

/// A section key: lower case letters, digits, `_`, `-`, `.`, a letter first, at most [`SECTION_KEY_MAX_BYTES`].
pub fn is_section_key(key: &str) -> bool {
    todo!("ported behind this signature")
}

/// The layout key of a section named `name`: its first word, lower case.
pub fn section_layout_key(name: &str) -> String {
    todo!("ported behind this signature")
}

impl Layout {
    /// Every rule of a layout: the bounds above, keys and statuses that are section keys, no share past 100 and
    /// shares that sum to no more than 100.
    pub fn validate(&self) -> Result<(), LayoutError> {
        todo!("ported behind this signature")
    }
    pub fn section(&self, key: &str) -> Option<&SectionLayout> {
        self.sections.get(key)
    }
    /// The tokens of `key`'s share under the cap, when the layout gives it one.
    pub fn share_tokens(&self, key: &str, cap_tokens: usize) -> Option<usize> {
        todo!("ported behind this signature")
    }
    pub fn fold(&self, key: &str) -> Option<&SectionFold> {
        todo!("ported behind this signature")
    }
    pub fn filter(&self, key: &str) -> Option<&SectionFilter> {
        todo!("ported behind this signature")
    }
    /// The rows to read for `key`: the larger of its share in tokens and `default_rows`.
    pub fn row_allotment(&self, key: &str, cap_tokens: usize, default_rows: usize) -> usize {
        todo!("ported behind this signature")
    }
    /// The layout with one edit applied; a section left with no setting is taken out. The result is NOT yet
    /// validated: the caller validates the whole batch.
    pub fn with_edit(self, edit: &LayoutEdit) -> Layout {
        todo!("ported behind this signature")
    }
    /// The layout a fork starts from: its parent's, with no baseline of the parent's folds. A fork never writes
    /// its own back.
    pub fn forked(&self) -> Layout {
        todo!("ported behind this signature")
    }
    /// The folds of this layout with the baselines of a batch that just applied: each newly folded key keeps
    /// the counts `seen` holds for it.
    pub fn with_baselines(self, newly_folded: &[String], seen: &BTreeMap<String, FoldCounts>) -> Layout {
        todo!("ported behind this signature")
    }
}

/// Shares by section key (`board.budget.section`, in percent) that sum past 100 scaled down in proportion; the
/// flag says whether anything was scaled.
pub fn scaled_shares(shares: &BTreeMap<String, u32>) -> (BTreeMap<String, u8>, bool) {
    todo!("ported behind this signature")
}

/// A section's live state as its fold line shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FoldSummary {
    /// Rows the live section holds, before any window or filter.
    pub total: usize,
    /// Counts by state or sort, in line order; a zero count is not shown.
    pub counts: Vec<FoldCount>,
}

/// One count of a fold line, with the handles of the few rows that need attention.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldCount {
    pub label: String,
    pub count: usize,
    pub rows: Vec<String>,
}

impl FoldSummary {
    pub fn total(total: usize) -> FoldSummary {
        FoldSummary { total, counts: Vec::new() }
    }
    pub fn count(self, label: impl Into<String>, count: usize) -> FoldSummary {
        todo!("ported behind this signature")
    }
    pub fn count_rows(self, label: impl Into<String>, count: usize, rows: Vec<String>) -> FoldSummary {
        todo!("ported behind this signature")
    }
    /// The counts a fold keeps of this summary when it applies.
    pub fn baseline(&self) -> FoldBaseline {
        todo!("ported behind this signature")
    }
}

/// The open command a fold line names for `key`.
pub fn unfold_command(key: &str) -> String {
    todo!("ported behind this signature")
}

/// One fold line: the total with its change since the baseline, each count that is not zero with its change and at
/// most `attention_rows` of its rows (then `+N`), the open command, then the agent's note.
pub fn fold_line(key: &str, summary: &FoldSummary, fold: &SectionFold, baseline: Option<&FoldBaseline>, attention_rows: usize) -> String {
    todo!("ported behind this signature")
}

/// Sections with a layout applied, and what applying it saw.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaidOut {
    /// The sections to render, in their order.
    pub sections: Vec<Section>,
    /// The keys whose sections render folded, in order.
    pub folded: Vec<String>,
    /// The keys whose sections a share fitted, in order.
    pub fitted: Vec<String>,
    /// Each folded key's live counts, for the baseline its fold keeps.
    pub fold_counts: BTreeMap<String, FoldCounts>,
}

/// Applies `layout` to `sections` under the cap: a folded section renders one line beside its pinned floor and the
/// rows kept; a section with a share is fitted to it (one share across every section of one key, in order); a
/// pinned section takes no layout. The collapse still runs over the result.
pub fn apply_layout(sections: &[Section], layout: &Layout, cap_tokens: usize, attention_rows: usize, rules: &RenderRules<'_>) -> LaidOut {
    todo!("ported behind this signature")
}
