//! The standing block's rules: pure.
//!
//! PORT of `crates/oneiron/src/persona_snapshot/standing.rs`: a name of 1 to 128 bytes that is not blank (lines 90
//! to 93); a block is the live claims, one line `predicate: words` each, joined by a line break (lines 395 to 420);
//! whole claims are cut from the end of the ranking until the text fits (lines 412 to 425). Not carried, by design
//! choice 6 of the pack's brief: the refusal when the reserve does not fit the session (lines 346 to 350); a reserve
//! that does not fit is cut to what fits and refuses no turn.

use core_pack_api::rows::store::RowKey;

/// The most bytes of a block's name (old `check_config`).
pub const NAME_MAX_BYTES: usize = 128;

/// True when `name` names a block: not blank, at most 128 bytes.
pub fn names_a_block(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= NAME_MAX_BYTES
}

/// The room the block takes: the reserve, cut to the session's room when one is named; 0 for no block.
pub fn room(reserve: i64, session: Option<u32>) -> u32 {
    let reserve = u32::try_from(reserve.max(0)).unwrap_or(u32::MAX);
    session.map_or(reserve, |s| reserve.min(s))
}

/// A token count with no tokenizer in a pack: one token for every four bytes, rounded up. It counts no fewer tokens
/// than a byte-pair tokenizer gives for most text, so a block cut by it fits.
// CHOICE[persona-token-count]: the old code counted with the engine's tokenizer; a pack names none, so it counts four bytes a token.
pub fn tokens(text: &str) -> u32 {
    u32::try_from(text.len().div_ceil(4)).unwrap_or(u32::MAX)
}

/// The block compiled from ranked claims (`key`, `predicate: words`): whole claims are cut from the end until the
/// text fits `room`. Answers the text, the claims used in order and how many were cut.
pub fn compile(ranked: &[(RowKey, String)], room: u32) -> (String, Vec<RowKey>, u32) {
    let mut kept = ranked.len();
    loop {
        let text = ranked[..kept].iter().map(|(_, line)| line.as_str()).collect::<Vec<_>>().join("\n");
        if tokens(&text) <= room || kept == 0 {
            let used = ranked[..kept].iter().map(|(key, _)| key.clone()).collect();
            return (text, used, u32::try_from(ranked.len() - kept).unwrap_or(u32::MAX));
        }
        kept -= 1;
    }
}
