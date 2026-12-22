//! Need G37, the two MED lines of the fourth reading of the text layer: the index entry that the ERASE of an old-door
//! edit itself writes holds the words of every operation that stays in the head; and a link's cause is the one its
//! edit's row stores, so ONE writer's late old-door edit from a second machine leaves a pin as it was.

use super::body_moves::{everyone};
use core_memory::*;
use core_rows::memory::Query;

fn found(v: &super::body_moves::Vault, word: &str) -> bool {
    !plain_search(&v.view(), &everyone(), &Query { words: Some(word.into()), limit: 5, ..Query::default() }).is_empty()
}
