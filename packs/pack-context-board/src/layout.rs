// PORTED FROM crates/oneiron/src/context_board/layout.rs and crates/oneiron-verb-wire/src/context_board/layout.rs @ fc850abbb26
//! The layout's rules: an agent's own shares of the cap, folded sections and filters, and applying them to typed
//! sections. The Owner or a harness sets the cap; the agent lays its board out inside it. A fold is a view, not a
//! removal: the section stays live, its summary is made again at every render, and pinned rows and the legend
//! never fold. Pure: no row, no view, no clock; no rendered text is parsed, and kept rows are matched by the keys
//! their producer set.

use crate::forms::{LayoutCall, LayoutEdit, LayoutEdits, WhoFilter};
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
    /// Counts by heading when the fold applied, summed across sections with the same name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub section_baselines: BTreeMap<String, FoldBaseline>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoldBaseline {
    pub total: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub counts: BTreeMap<String, u64>,
}

/// A folded key's live counts: the sum over its sections, and the sum for each heading.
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
    !key.is_empty() && key.len() <= SECTION_KEY_MAX_BYTES && key.starts_with(|c: char| c.is_ascii_lowercase()) && key.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}

/// The layout key of a section named `name`: its first word, lower case.
pub fn section_layout_key(name: &str) -> String {
    name.split_whitespace().next().unwrap_or_default().to_ascii_lowercase()
}

impl Layout {
    /// Every rule of a layout: the bounds above, keys and statuses that are section keys, no share past 100 and
    /// shares that sum to no more than 100.
    pub fn validate(&self) -> Result<(), LayoutError> {
        if self.sections.len() > LAYOUT_SECTIONS_MAX {
            return Err(LayoutError::TooManySections { max: LAYOUT_SECTIONS_MAX });
        }
        let mut total: u32 = 0;
        for (key, section) in &self.sections {
            if !is_section_key(key) {
                return Err(LayoutError::InvalidKey { key: key.clone() });
            }
            if let Some(share) = section.share_pct {
                if share > 100 {
                    return Err(LayoutError::SharePastCap { key: key.clone(), share });
                }
                total += u32::from(share);
            }
            if let Some(fold) = &section.fold {
                if let Some(note) = &fold.note
                    && note.len() > FOLD_NOTE_MAX_BYTES
                {
                    return Err(LayoutError::NoteTooLong { key: key.clone(), bytes: note.len(), max: FOLD_NOTE_MAX_BYTES });
                }
                if fold.keep.len() > FOLD_KEEP_MAX {
                    return Err(LayoutError::TooManyKept { key: key.clone(), count: fold.keep.len(), max: FOLD_KEEP_MAX });
                }
            }
            if let Some(filter) = &section.filter {
                if filter.status.len() > FILTER_STATUSES_MAX {
                    return Err(LayoutError::TooManyStatuses { key: key.clone(), count: filter.status.len(), max: FILTER_STATUSES_MAX });
                }
                if let Some(status) = filter.status.iter().find(|status| !is_section_key(status)) {
                    return Err(LayoutError::InvalidStatus { key: key.clone(), status: status.clone() });
                }
            }
        }
        if total > 100 {
            return Err(LayoutError::SharesPastCap { total });
        }
        Ok(())
    }
    pub fn section(&self, key: &str) -> Option<&SectionLayout> {
        self.sections.get(key)
    }
    /// The tokens of `key`'s share under the cap, when the layout gives it one.
    pub fn share_tokens(&self, key: &str, cap_tokens: usize) -> Option<usize> {
        let share = self.section(key)?.share_pct?;
        Some(cap_tokens.saturating_mul(usize::from(share)) / 100)
    }
    pub fn fold(&self, key: &str) -> Option<&SectionFold> {
        self.section(key)?.fold.as_ref()
    }
    pub fn filter(&self, key: &str) -> Option<&SectionFilter> {
        self.section(key)?.filter.as_ref()
    }
    /// The rows to read for `key`: the larger of its share in tokens and `default_rows`.
    pub fn row_allotment(&self, key: &str, cap_tokens: usize, default_rows: usize) -> usize {
        self.share_tokens(key, cap_tokens).map_or(default_rows, |share| share.max(default_rows))
    }
    /// The layout with one edit applied; a section left with no share, fold or filter leaves the layout. A fold
    /// that is staged carries no baseline: its activation sets one ([`Layout::with_fold_baselines`]). The result
    /// is NOT yet validated: the caller validates the whole batch.
    pub fn with_edit(mut self, edit: &LayoutEdit) -> Layout {
        let (key, change): (&String, Box<dyn FnOnce(&mut SectionLayout) + '_>) = match edit {
            LayoutEdit::Share { section, percent } => (section, Box::new(|layout| layout.share_pct = *percent)),
            LayoutEdit::Fold { section, note, keep } => (section, Box::new(|layout| layout.fold = Some(SectionFold { note: note.clone(), keep: keep.clone(), ..SectionFold::default() }))),
            LayoutEdit::Unfold { section } => (section, Box::new(|layout| layout.fold = None)),
            LayoutEdit::Filter { section, who, status } => (section, Box::new(|layout| layout.filter = (who.is_some() || !status.is_empty()).then(|| SectionFilter { who: who.clone(), status: status.clone() }))),
            LayoutEdit::Reset { section } => (section, Box::new(|layout| *layout = SectionLayout::default())),
        };
        let section = self.sections.entry(key.clone()).or_default();
        change(section);
        if section.share_pct.is_none() && section.fold.is_none() && section.filter.is_none() {
            self.sections.remove(key);
        }
        self
    }
    /// This layout with each fold that carries no baseline given the counts `counts` holds for its key: the key's
    /// sum and the sum for each heading.
    pub fn with_fold_baselines(mut self, counts: &BTreeMap<String, FoldCounts>) -> Layout {
        for (key, section) in &mut self.sections {
            if let Some(fold) = &mut section.fold
                && fold.baseline.is_none()
            {
                let counts = counts.get(key);
                fold.baseline = counts.map(|counts| counts.total.clone());
                fold.section_baselines = counts.map(|counts| counts.sections.clone()).unwrap_or_default();
            }
        }
        self
    }
}

/// Shares by section key (`board.budget.section`, in percent) that sum past 100 scaled down in proportion; the
/// flag says whether anything was scaled.
pub fn scaled_shares(shares: &BTreeMap<String, u32>) -> (BTreeMap<String, u8>, bool) {
    let total: u64 = shares.values().map(|share| u64::from((*share).min(100))).sum();
    let scaled = total > 100;
    let share_of = |share: u32| if scaled { (u64::from(share.min(100)) * 100 / total) as u8 } else { share.min(100) as u8 };
    (shares.iter().map(|(key, share)| (key.clone(), share_of(*share))).collect(), scaled)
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
        self.count_rows(label, count, Vec::new())
    }
    pub fn count_rows(self, label: impl Into<String>, count: usize, rows: Vec<String>) -> FoldSummary {
        let mut summary = self;
        summary.counts.push(FoldCount { label: label.into(), count, rows });
        summary
    }
    /// The counts a fold keeps of this summary when it applies.
    pub fn baseline(&self) -> FoldBaseline {
        FoldBaseline { total: self.total as u64, counts: self.counts.iter().map(|count| (count.label.clone(), count.count as u64)).collect() }
    }
}

/// The open command a fold line names for `key`.
pub fn unfold_command(key: &str) -> String {
    let edit = LayoutEdit::Unfold { section: key.to_owned() };
    let call = LayoutCall::from(LayoutEdits { edits: vec![edit] });
    let args = serde_json::to_string(&call).expect("a layout call with one section name");
    format!("open: board.layout.set({args})")
}

/// One fold line: the total with its change since the baseline, each count that is not zero with its change and at
/// most `attention_rows` of its rows (then `+N`), the open command, then the agent's note.
pub fn fold_line(key: &str, summary: &FoldSummary, fold: &SectionFold, baseline: Option<&FoldBaseline>, attention_rows: usize) -> String {
    let mut parts = Vec::with_capacity(summary.counts.len() + 3);
    let mut head = summary.total.to_string();
    if let Some(baseline) = baseline {
        let delta = summary.total as i128 - i128::from(baseline.total);
        if delta != 0 {
            head.push_str(&format!(" ({delta:+} since fold)"));
        }
    }
    parts.push(head);
    for count in summary.counts.iter().filter(|count| count.count > 0) {
        let mut part = format!("{} {}", count.count, count.label);
        if let Some(before) = baseline.and_then(|baseline| baseline.counts.get(&count.label)) {
            let delta = count.count as i128 - i128::from(*before);
            if delta != 0 {
                part.push_str(&format!(" ({delta:+})"));
            }
        }
        if !count.rows.is_empty() && attention_rows > 0 {
            let shown: Vec<&str> = count.rows.iter().take(attention_rows).map(String::as_str).collect();
            part.push_str(": ");
            part.push_str(&shown.join(", "));
            let more = count.count.saturating_sub(shown.len());
            if more > 0 {
                part.push_str(&format!(" +{more}"));
            }
        }
        parts.push(part);
    }
    parts.push(unfold_command(key));
    if let Some(note) = fold.note.as_deref().filter(|note| !note.is_empty()) {
        parts.push(format!("note: {note}"));
    }
    parts.join(" · ")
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
    let mut board = LaidOut::default();
    if layout.sections.is_empty() {
        board.sections = sections.to_vec();
        return board;
    }
    // Count shared headings before drawing the first fold line. A sum over several
    // sections cannot tell us how any one of them changed.
    let mut occurrences = BTreeMap::new();
    if layout.sections.values().any(|section| section.fold.is_some()) {
        for section in sections.iter().filter(|section| !section.policy().pinned) {
            *occurrences.entry(section.name()).or_insert(0usize) += 1;
        }
    }
    let mut remaining: BTreeMap<&str, usize> = BTreeMap::new();
    for section in sections {
        let key = section.layout_key();
        if section.policy().pinned {
            board.sections.push(section.clone());
            continue;
        }
        if let Some(fold) = layout.fold(key) {
            let summary = section.fold_summary().cloned().unwrap_or_else(|| FoldSummary::total(section.detail_rows().len()));
            let counts = board.fold_counts.entry(key.to_owned()).or_default();
            counts.total.total += summary.total as u64;
            for count in &summary.counts {
                *counts.total.counts.entry(count.label.clone()).or_default() += count.count as u64;
            }
            let own = summary.baseline();
            match counts.sections.get_mut(section.name()) {
                // Two sections of one name sum, as the key's total does.
                Some(same) => {
                    same.total += own.total;
                    for (label, count) in own.counts {
                        *same.counts.entry(label).or_default() += count;
                    }
                }
                None => {
                    counts.sections.insert(section.name().to_owned(), own);
                }
            }
            let absent = FoldBaseline::default();
            let baseline = if occurrences[section.name()] > 1 {
                None
            } else if fold.section_baselines.is_empty() {
                // Older folds kept only the key's sum.
                fold.baseline.as_ref()
            } else {
                fold.baseline.as_ref().map(|_| {
                    fold.section_baselines.get(section.name()).unwrap_or(&absent)
                })
            };
            board.sections.push(section.folded(fold_line(key, &summary, fold, baseline, attention_rows), &fold.keep));
            if !board.folded.iter().any(|folded| folded == key) {
                board.folded.push(key.to_owned());
            }
            continue;
        }
        if let Some(share) = layout.share_tokens(key, cap_tokens) {
            let left = remaining.entry(key).or_insert(share);
            let fitted = section.fitted(*left, rules);
            *left = left.saturating_sub(fitted.full_view_tokens(rules));
            if fitted != *section && !board.fitted.iter().any(|done| done == key) {
                board.fitted.push(key.to_owned());
            }
            board.sections.push(fitted);
            continue;
        }
        board.sections.push(section.clone());
    }
    board
}
