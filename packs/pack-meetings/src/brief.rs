//! The brief's order and its cut, pure. PORT of `calendar/prep/pack.rs` (`assemble_prep_pack`, `word_count_of`,
//! `take_words`, `PREP_SECTION_ORDER`). The rules kept:
//! - promises first, then the threads with the attendees, then what changed about them (MEET-I3);
//! - the ranking is total (section, then the newest first, then the id): two machines assemble the same brief;
//! - the ceiling is spent top-down on the whole delivered text (headings and markers count): a row that only partly
//!   fits is cut to the words that remain, the rest of the ranking is dropped, nothing is padded;
//! - nothing left: the brief is blank (`None`).
//!
//! The graph walk of its own (3 hops, 64 candidates) is not carried: the rows come from what the act's view gives
//! (a reader sees only what that reader may see, MEET-I4). // NAMES[recall-ranking]: its recall verb is to hand
//! the threads and the changes once it has names.

use core_pack_api::base::fingerprint::Id;

/// The sections, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Section {
    PriorCommitment,
    AttendeeThread,
    DossierDelta,
}

impl Section {
    fn heading(self) -> &'static str {
        match self {
            Section::PriorCommitment => "Promises",
            Section::AttendeeThread => "With",
            Section::DossierDelta => "Changed",
        }
    }
}

/// One row the brief may cite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub section: Section,
    pub observed_at: u64,
    pub id: Id,
    pub text: String,
}

/// The assembled brief: its text and the words it holds, and the ids of the items it kept, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assembled {
    pub text: String,
    pub words: usize,
    pub kept: Vec<Id>,
}

/// Ranks, spends the word ceiling on the WHOLE delivered text (each section's heading and each line's marker count
/// as the words they are), and groups into sections; `None` when nothing survived.
pub fn assemble(mut items: Vec<Item>, max_words: usize) -> Option<Assembled> {
    items.sort_by_key(|item| (item.section, std::cmp::Reverse(item.observed_at), item.id));
    let (mut text, mut kept, mut section, mut remaining) = (String::new(), Vec::new(), None, max_words);
    for item in items {
        let heading = usize::from(section != Some(item.section));
        // The heading (one word) when a section starts, the line's marker (one word), at least one word of the row.
        if remaining < heading + 2 {
            break;
        }
        let words = take_words(&item.text, remaining - heading - 1);
        if words.is_empty() {
            continue;
        }
        if heading == 1 {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(item.section.heading());
            text.push_str(":\n");
            section = Some(item.section);
        }
        remaining -= heading + 1 + word_count(&words);
        text.push_str("- ");
        text.push_str(&words);
        text.push('\n');
        kept.push(item.id);
    }
    (!kept.is_empty()).then(|| Assembled { words: word_count(&text), text, kept })
}

/// Words in one row, by the same whitespace split the ceiling is spent in.
pub fn word_count(text: &str) -> usize {
    text.split_whitespace().count()
}

/// The first `budget` words of `text`, joined again by single spaces.
pub fn take_words(text: &str, budget: usize) -> String {
    text.split_whitespace().take(budget).collect::<Vec<_>>().join(" ")
}
