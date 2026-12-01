// PORTED FROM crates/oneiron/src/merge_queue/staging.rs @ fc850abbb26
//! Staging in windows: which paths a batch stages, what a change must be to enter one, and the bytes a path stages.
//! Rules over values: no row, no view, no clock and no Setting inside.

use crate::composition::LineComposition;
use core_pack_api::base::fingerprint::{Id, file_hash};
use std::collections::{BTreeMap, BTreeSet};

/// The width of a path mask: the most proposals one batch holds. A fact of the stored form (`StagedPath::mask` is
/// a `u64` whose all-ones value is kept free), not a policy: a longer line is split into batches.
pub const MASK_WIDTH: usize = 63;

/// The widest window staged: a window of `w` stages `2^w - 1` paths, so the width a Setting hands in is held under
/// this ceiling (today's value is 6).
const WINDOW_CEILING: usize = 8;

/// The window width every rule over a batch's paths uses: the handed-in width, at least 1, under the ceiling.
pub(crate) fn window_width(width: usize) -> usize {
    width.clamp(1, WINDOW_CEILING)
}

/// The masks a batch of `count` proposals stages, ascending: for each window of `width` proposals, every nonempty
/// subset of it with every earlier window whole. Up to one window, every nonempty subset; the last mask is the
/// full batch, and every landed prefix is one of them. `width` is the value of `queue.speculation.width`.
pub fn speculative_masks(count: usize, width: usize) -> Vec<u64> {
    let (count, width) = (count.min(MASK_WIDTH), window_width(width));
    let mut masks = Vec::new();
    for start in (0..count).step_by(width) {
        let prefix = (1_u64 << start) - 1;
        let span = width.min(count - start);
        masks.extend((1..(1_u64 << span)).map(|subset| prefix | (subset << start)));
    }
    masks
}

/// What a file of a change expects to stand on: the verified base bytes, or their hash and length alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExpectedBase {
    Bytes(Vec<u8>),
    Hash { hash: [u8; 32], stored_len: u64 },
}

/// One file of a proposed change. `content: None` is a deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedFile {
    pub path: String,
    pub expected: Option<ExpectedBase>,
    pub content: Option<Vec<u8>>,
    /// The file carries the reviewed state change of a received bundle.
    pub received_state: bool,
}

/// One proposed change as staging reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProposedChange {
    pub proposal: Id,
    /// The green commit it was reviewed on.
    pub base_green: Id,
    pub files: Vec<ProposedFile>,
}

/// The bounds of an intake, handed in (today's numbers: a path of 4,096 bytes, 64 MiB for one request).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntakeBounds {
    pub path_bytes: usize,
    pub request_bytes: u64,
}

/// Why a request to enter is refused, in the order the old code tests them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntakeRefusal {
    /// The request holds no proposal.
    NoProposal,
    /// A proposal named twice, reviewed on another green, or with no file.
    IdentityOrBase,
    /// A file of a received bundle carries no state while another does.
    ReceivedFileWithoutState,
    /// A deletion that is not a reviewed delete operation.
    DeletionNotReviewed,
    /// A path named twice or over its bound, or an edit that changes nothing.
    DuplicateOversizedOrEmptyEdit,
    /// The request's content is over `IntakeBounds::request_bytes`.
    ContentOverLimit,
}

/// The shape rules of a request to enter, proposal by proposal, then the bound on the whole request. The mask's
/// width bounds each batch, not the request.
pub fn validate_proposals(proposals: &[ProposedChange], green: &Id, bounds: &IntakeBounds) -> Result<(), IntakeRefusal> {
    if proposals.is_empty() {
        return Err(IntakeRefusal::NoProposal);
    }
    let mut ids = BTreeSet::new();
    let mut total = 0_u64;
    for proposal in proposals {
        if !ids.insert(proposal.proposal) || proposal.base_green != *green || proposal.files.is_empty() {
            return Err(IntakeRefusal::IdentityOrBase);
        }
        let mut paths = BTreeSet::new();
        // A received bundle's files all carry their reviewed state change; an ordinary proposal's carry none.
        let received = proposal.files.iter().any(|file| file.received_state);
        for file in &proposal.files {
            if !file.received_state {
                if received {
                    return Err(IntakeRefusal::ReceivedFileWithoutState);
                }
                if file.content.is_none() {
                    return Err(IntakeRefusal::DeletionNotReviewed);
                }
                if expects(file, file.content.as_deref()) {
                    return Err(IntakeRefusal::DuplicateOversizedOrEmptyEdit);
                }
            }
            if !paths.insert(file.path.as_str()) || file.path.len() > bounds.path_bytes {
                return Err(IntakeRefusal::DuplicateOversizedOrEmptyEdit);
            }
            let content = file.content.as_ref().map_or(0, |bytes| bytes.len() as u64);
            total = total.saturating_add(content).saturating_add(file.expected.as_ref().map_or(0, stored_len));
        }
    }
    if total > bounds.request_bytes {
        return Err(IntakeRefusal::ContentOverLimit);
    }
    Ok(())
}

/// The bytes an expected base counts toward a request's bound.
fn stored_len(expected: &ExpectedBase) -> u64 {
    match expected {
        ExpectedBase::Bytes(bytes) => bytes.len() as u64,
        ExpectedBase::Hash { stored_len, .. } => *stored_len,
    }
}

/// Whether `actual` (`None`: no file) is the base `file` expects: the same bytes, or bytes of the same hash.
fn expects(file: &ProposedFile, actual: Option<&[u8]>) -> bool {
    match (&file.expected, actual) {
        (None, None) => true,
        (Some(ExpectedBase::Bytes(bytes)), Some(actual)) => bytes.as_slice() == actual,
        (Some(ExpectedBase::Hash { hash, .. }), Some(actual)) => file_hash(actual) == *hash,
        _ => false,
    }
}

/// The order a run was accepted in: the same work, declaration, predecessors and sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunOrder {
    pub work: Id,
    pub declaration: Id,
    pub predecessors: Vec<Id>,
    pub sequence: u64,
    pub proposals: Vec<Id>,
}

/// A run's accepted order narrowed to `members`: a survivors batch keeps it for its survivors, and each batch of a
/// split request for its own proposals.
pub fn narrowed_run_order(order: Option<RunOrder>, members: &[Id]) -> Option<RunOrder> {
    let members: BTreeSet<&Id> = members.iter().collect();
    order.map(|mut order| {
        order.proposals.retain(|stored| members.contains(stored));
        order
    })
}

/// The proposal's bytes overlap an earlier one's, or its base is stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stale;

/// The composition a path's first ordinary write starts: its verified base bytes and reviewed bytes, both UTF-8
/// text. `None` for a new file, a hash-only base or other bytes: a repeat there refuses as before.
pub fn first_composition(file: &ProposedFile) -> Option<LineComposition> {
    match (&file.expected, &file.content) {
        (Some(ExpectedBase::Bytes(base)), Some(content)) => LineComposition::new(base, content),
        _ => None,
    }
}

/// A repeated path's staged bytes: `file`'s changed lines added to the `actual` bytes earlier proposals staged,
/// when it names the same verified base and no change overlaps. Anything else keeps the whole-file refusal.
pub fn compose_staged(composition: Option<&mut LineComposition>, file: &ProposedFile, actual: Option<&[u8]>) -> Result<Vec<u8>, Stale> {
    let (Some(composition), Some(ExpectedBase::Bytes(base)), Some(content), Some(actual)) = (composition, &file.expected, &file.content, actual) else {
        return Err(Stale);
    };
    if base.as_slice() != composition.base() {
        return Err(Stale);
    }
    composition.compose(actual, content).map(|composed| composed.bytes).ok_or(Stale)
}

/// The bytes one path of a batch stages, by file path (`None`: the file is deleted): the proposals of `mask` in
/// batch order over `base`, the files of the base they touch. An excluded proposal's lines are never in it.
pub fn stage_mask(base: &BTreeMap<String, Vec<u8>>, proposals: &[ProposedChange], mask: u64) -> Result<BTreeMap<String, Option<Vec<u8>>>, Stale> {
    let mut staged: BTreeMap<String, Option<Vec<u8>>> = BTreeMap::new();
    // Each written path's composition; `None` when only its exact whole file is supported, so a repeat keeps the
    // stale-base refusal.
    let mut written: BTreeMap<&str, Option<LineComposition>> = BTreeMap::new();
    for (index, proposal) in proposals.iter().enumerate().take(MASK_WIDTH) {
        if mask & (1 << index) == 0 {
            continue;
        }
        // A received bundle applies its exact entries.
        if proposal.files.iter().any(|file| file.received_state) {
            for file in &proposal.files {
                staged.insert(file.path.clone(), file.content.clone());
                written.insert(file.path.as_str(), None);
            }
            continue;
        }
        for file in &proposal.files {
            let actual = match staged.get(&file.path) {
                Some(bytes) => bytes.clone(),
                None => base.get(&file.path).cloned(),
            };
            let composed = match written.get_mut(file.path.as_str()) {
                // A repeat whose whole preimage is the staged bytes (made on an earlier one's result) writes whole;
                // the path composes no further.
                Some(composition) if expects(file, actual.as_deref()) => {
                    *composition = None;
                    None
                }
                Some(composition) => Some(compose_staged(composition.as_mut(), file, actual.as_deref())?),
                None if expects(file, actual.as_deref()) => {
                    written.insert(file.path.as_str(), first_composition(file));
                    None
                }
                None => return Err(Stale),
            };
            staged.insert(file.path.clone(), composed.or_else(|| file.content.clone()));
        }
    }
    Ok(staged)
}
