// PORTED FROM crates/oneiron/src/feedback/conversation_training/source.rs and crates/oneiron/src/feedback/conversation_training.rs @ fc850abbb26
//! The rules of the selection of sources: values in, values out. Ported from old
//! `crates/oneiron/src/feedback/conversation_training/source.rs` (the C4 hook, the speaker's proof, the one-on-one
//! rule) and `crates/oneiron/src/feedback/conversation_training.rs` (`eligible`: the strict reading of worlds and
//! persons). Who wrote a message and which world it sits in come from the rows the body reads (the pack `talk`'s,
//! `// NAMES[talk]`), never from what a caller supplies. Every part that does not count leaves a removal with its
//! reason; a removal names keys, never text.

use crate::forms::{Reason, Removal};
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;

/// How a message names its author (old `WitnessMessageBodyAuthor`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Author {
    User,
    Companion,
    /// Somebody else's words, never its writer's.
    Counterparty,
    System,
}

/// Who stands behind a writer when it is a live actor of this vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Subject {
    Person(Id),
    Agent,
}

/// Who wrote one message, as the selection proves it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaker {
    Person(Id),
    Agent,
    /// None, several, another person's stamp, no live actor, or a counterparty.
    Unproven,
    System,
}

/// The speaker of a message: one writer, a live actor; a person's `user` message only in a turn stamped by that
/// person or by no actor (old FIX 7129: another person's stamp, or an unstamped turn, is unproven).
pub fn speaker(author: Author, writers: &[Id], subject: Option<Subject>, turn_stamped_by: Option<Option<Id>>) -> Speaker {
    match author {
        Author::System => return Speaker::System,
        Author::Counterparty => return Speaker::Unproven,
        Author::User | Author::Companion => {}
    }
    let distinct: BTreeSet<&Id> = writers.iter().collect();
    if distinct.len() != 1 {
        return Speaker::Unproven;
    }
    match (author, subject) {
        (Author::User, Some(Subject::Person(person))) => match turn_stamped_by {
            Some(actor) if actor.is_none_or(|a| a == person) => Speaker::Person(person),
            _ => Speaker::Unproven,
        },
        (_, Some(_)) => Speaker::Agent,
        (_, None) => Speaker::Unproven,
    }
}

/// A turn's stamp as [`speaker`] reads it (PORTED FROM old `source.rs`, `person_stamp`): `None` is a turn with no
/// stamp; `Some(None)` a stamp that names no actor. An actor this vault KNOWS is not a person (the agent a turn is
/// stamped for, old FIX 7129) reads as no actor; a person, or an id the vault does not know yet, is kept.
pub fn person_stamp(stamp: Option<Option<Id>>, known_not_a_person: impl Fn(&Id) -> bool) -> Option<Option<Id>> {
    stamp.map(|actor| actor.filter(|a| !known_not_a_person(a)))
}

/// Whether a message reads as imported (PORTED FROM old `source.rs`, `messages`): its turn has no stamp, or a stamp
/// marked imported (`turn_stamp_imported`: `None` for no stamp, and for a turn whose body does not read, which stamps
/// nothing); its room carries the import stamp; or it is not the system's and no writer edge names who wrote it.
pub fn imported(turn_stamp_imported: Option<bool>, room_imported: bool, author: Author, writers: &[Id]) -> bool {
    turn_stamp_imported.is_none_or(|imported| imported) || room_imported || (author != Author::System && writers.is_empty())
}

/// One message of a source, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub message: Vec<u8>,
    pub speaker: Speaker,
    /// Its turn or room carries an import stamp, or it has no writer edge.
    pub imported: bool,
    /// The transcript shows it.
    pub visible: bool,
    /// An attachment, a result, an import's provenance, any other passenger.
    pub carries_metadata: bool,
    /// The world it sits in; `None`: unplaced, it gives nothing.
    pub world: Option<Id>,
}

/// One source (a conversation or a run), as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub key: Vec<u8>,
    /// The room carries a hidden or deleted mark, is not a conversation, or its body does not read: it gives nothing
    /// (old `source.rs` 185 to 196, fail closed).
    pub hidden_or_unreadable: bool,
    /// The room's body carries the import stamp: every message of it reads as imported.
    pub imported: bool,
    pub world: Option<Id>,
    pub off_the_record: bool,
    /// The persons among the room's members.
    pub member_persons: Vec<Id>,
    /// Its messages in transcript order.
    pub parts: Vec<Part>,
}

/// What counts of one source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selected {
    /// The selected messages' keys, in transcript order.
    pub messages: Vec<Vec<u8>>,
    pub persons: BTreeSet<Id>,
    pub worlds: BTreeSet<Id>,
}

/// What the vault says of worlds and persons, read for this act.
pub trait Judge {
    /// The world's folded read is "everywhere": any narrower, conflicted or unknowable read is private.
    fn world_reads_everywhere(&self, world: &Id) -> bool;
    fn person_is_live(&self, person: &Id) -> bool;
    /// The person set `share.member.out` while `share.member.may_leave` is on.
    fn person_is_out(&self, person: &Id) -> bool;
}

/// The reason a part does not count, or `None` when it counts (the C4 hook, CALLS-4; FIX 5502).
pub fn part_withheld(part: &Part, out: bool) -> Option<Reason> {
    if part.imported || !part.visible || part.carries_metadata {
        return Some(Reason::HiddenOrImported);
    }
    if out {
        return Some(Reason::PersonOut);
    }
    match part.speaker {
        Speaker::Person(_) | Speaker::Agent => None,
        Speaker::Unproven => Some(Reason::NotOneWriter),
        Speaker::System => Some(Reason::HiddenOrImported),
    }
}

/// Selects what counts of one source, and every removal with its reason. A source that gives nothing answers
/// `None` for the selection and one removal of the whole source.
pub fn select(source: &Source, judge: &dyn Judge) -> (Option<Selected>, Vec<Removal>) {
    let whole = |reason| (None, vec![Removal { source: source.key.clone(), message: None, span: None, reason }]);
    if source.hidden_or_unreadable {
        return whole(Reason::HiddenOrImported);
    }
    if source.off_the_record {
        return whole(Reason::OffTheRecord);
    }
    let Some(room_world) = source.world else { return whole(Reason::PrivateWorld) };
    // The room's humans: its person members and every person who wrote in it.
    let mut humans: BTreeSet<Id> = source.member_persons.iter().copied().collect();
    humans.extend(source.parts.iter().filter_map(|p| match p.speaker {
        Speaker::Person(person) => Some(person),
        _ => None,
    }));
    let left_out: BTreeSet<Id> = humans.iter().copied().filter(|p| judge.person_is_out(p)).collect();
    // Their one-on-one with agents drops whole, agents' replies included.
    if humans.len() == 1 && left_out == humans {
        return whole(Reason::PersonOut);
    }
    let mut selected = Selected { worlds: BTreeSet::from([room_world]), ..Selected::default() };
    let mut removals = Vec::new();
    for part in &source.parts {
        let out = matches!(part.speaker, Speaker::Person(p) if left_out.contains(&p));
        let reason = if source.imported { Some(Reason::HiddenOrImported) } else { part_withheld(part, out).or(if part.world.is_none() { Some(Reason::PrivateWorld) } else { None }) };
        if let Some(reason) = reason {
            removals.push(Removal { source: source.key.clone(), message: Some(part.message.clone()), span: None, reason });
            continue;
        }
        selected.worlds.extend(part.world);
        if let Speaker::Person(person) = part.speaker {
            selected.persons.insert(person);
        }
        selected.messages.push(part.message.clone());
    }
    if selected.messages.is_empty() {
        return (None, removals);
    }
    // The strict reading (old `eligible`): every world reads everywhere, every person named is live.
    if !selected.worlds.iter().all(|w| judge.world_reads_everywhere(w)) {
        return whole(Reason::PrivateWorld);
    }
    if !selected.persons.iter().all(|p| judge.person_is_live(p)) {
        return whole(Reason::PersonOut);
    }
    (Some(selected), removals)
}
