// PORTED FROM crates/oneiron/src/conversation_dag/writes/messages.rs @ fc850abbb26
//! A message that joins a turn (FIX 9771): it joins a turn its own writer wrote, it goes on from a message of
//! that same turn, and it takes a place in the turn no other message holds. A message never moves the head, takes
//! its turn's session, and names no recipient: its turn addresses them.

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

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;

    const TEST: Purpose = Purpose::new("talk.test.message-join");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    #[test]
    fn fix_9771_a_message_joins_its_writers_turn_after_a_message_of_it_at_a_free_place() {
        let join = MessageJoin { writer: id(1), turn: id(2), turn_author: Some(id(1)), parent_turn: None, order: 1 };
        let held = BTreeSet::from([0]);
        assert_eq!(check_message_joins_turn(&join, &held), Ok(()));
        let other = MessageJoin { turn_author: Some(id(9)), ..join };
        assert_eq!(check_message_joins_turn(&other, &held), Err(MessageRefused::NotWritersTurn));
        let unnamed = MessageJoin { turn_author: None, ..join };
        assert_eq!(check_message_joins_turn(&unnamed, &held), Err(MessageRefused::NotWritersTurn));
        let continued = MessageJoin { parent_turn: Some(Some(id(2))), ..join };
        assert_eq!(check_message_joins_turn(&continued, &held), Ok(()));
        for off in [Some(Some(id(3))), Some(None)] {
            let off_turn = MessageJoin { parent_turn: off, ..join };
            assert_eq!(check_message_joins_turn(&off_turn, &held), Err(MessageRefused::ParentOffTurn));
        }
        let taken = MessageJoin { order: 0, ..join };
        assert_eq!(check_message_joins_turn(&taken, &held), Err(MessageRefused::OrderTaken));
    }

    #[test]
    fn a_system_or_counterparty_message_is_not_its_writers_words() {
        assert!(authored_by_writer(MessageAuthor::Writer));
        assert!(!authored_by_writer(MessageAuthor::System));
        assert!(!authored_by_writer(MessageAuthor::Counterparty));
    }
}
