//! Host validation for the by-value `model.slot.continue` operation.

use core_pack_api::base::register::Name;

include!("../../continuation.rs");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Operation,
    Frame,
    Parameters,
    File,
    Answer,
}

/// Check the whole by-value request before any dispatch. No named model is looked up.
pub fn decode_request(operation: &Name, frame: &[u8]) -> Result<ContinuationRequest, Refusal> {
    if operation != &Name::new("model.slot.continue") {
        return Err(Refusal::Operation);
    }
    let Ok((request, [])) = postcard::take_from_bytes::<ContinuationRequest>(frame) else {
        return Err(Refusal::Frame);
    };
    if !request.temperature.is_finite()
        || request.temperature < 0.0
        || !(request.top_p > 0.0 && request.top_p <= 1.0)
        || request.max_output_tokens == 0
        || request.seed == u32::MAX
        || request.n == 0
    {
        return Err(Refusal::Parameters);
    }
    // The prefix includes the complete little-endian revision, not just its low byte.
    if request.size == 0
        || request.bytes.len() as u64 != request.size
        || !request.bytes.starts_with(b"GGUF\x03\x00\x00\x00")
        || BlobHash::of(&request.bytes) != request.hash
    {
        return Err(Refusal::File);
    }
    Ok(request)
}

/// Bind a complete answer to the decoded request. The finish type admits only stop and length.
pub fn encode_answer(
    request: &ContinuationRequest,
    reply: &ContinuationReply,
) -> Result<Vec<u8>, Refusal> {
    if reply.hash != request.hash || reply.branches.len() != request.n as usize {
        return Err(Refusal::Answer);
    }
    // The seed space excludes u32::MAX, so wrapping_add would be off by one.
    for (i, branch) in (0..request.n).zip(&reply.branches) {
        let seed = (u64::from(request.seed) + u64::from(i)) % u64::from(u32::MAX);
        if branch.seed != seed as u32 {
            return Err(Refusal::Answer);
        }
    }
    postcard::to_allocvec(reply).map_err(|_| Refusal::Frame)
}
