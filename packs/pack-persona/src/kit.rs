//! The kit's rules: pure. Which rows are nearest a situation, and how the chosen rows are laid out and cut to a room.
//!
//! The order is the continuity study's: facts first (they cross to another model anyway), then what the person was
//! told, then the worked cases (the part that carries judgment and needs the most room), then dialogue last, nearest
//! the conversation. The compile writes the rows' own words and the fixed headings below, and no other word: no
//! adjective and no trait label (the study measured that labels cost voice).

use crate::forms::KitSection;
use crate::standing::tokens;
use std::collections::{BTreeMap, BTreeSet};

/// The heading of each part, and the line that opens one exchange. Every other byte of a kit is a row's.
pub const PERSONA: &str = "PERSONA";
pub const RULINGS: &str = "RULINGS";
pub const CASEBOOK: &str = "CASEBOOK";
pub const EXCHANGES: &str = "EXCHANGES";
pub const EXCHANGE_START: &str = "<START>";

/// One word cut to what it shares with its other forms: a plural, a past or a progressive ending and a final `e` go
/// (`measured`, `measuring` and `measure` are one stem). Words outside ASCII are kept whole.
fn stem(word: &str) -> &str {
    if !word.is_ascii() {
        return word;
    }
    let cut = ["ing", "ed", "es", "s"].iter().find(|ending| word.len() >= ending.len() + 4 && word.ends_with(**ending)).map_or(word, |ending| &word[..word.len() - ending.len()]);
    if cut.len() >= 5 { cut.strip_suffix('e').unwrap_or(cut) } else { cut }
}

/// The stems of a text: its runs of letters and digits of three characters or more, in lower case.
pub fn stems(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase();
    lower.split(|c: char| !c.is_alphanumeric()).filter(|word| word.chars().count() >= 3).map(|word| stem(word).to_owned()).collect()
}

/// How near each candidate is to `situation`: the sum, over the stems both hold, of how rare each stem is among the
/// candidates (a stem every candidate holds says nothing; one that a single candidate holds says most). Whole
/// numbers, so the order is the same on every machine.
pub fn nearness(situation: &str, candidates: &[&str]) -> Vec<u64> {
    let asked = stems(situation);
    let held: Vec<BTreeSet<String>> = candidates.iter().map(|text| stems(text)).collect();
    let mut holders: BTreeMap<&str, u64> = BTreeMap::new();
    for stem in held.iter().flatten().filter(|stem| asked.contains(*stem)) {
        *holders.entry(stem).or_default() += 1;
    }
    let all = candidates.len() as u64;
    held.iter().map(|stems| stems.iter().filter_map(|stem| holders.get(stem.as_str())).map(|holders| 1_000 * all / holders).sum()).collect()
}

/// One row chosen for a kit, in the kit's order: its part, the row, and its words as the kit writes them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen<K> {
    pub section: KitSection,
    pub row: K,
    pub text: String,
}

fn heading(section: KitSection) -> &'static str {
    match section {
        KitSection::Persona => PERSONA,
        KitSection::Ruling => RULINGS,
        KitSection::Case => CASEBOOK,
        KitSection::Exchange => EXCHANGES,
    }
}

/// Lays the chosen rows out and cuts them to `room` tokens ([`tokens`], which never counts too few). A row is taken
/// whole when it still fits, with its part's heading where it is the part's first; a row that does not fit is left
/// out, and a later, smaller one may still be taken. Answers the text, and for each chosen row whether it was taken.
/// Facts and rulings are one line each; cases and exchanges are set apart by an empty line.
pub fn lay_out<K>(chosen: &[Chosen<K>], room: u32) -> (String, Vec<bool>) {
    let (mut text, mut taken, mut used, mut open) = (String::new(), Vec::with_capacity(chosen.len()), 0u32, None);
    for row in chosen {
        let apart = matches!(row.section, KitSection::Case | KitSection::Exchange);
        let mut piece = String::new();
        if open != Some(row.section) {
            piece.push_str(if text.is_empty() { "" } else { "\n\n" });
            piece.push_str(heading(row.section));
        } else if apart {
            piece.push('\n');
        }
        piece.push('\n');
        piece.push_str(&row.text);
        let cost = tokens(&piece);
        let fits = used.checked_add(cost).is_some_and(|sum| sum <= room);
        if fits {
            text.push_str(&piece);
            used += cost;
            open = Some(row.section);
        }
        taken.push(fits);
    }
    (text, taken)
}
