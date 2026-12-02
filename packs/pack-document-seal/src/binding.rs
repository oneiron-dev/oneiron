//! The seal's binding, the compiled part's one sharp rule (SEAL-I2). Ported from the old organ host's binding
//! (`crates/oneiron-organ-host/src/seal/binding.rs`): the key signs only a hash this part computed itself over a
//! signature place (a revision) it wrote after the frozen bytes, once for each place; an ask that names another
//! operation, another place, another range or a place already signed is refused before Secret is asked. Byte checks
//! only: no PDF is parsed here.
// CHOICE[SEAL-2]: the check of SEAL-I2 is in the compiled part, never in the organ.
// NOT PORTED YET: the check that the organ's signed attributes are exactly the three a seal signs (content type,
// this place's messageDigest, the signing certificate) and the admission of the sealed output by the CMS in its
// hole (`signed_attributes`, `holds_issued`): both read DER with the leaf's crates (SEAL-LEAF).
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use sha2::{Digest, Sha256};

/// One signature place written after the frozen bytes: what is appended, and its ByteRange
/// `[0, open, close, rest]` in the whole revision (the frozen bytes, then `suffix`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revision {
    pub suffix: Vec<u8>,
    pub byte_range: [u64; 4],
}

/// The organ's ask for one signature: no digest, the place and its range only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignAsk {
    pub operation: Id,
    pub revision: u32,
    pub byte_range: [u64; 4],
}

/// One seal call's binding: the frozen bytes, the places written after them, the places already signed.
pub struct Binding<'a> {
    operation: Id,
    frozen: &'a [u8],
    revisions: &'a [Revision],
    signed: Vec<usize>,
}

fn refused(why: &str) -> Refusal {
    Refusal::new(words::INPUT_REFUSED, why.to_string())
}

/// The hole of `revision`: the offsets of its `<` and one past its `>` in the whole revision. `None` unless the
/// ByteRange starts at 0, leaves out exactly the hole and runs to the revision's end, the hole lies after the frozen
/// bytes, holds an even, non-zero count of hex digits between its delimiters, and is all ASCII zeros.
pub fn hole(frozen_len: usize, revision: &Revision) -> Option<(usize, usize)> {
    let len = frozen_len.checked_add(revision.suffix.len())?;
    let [start, open, close, rest] = revision.byte_range.map(|at| usize::try_from(at).ok());
    let (open, close, rest) = (open?, close?, rest?);
    let digits = close.checked_sub(open)?.checked_sub(2)?;
    if start != Some(0) || open < frozen_len || digits == 0 || !digits.is_multiple_of(2) || close.checked_add(rest)? != len {
        return None;
    }
    let hole = &revision.suffix[open - frozen_len..close - frozen_len];
    let zeros = &hole[1..hole.len() - 1];
    (hole[0] == b'<' && hole[hole.len() - 1] == b'>' && zeros.iter().all(|byte| *byte == b'0')).then_some((open, close))
}

impl<'a> Binding<'a> {
    /// Checks the places before any organ sees them: one or more (one per rung of the reserved size's ladder, or
    /// one larger place written when they held too little; old FIX 6270), each a hole of ASCII zeros after the
    /// frozen bytes that its ByteRange leaves out, and nothing else.
    pub fn new(operation: Id, frozen: &'a [u8], revisions: &'a [Revision]) -> Result<Binding<'a>, Refusal> {
        if revisions.is_empty() || revisions.iter().any(|revision| hole(frozen.len(), revision).is_none()) {
            return Err(refused("a signature place is not a hole of zeros after the frozen bytes"));
        }
        Ok(Binding { operation, frozen, revisions, signed: Vec::new() })
    }

    /// Admits one ask for a signature and answers the hash of the bytes the place covers, computed here: the
    /// frozen bytes, then the place's bytes before and after its hole. Refused, before Secret is asked, when the
    /// ask is for another operation, names no place of this call, names another range, or names a place already
    /// signed. The operation is a fixed-length id, so the old bounded alias (FIX 6271) has nothing to bound.
    pub fn admit_sign_ask(&mut self, ask: &SignAsk) -> Result<[u8; 32], Refusal> {
        if ask.operation != self.operation {
            return Err(refused("the operation is not this call's"));
        }
        let index = usize::try_from(ask.revision).unwrap_or(usize::MAX);
        let revision = self.revisions.get(index).ok_or_else(|| refused("no such signature place"))?;
        let (open, close) = hole(self.frozen.len(), revision).ok_or_else(|| refused("no such signature place"))?;
        if ask.byte_range != revision.byte_range {
            return Err(refused("not the place's ByteRange"));
        }
        if self.signed.contains(&index) {
            return Err(refused("the place is signed already"));
        }
        let base = self.frozen.len();
        let content: [u8; 32] = Sha256::new().chain_update(self.frozen).chain_update(&revision.suffix[..open - base]).chain_update(&revision.suffix[close - base..]).finalize().into();
        self.signed.push(index);
        Ok(content)
    }
}
