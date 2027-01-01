// COPIED FROM crates/oneiron-retrieval/src/analyzer/cjk_ngram.rs @ fc850abbb26
//! Portable CJK segmentation and the bigram overlay shared by dictionary engines.
//! Callers must pass a single script run so no bigram crosses a script boundary.

use super::token::{AnalyzerChannel, Token, TokenKind};

/// Emit each character followed by its optional bigram at the same position.
pub fn analyze(text: &str, offset_base: u32, position_base: u32, out: &mut Vec<Token>) -> u32 {
    let mut pairs = bigrams(text, offset_base, position_base);
    let mut position = position_base;
    for (start, ch) in text.char_indices() {
        let end = start + ch.len_utf8();
        out.push(Token::new(
            &text[start..end],
            offset_base + start as u32,
            offset_base + end as u32,
            position,
            AnalyzerChannel::Surface,
            TokenKind::Cjk,
        ));
        if let Some(pair) = pairs.next() {
            out.push(pair);
        }
        position += 1;
    }
    position
}

/// Morphemes and bigrams share the same start but can end at different positions.
/// In 東京大学, for example, two morphemes can carry three character bigrams.
pub(super) fn emit_bigram_overlay(
    text: &str,
    offset_base: u32,
    position_base: u32,
    out: &mut Vec<Token>,
) -> u32 {
    let start = out.len();
    out.extend(bigrams(text, offset_base, position_base));
    position_base + (out.len() - start) as u32
}

fn bigrams(text: &str, offset_base: u32, position_base: u32) -> impl Iterator<Item = Token> + '_ {
    let mut chars = text.char_indices().peekable();
    let mut position = position_base;
    std::iter::from_fn(move || {
        let (start, _) = chars.next()?;
        let &(next, ch) = chars.peek()?;
        let end = next + ch.len_utf8();
        let token = Token::new(
            &text[start..end],
            offset_base + start as u32,
            offset_base + end as u32,
            position,
            AnalyzerChannel::CjkNgram,
            TokenKind::Cjk,
        )
        .overlay();
        position += 1;
        Some(token)
    })
}
