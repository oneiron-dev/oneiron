// PORTED FROM crates/oneiron/src/conversation_dag/writes/messages.rs @ fc850abbb26
//! A message that joins a turn (FIX 9771): it joins a turn its own writer wrote, it goes on from a message of
//! that same turn, and it takes a place in the turn no other message holds. A message never moves the head, takes
//! its turn's session, and names no recipient: its turn addresses them.

use crate::forms::{ChoiceIntent, ChoiceSelection, RelayTurnRead, ViewPart, ViewRevision};
use crate::turn_files::ViewSeen;
use core_pack_api::base::Purpose;
use serde::Serialize;
use core_pack_api::base::Id;
use std::collections::BTreeSet;
use std::fmt;

/// Why a message may not join a turn; `reason` is the old refusal's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessageRefused {
    NotWritersTurn,
    ParentOffTurn,
    OrderTaken,
}

impl MessageRefused {
    pub fn reason(self) -> &'static str {
        match self {
            Self::NotWritersTurn => "a MESSAGE joins a DAG TURN its own writer appended",
            Self::ParentOffTurn => "a MESSAGE continues a MESSAGE of its own TURN",
            Self::OrderTaken => "a MESSAGE of this TURN holds that order",
        }
    }
}

impl fmt::Display for MessageRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

/// A message about to join `turn`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MessageJoin {
    pub writer: Id,
    pub turn: Id,
    /// The author the turn was written by; `None` for a turn that names none.
    pub turn_author: Option<Id>,
    /// The turn of the message it goes on from: `None` when it goes on from none, `Some(None)` when that message
    /// is no longer live or in no turn.
    pub parent_turn: Option<Option<Id>>,
    /// Its place in the turn.
    pub order: u32,
}

/// The checks of a message joining a turn, in the old order; `held_orders` are the places the turn's live
/// messages hold.
pub fn check_message_joins_turn(join: &MessageJoin, held_orders: &BTreeSet<u32>) -> Result<(), MessageRefused> {
    if join.turn_author != Some(join.writer) {
        return Err(MessageRefused::NotWritersTurn);
    }
    if join.parent_turn.is_some_and(|turn| turn != Some(join.turn)) {
        return Err(MessageRefused::ParentOffTurn);
    }
    if held_orders.contains(&join.order) {
        return Err(MessageRefused::OrderTaken);
    }
    Ok(())
}

/// Who a message's words are: its writer's, the system's, or a counterparty's (somebody else's speech).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MessageAuthor {
    Writer,
    System,
    Counterparty,
}

/// Whether the message is authored by its writer: a system's or a counterparty's words never are.
pub fn authored_by_writer(author: MessageAuthor) -> bool {
    author == MessageAuthor::Writer
}

/// Validate the whole plan against its lowering, never just a prefix of a frame. Unknown
/// components are still valid references: the reader, not the writer, chooses a renderer.
pub(crate) fn valid_view(text: &str, view: &ViewPart) -> bool {
    let scalars = text.chars().count();
    let mut after = 0;
    view.version != 0
        && !view.pack.trim().is_empty()
        && !view.component.trim().is_empty()
        && !text.trim().is_empty()
        && !view.blocks.is_empty()
        && view.blocks.iter().all(|block| {
            let start = after;
            after = block.end;
            start <= block.start && block.start < block.end && block.end as usize <= scalars
        })
}

pub(crate) fn revision(part: Id, text: &str, view: &ViewPart) -> ViewRevision {
    let bytes = postcard::to_allocvec(view).expect("a plain view");
    ViewRevision {
        semantic: Id::of(
            Purpose::new("talk.view.semantic"),
            &[&part.to_stored(), text.as_bytes()],
        ),
        presentation: Id::of(
            Purpose::new("talk.view.presentation"),
            &[&part.to_stored(), &bytes],
        ),
    }
}

/// The same ordered transcript for display, export and recall. The lowering is never a
/// second search hit. A presentation spanning split messages is attached only to the first.
#[derive(Debug, Serialize)]
pub struct TranscriptPart<'a> {
    pub message: Id,
    pub text: &'a str,
    pub presentation: Presentation<'a>,
}

#[derive(Debug, Serialize)]
pub enum Presentation<'a> {
    Text,
    Render(&'a ViewSeen),
    InstallOrOpen {
        pack: &'a str,
        component: &'a str,
        part: Id,
    },
}

impl RelayTurnRead {
    /// `supports` checks the installed pack, component and version. With no renderer the
    /// fallback carries no component payload or action, only an inert reference.
    pub fn transcript(&self, supports: impl Fn(&ViewPart) -> bool) -> Vec<TranscriptPart<'_>> {
        let Some(turn) = &self.turn else {
            return Vec::new();
        };
        let views = self.turn_files.iter().find(|p| p.turn == turn.turn);
        turn.messages
            .iter()
            .filter_map(|message| {
                let text = message.text.as_deref()?;
                let seen = views.and_then(|p| {
                    p.views
                        .iter()
                        .find(|v| v.row.messages.first() == Some(&message.message))
                });
                let presentation = match seen {
                    None => Presentation::Text,
                    Some(view) if supports(&view.row.view) => Presentation::Render(view),
                    Some(view) => Presentation::InstallOrOpen {
                        pack: &view.row.view.pack,
                        component: &view.row.view.component,
                        part: view.part,
                    },
                };
                Some(TranscriptPart {
                    message: message.message,
                    text,
                    presentation,
                })
            })
            .collect()
    }
}

impl ChoiceSelection {
    /// Keep the cursor on the option id, not the list position. A surviving anchor in
    /// an edited card is a reference only; a fresh press must name the new revision.
    pub fn reanchor(&self, turn: Id, view: &ViewSeen) -> Option<Self> {
        view.options.contains(&self.option).then(|| Self {
            turn,
            revision: view.row.revision,
            option: self.option.clone(),
            intent: ChoiceIntent::Reference,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("talk.test.message-join");

    #[test]
    fn fix_9771_a_message_joins_its_writers_turn_after_a_message_of_it_at_a_free_place() {
        let writer = Id::of(TEST, &[&[1]]);
        let turn = Id::of(TEST, &[&[2]]);
        let join = MessageJoin {
            writer,
            turn,
            turn_author: Some(writer),
            parent_turn: None,
            order: 1,
        };
        let held = BTreeSet::from([0]);
        assert_eq!(check_message_joins_turn(&join, &held), Ok(()));
        let other = MessageJoin {
            turn_author: Some(Id::of(TEST, &[&[9]])),
            ..join
        };
        assert_eq!(check_message_joins_turn(&other, &held), Err(MessageRefused::NotWritersTurn));
        let unnamed = MessageJoin { turn_author: None, ..join };
        assert_eq!(check_message_joins_turn(&unnamed, &held), Err(MessageRefused::NotWritersTurn));
        let continued = MessageJoin { parent_turn: Some(Some(turn)), ..join };
        assert_eq!(check_message_joins_turn(&continued, &held), Ok(()));
        for off in [Some(Some(Id::of(TEST, &[&[3]]))), Some(None)] {
            let off_turn = MessageJoin { parent_turn: off, ..join };
            assert_eq!(check_message_joins_turn(&off_turn, &held), Err(MessageRefused::ParentOffTurn));
        }
        let taken = MessageJoin { order: 0, ..join };
        assert_eq!(check_message_joins_turn(&taken, &held), Err(MessageRefused::OrderTaken));
    }
}
