//! The standing block's rules: pure.
//!
//! PORT of `crates/oneiron/src/persona_snapshot/standing.rs`: a name of 1 to 128 bytes that is not blank (lines 90
//! to 93); a block is the live claims, one line `predicate: words` each, joined by a line break (lines 395 to 420);
//! whole claims are cut from the end of the ranking until the text fits (lines 412 to 425); the ranking (line 402) is
//! [`rank`]. Lines 346 to 350 held two
//! rules: a reader who is not the block's own agent is refused (carried, in the body's compile), and a reserve that
//! does not fit the session is refused (not carried, by design choice 6 of the pack's brief: it is cut to what fits
//! and refuses no turn).

use core_pack_api::rows::scope::Moment;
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

/// A token count with no tokenizer in a pack, made so that it does not count too few: one token for every character
/// outside ASCII (a kana, a kanji or a hangul syllable is one token or more in a byte-pair tokenizer), and one token
/// for every four bytes of ASCII, rounded up. A block cut by it is inside its room by this count.
// CHOICE[persona-token-count]: the old code counted with the engine's tokenizer; a pack names none until the core counts tokens for a pack.
pub fn tokens(text: &str) -> u32 {
    let ascii = text.bytes().filter(u8::is_ascii).count();
    let outside = text.chars().count() - ascii;
    u32::try_from(outside + ascii.div_ceil(4)).unwrap_or(u32::MAX)
}

/// One live claim of a block as it is ranked.
pub struct Ranked {
    /// Written by a person (an Owner's set); false: a model's proposal that a person accepted.
    pub persons_own: bool,
    pub believed_from: Option<Moment>,
    pub key: RowKey,
    /// `predicate: words`.
    pub line: String,
}

/// The order a block is compiled and cut in: the most salient first, so the cut from the end drops the least salient.
/// Old `standing.rs` line 402 ranked by the claim's `salience` (a number its writer set), then its id; the core's
/// claim holds no salience.
// CHOICE[persona-standing-order] (lead 2's ruling): a person's own statement before an accepted proposal, then the
// newer `believed.from`, then the key.
pub fn rank(mut claims: Vec<Ranked>) -> Vec<(RowKey, String)> {
    claims.sort_by(|a, b| b.persons_own.cmp(&a.persons_own).then_with(|| b.believed_from.cmp(&a.believed_from)).then_with(|| a.key.cmp(&b.key)));
    claims.into_iter().map(|c| (c.key, c.line)).collect()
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
