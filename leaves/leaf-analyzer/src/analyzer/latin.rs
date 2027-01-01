// COPIED FROM crates/oneiron-retrieval/src/analyzer/latin.rs @ fc850abbb26
//! Snowball stemming for Latin, Cyrillic and Greek runs. A language hint selects the
//! stemmer since several languages can share a script.

use rust_stemmers::{Algorithm, Stemmer};
use unicode_segmentation::UnicodeSegmentation;

use super::emoji;
use super::normalize;
use super::token::{AnalyzerChannel, LanguageHint, Token, TokenKind};

// This order is part of the on-disk analyzer fingerprint.
pub(super) const STEMMERS: &[(LanguageHint, Algorithm)] = &[
    (LanguageHint::En, Algorithm::English),
    (LanguageHint::Es, Algorithm::Spanish),
    (LanguageHint::Fr, Algorithm::French),
    (LanguageHint::De, Algorithm::German),
    (LanguageHint::It, Algorithm::Italian),
    (LanguageHint::Pt, Algorithm::Portuguese),
    (LanguageHint::Nl, Algorithm::Dutch),
    (LanguageHint::Ru, Algorithm::Russian),
    (LanguageHint::Fi, Algorithm::Finnish),
    (LanguageHint::Hu, Algorithm::Hungarian),
    (LanguageHint::Sv, Algorithm::Swedish),
    (LanguageHint::No, Algorithm::Norwegian),
    (LanguageHint::Da, Algorithm::Danish),
    (LanguageHint::Ro, Algorithm::Romanian),
    (LanguageHint::Tr, Algorithm::Turkish),
    (LanguageHint::El, Algorithm::Greek),
];

pub fn algorithm_for(hint: LanguageHint) -> Option<Algorithm> {
    STEMMERS
        .iter()
        .find(|(lang, _)| *lang == hint)
        .map(|&(_, algorithm)| algorithm)
}

/// Emit stems at the surface position for both index and query runs, so a query for
/// `running` can find the shared stem in a document containing `runs`.
pub fn analyze(
    text: &str,
    offset_base: u32,
    position_base: u32,
    hint: Option<LanguageHint>,
    _query_mode: bool,
    out: &mut Vec<Token>,
) -> u32 {
    if text.is_empty() {
        return position_base;
    }

    let stemmer = hint.and_then(algorithm_for).map(Stemmer::create);
    let mut position = position_base;

    // Emoji can attach to a Latin run, but Unicode word segmentation skips them.
    let mut gap_start = 0usize;

    for (idx, word) in text.unicode_word_indices() {
        if gap_start < idx {
            position = emoji::emit_emoji_graphemes(
                &text[gap_start..idx],
                offset_base + gap_start as u32,
                position,
                out,
            );
        }
        gap_start = idx + word.len();

        let start = offset_base + idx as u32;
        let end = start + word.len() as u32;
        let folded = normalize::casefold(word);
        let folded_str: &str = folded.as_ref();

        out.push(Token::new(
            folded_str,
            start,
            end,
            position,
            AnalyzerChannel::Surface,
            TokenKind::Word,
        ));

        if let Some(stemmer) = stemmer.as_ref() {
            let stem = stemmer.stem(folded_str);
            if stem.as_ref() != folded_str {
                out.push(
                    Token::new(
                        stem.into_owned(),
                        start,
                        end,
                        position,
                        AnalyzerChannel::Stem,
                        TokenKind::Word,
                    )
                    .overlay(),
                );
            }
        }

        position += 1;
    }

    if gap_start < text.len() {
        position = emoji::emit_emoji_graphemes(
            &text[gap_start..],
            offset_base + gap_start as u32,
            position,
            out,
        );
    }

    position
}
