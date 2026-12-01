//! Staging in windows: which paths a batch stages, what a change must be to enter one, and the bytes a path stages.
//! Rules over values: no row, no view, no clock and no Setting inside.
// PURE MODULE A: signatures only; the port stands for the old `merge_queue/staging.rs`.
#![allow(unused_variables)]

use crate::composition::LineComposition;
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeMap;

/// The width of a path mask: the most proposals one batch holds. A fact of the stored form (`StagedPath::mask` is
/// a `u64` whose all-ones value is kept free), not a policy: a longer line is split into batches.
pub const MASK_WIDTH: usize = 63;

/// The masks a batch of `count` proposals stages, ascending: for each window of `width` proposals, every nonempty
/// subset of it with every earlier window whole. Up to one window, every nonempty subset; the last mask is the
/// full batch, and every landed prefix is one of them. `width` is the value of `queue.speculation.width`.
pub fn speculative_masks(count: usize, width: usize) -> Vec<u64> {
    todo!()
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
    todo!()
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
    todo!()
}

/// The proposal's bytes overlap an earlier one's, or its base is stale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stale;

/// The composition a path's first ordinary write starts: its verified base bytes and reviewed bytes, both UTF-8
/// text. `None` for a new file, a hash-only base or other bytes: a repeat there refuses as before.
pub fn first_composition(file: &ProposedFile) -> Option<LineComposition> {
    todo!()
}

/// A repeated path's staged bytes: `file`'s changed lines added to the `actual` bytes earlier proposals staged,
/// when it names the same verified base and no change overlaps. Anything else keeps the whole-file refusal.
pub fn compose_staged(composition: Option<&mut LineComposition>, file: &ProposedFile, actual: Option<&[u8]>) -> Result<Vec<u8>, Stale> {
    todo!()
}

/// The bytes one path of a batch stages, by file path (`None`: the file is deleted): the proposals of `mask` in
/// batch order over `base`, the files of the base they touch. An excluded proposal's lines are never in it.
pub fn stage_mask(base: &BTreeMap<String, Vec<u8>>, proposals: &[ProposedChange], mask: u64) -> Result<BTreeMap<String, Option<Vec<u8>>>, Stale> {
    todo!()
}
