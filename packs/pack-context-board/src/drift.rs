//! Source drift for one reader. Keep the lockfile with that reader's prompt, and supply
//! a live reader through today's narrowed view on every check. No old text is retained.

use crate::frame;
use core_pack_api::base::{fingerprint::FileHasher, hex};
use core_pack_api::rows::store::RowKey;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_BASIS_DEPTH: usize = 3;

/// Plain BLAKE3 of the words joined by single spaces, without a second copy of a large edit.
fn fingerprint(text: &str) -> [u8; 32] {
    let mut hash = FileHasher::new();
    for (index, word) in text.split_whitespace().enumerate() {
        if index != 0 {
            hash.update(b" ");
        }
        hash.update(word.as_bytes());
    }
    hash.finish()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLock {
    pub key: RowKey,
    pub pinned_version: u64,
    pub last_told_version: u64,
    pub fingerprint: [u8; 32],
    pub basis: Vec<RowKey>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lockfile {
    entries: BTreeMap<RowKey, SourceLock>,
}

impl Lockfile {
    /// A read pins the row and starts the comparison at the content the reader saw.
    pub fn record_read(
        &mut self,
        key: RowKey,
        version: u64,
        normalized_text: &str,
        basis: Vec<RowKey>,
    ) {
        self.entries.insert(
            key.clone(),
            SourceLock {
                key,
                pinned_version: version,
                last_told_version: version,
                fingerprint: fingerprint(normalized_text),
                basis,
            },
        );
    }

    pub fn get(&self, key: &RowKey) -> Option<&SourceLock> {
        self.entries.get(key)
    }

    /// The upstream keys in key order. A cycle never puts a root in its own basis.
    pub fn transitive_dependencies(&self, roots: &[RowKey], max_depth: usize) -> Vec<RowKey> {
        self.scope(Some(roots), max_depth)
            .into_iter()
            .filter_map(|(key, via)| via.map(|_| key))
            .collect()
    }

    /// Map each key to the first root reaching it, breadth first, ties in root order.
    /// Explicit roots are always direct. In a full scan every pin is checked, even one
    /// that also serves as another pin's basis.
    fn scope(
        &self,
        roots: Option<&[RowKey]>,
        max_depth: usize,
    ) -> BTreeMap<RowKey, Option<RowKey>> {
        let mut visited: BTreeSet<RowKey> = match roots {
            Some(keys) => keys.iter().cloned().collect(),
            None => self.entries.keys().cloned().collect(),
        };
        let mut via = BTreeMap::new();
        let mut queue: VecDeque<_> = visited
            .iter()
            .filter_map(|key| self.get(key))
            .map(|lock| (lock, &lock.key, 0))
            .collect();
        while let Some((lock, root, depth)) = queue.pop_front() {
            if depth >= max_depth.min(MAX_BASIS_DEPTH) {
                break;
            }
            for key in &lock.basis {
                if visited.insert(key.clone()) {
                    via.insert(key.clone(), Some(root.clone()));
                    if let Some(next) = self.get(key) {
                        queue.push_back((next, root, depth + 1));
                    }
                } else if roots.is_none() && key != root {
                    via.entry(key.clone()).or_insert_with(|| Some(root.clone()));
                }
            }
        }
        for key in visited {
            via.entry(key).or_default();
        }
        via
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriftOptions {
    pub inline_byte_cap: usize,
    pub max_events: usize,
    pub max_basis_depth: usize,
}

impl Default for DriftOptions {
    fn default() -> Self {
        Self {
            inline_byte_cap: 600,
            max_events: 64,
            max_basis_depth: MAX_BASIS_DEPTH,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveSource {
    pub version: u64,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DriftEvent {
    Updated {
        key: RowKey,
        from_version: u64,
        to_version: u64,
        inline_text: Option<String>,
        truncated: bool,
        via_basis: Option<RowKey>,
    },
    RevokedOrHidden {
        key: RowKey,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DriftReport {
    pub events: Vec<DriftEvent>,
    pub capped: bool,
}

impl DriftReport {
    /// Only an actual event beyond the limit sets `capped`.
    fn push(&mut self, event: DriftEvent, options: &DriftOptions) -> bool {
        if self.events.len() == options.max_events {
            self.capped = true;
            return false;
        }
        self.events.push(event);
        true
    }

    /// Return the new comparison point only for an update that made it into the report.
    fn observe(
        &mut self,
        key: RowKey,
        via_basis: Option<RowKey>,
        lock: Option<&SourceLock>,
        live: Option<LiveSource>,
        options: &DriftOptions,
    ) -> Option<(u64, [u8; 32])> {
        if self.capped {
            return None;
        }
        let Some(live) = live else {
            self.push(DriftEvent::RevokedOrHidden { key }, options);
            return None;
        };
        // An unpinned basis key can lose visibility but has no content to compare against.
        let lock = lock?;
        if live.version <= lock.last_told_version {
            return None;
        }
        let digest = fingerprint(&live.text);
        if digest == lock.fingerprint {
            return None;
        }
        let truncated = live.text.len() > options.inline_byte_cap;
        let event = DriftEvent::Updated {
            key,
            from_version: lock.last_told_version,
            to_version: live.version,
            inline_text: (!truncated).then(|| frame::one_line(&live.text)),
            truncated,
            via_basis,
        };
        self.push(event, options).then_some((live.version, digest))
    }
}

/// Build just the suffix for this step. An update deferred by the event budget stays pending.
pub fn compute_drift<F>(locks: &mut Lockfile, live_reader: F, options: &DriftOptions) -> DriftReport
where
    F: Fn(&RowKey) -> Option<LiveSource>,
{
    let mut report = DriftReport::default();
    for (key, via) in locks.scope(None, options.max_basis_depth) {
        let live = live_reader(&key);
        let lock = locks.entries.get_mut(&key);
        let told = report.observe(key, via, lock.as_deref(), live, options);
        if let (Some(lock), Some((version, digest))) = (lock, told) {
            lock.last_told_version = version;
            lock.fingerprint = digest;
        }
    }
    report
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CitationVerdict {
    Fresh,
    NeedsRevision(DriftReport),
    ProceedWithWarning(DriftReport),
}

/// Check without acknowledging any changes. No citations means the whole read-set.
pub fn verify_citations_fresh<F>(
    cited: &[RowKey],
    locks: &Lockfile,
    live_reader: F,
    options: &DriftOptions,
    revision_already_used: bool,
) -> CitationVerdict
where
    F: Fn(&RowKey) -> Option<LiveSource>,
{
    let mut report = DriftReport::default();
    let roots = (!cited.is_empty()).then_some(cited);
    for (key, via) in locks.scope(roots, options.max_basis_depth) {
        let live = live_reader(&key);
        let lock = locks.get(&key);
        report.observe(key, via, lock, live, options);
    }
    if report.events.is_empty() && !report.capped {
        CitationVerdict::Fresh
    } else if revision_already_used {
        CitationVerdict::ProceedWithWarning(report)
    } else {
        CitationVerdict::NeedsRevision(report)
    }
}

fn pointer(key: &RowKey) -> String {
    format!(
        "{}:{}",
        frame::escape_text(key.table.as_str()),
        hex::encode(&key.key)
    )
}

/// Append after the frame. Fence even caller-constructed events as one data line each.
pub fn render_drift_append(report: &DriftReport) -> Option<String> {
    if report.events.is_empty() {
        return None;
    }
    let mut block = String::from("\n<drift>\n");
    for event in &report.events {
        match event {
            DriftEvent::RevokedOrHidden { key } => {
                block.push_str(&format!("revoked or hidden {}", pointer(key)));
            }
            DriftEvent::Updated {
                key,
                from_version,
                to_version,
                inline_text,
                via_basis,
                ..
            } => {
                let row = pointer(key);
                block.push_str(&format!("updated {row} v{from_version} to v{to_version}"));
                if let Some(via) = via_basis {
                    block.push_str(&format!(" via {}", pointer(via)));
                }
                if let Some(text) = inline_text {
                    block.push_str(" text=");
                    block.push_str(&frame::escape_text(&frame::quoted_leaf(text)));
                } else {
                    block.push_str(" (truncated)");
                }
            }
        }
        block.push('\n');
    }
    if report.capped {
        block.push_str("more changes not shown\n");
    }
    block.push_str("</drift>");
    Some(block)
}
