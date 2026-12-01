//! The vocabulary of a send, and whether a platform carries a word. The words are data: each platform pack lists
//! the words it carries in its answer to `describe`, and this pack reads a meaning of its own from a few of them.

use crate::forms::{Described, WordCarried};

/// A reaction: a mark put on a turn, or taken back.
pub const REACT: &str = "react";
/// A message taken back at the platform: it carries no words.
pub const RETRACT: &str = "retract";

/// The entry of `word` in what a platform carries; else the words it offers, in its own order.
pub fn carried<'a>(described: &'a Described, word: &str) -> Result<&'a WordCarried, Vec<&'a str>> {
    described.words.iter().find(|carried| carried.word == word).ok_or_else(|| described.words.iter().map(|carried| carried.word.as_str()).collect())
}

/// True for a word that goes out with the words of its turn.
pub fn carries_text(word: &str) -> bool {
    !matches!(word, REACT | RETRACT)
}
