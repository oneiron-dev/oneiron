//! Need C-7 (commitments: a promise whose moves are newer claims): a body supersedes a believed claim it may
//! reach, by the old claim's key, with a newer claim of the same kind and subject. The new claim names the old;
//! the old reads as superseded and stays as history. A claim the reader is not shown, one of another kind and
//! one about another subject answer the one word and change nothing.

use super::body_moves::{Vault, whole};
use core_base::register::Name;
use core_memory::*;
use core_rows::scope::{Window};
use core_rows::store::{RowKey, View};

fn promise(subject: EntityId, value: &str, origin: &str) -> NewClaim {
    NewClaim { subject, predicate: Name::new("test.promises"), value: value.into(), holds: Window::ALWAYS, place: whole(), source: Source::UserStated, stake: Stake::Ordinary, level: 0, written_from: vec![], origin: origin.as_bytes().to_vec() }
}
fn body_of(v: &Vault, key: &RowKey) -> ClaimBody {
    v.view().get(key).and_then(|row| row.body::<ClaimBody>()).expect("the claim reads")
}
