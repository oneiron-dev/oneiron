//! A mark on a turn or on one message of it: put, taken back, and read with the turn it stands on.
//!
//! An entry of a reaction is a CLAIM of Memory's about the turn or the message: one for each put and one for each
//! take-back, each under an identity of its own, so nothing is written over and the entries of two machines that were
//! apart both stand when they meet. Which marks stand is the one rule of `core_pack_api::reaction_chain` over those
//! entries, asked by both acts and by every read; a mark mirrored from a platform is an entry of the same list. No row
//! says that a mark stands, so none can say otherwise than its entries do.
//!
//! A mark is no turn: it wakes nobody, answers no ask, and moves no head and no session.

use super::kept::LastConversation;
use super::{Call, done, refuse};
use crate::forms::{Reacted, ReactionArgs, ReactionSeen, ReactorSeen, TurnSeen};
use crate::kept_forms::{message_row_key, message_row_key_in, turn_row_key, turn_row_key_in};
use crate::{kinds, receipts, verbs, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::reaction_chain::{
    BoundIds, ChainMove, MarkFault, NoReactionToRemove, PutFacts, PutFault, ReactionEntry, Reactor,
    chain_of, check_mark, judge_put, standing_in, standing_puts, take_back_move,
};
use core_pack_api::rows::conversation::stamped_level;
use core_pack_api::rows::memory::{
    ApprovalState, BeliefState, ClaimBody, EntityId, Filter, NewClaim, Source, Stake, TABLE_CLAIM,
    WriteContext, Writer, WriterClass, claim_subject_of, read_entity,
};
use core_pack_api::rows::scope::{Moment, Place, Window, level};
use core_pack_api::rows::store::{Batch, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The kind of a person's row in Memory's table of entities (People's).
const PERSON: Name = Name::new("people.person");

/// The reads that give a turn to their caller, with its marks and its files. A wake's look at a room and a carried answer's
/// look for its head go through the same page and read no mark.
pub(super) const GIVES_TURNS: [Name; 5] = [
    verbs::READ_ROOM,
    verbs::READ_THREAD,
    verbs::READ_REPLIES,
    verbs::READ_TURN,
    verbs::READ_SPAN,
];

/// What the claim of one entry says, as JSON. What it is about, who wrote it and where it stands are the claim's own.
#[derive(Serialize, Deserialize)]
struct Said {
    mark: String,
    /// False: the entry takes the mark back.
    put: bool,
    by: Reactor,
    /// The reaction's own time, by which the entries of a chain are ordered.
    occurred_at: Moment,
    /// The platform's own id of a mirrored add; none on an entry made here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<String>,
}

/// The claims that are entries of reactions.
fn of_reactions() -> Filter {
    Filter {
        kinds: vec![kinds::REACTION],
        ..Filter::default()
    }
}

/// Every entry this act is shown on the row at `about`, the oldest first. Two of one moment stand in the order of
/// their keys, so every machine that holds the same entries reads the same chain.
fn entries(call: &Call<'_>, about: &RowKey, of_reactions: &Filter) -> Vec<ReactionEntry> {
    let Some(subject) = claim_subject_of(about) else {
        return Vec::new();
    };
    // The act's own view, not the watched one: Memory reads a range of it and no row past the last claim it gives.
    let claims = call.core.memory().read_rows_after(
        call.view.view,
        &TABLE_CLAIM,
        of_reactions,
        &subject.0.to_stored(),
        None,
        0,
    );
    let mut entries: Vec<(Moment, Vec<u8>, ReactionEntry)> = claims
        .into_iter()
        // As a turn is read: from a place that holds the act's place.
        .filter(|seen| call.cx.place.is_inside(&seen.row.place))
        .filter_map(|seen| {
            let claim: ClaimBody = seen.row.read()?;
            let stands = claim.belief == BeliefState::Believed
                && claim.approval == ApprovalState::Approved
                && claim.subject == subject;
            let said: Said = serde_json::from_str(&claim.value).ok().filter(|_| stands)?;
            let entry = ReactionEntry {
                turn: about.clone(),
                by: said.by,
                mark: said.mark,
                put: said.put,
                occurred_at: said.occurred_at,
                origin: said.origin,
            };
            Some((entry.occurred_at, seen.key.key, entry))
        })
        .collect();
    entries.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    entries.into_iter().map(|(.., entry)| entry).collect()
}

/// `talk.reaction.put` and, with `put` false, `talk.reaction.take_back`. Whoever may not post in the room was refused
/// before this runs (`house_access::guard`).
pub(super) fn react(call: &Call<'_>, args: ReactionArgs, put: bool) -> Result<Answer, Refusal> {
    check_mark(&args.mark).map_err(mark_refused)?;
    // The proved actor, and no word of the input: a person or an agent. A pack's own act is nobody of the room.
    let by = call.cx.actor.person_id().map(Reactor::Person);
    let by = by.ok_or_else(|| put_refused(PutFault::NotTheActor))?;
    let turn = turn_row_key(args.room, args.turn);
    let message = args
        .message
        .map(|message| message_row_key(args.room, args.turn, message));
    let about = message.as_ref().unwrap_or(&turn);
    // The band of a row this act is shown, as a turn is read: from a place that holds the act's place.
    let band = |key: &RowKey| {
        let row = call.view.get(key)?;
        let held = call.cx.place.is_inside(&row.place);
        held.then(|| stamped_level(&key.table, &row.body).unwrap_or(level::UNSTAMPED))
    };
    // A message is marked under its turn, where the reads give it: the entry stands at the stricter band of the two.
    let level = band(&turn).and_then(|of_turn| Some(band(about)?.max(of_turn)));

    let entries = entries(call, about, &of_reactions());
    let standing = standing_in(&entries, &BoundIds::new(), &by, &args.mark);
    let chain = chain_of(&entries, &by, &args.mark);
    let at = call.cx.at;
    let asked = if put {
        let facts = PutFacts {
            reactor_is_the_actor: true,
            turn_is_live: level.is_some(),
            may_write_in_the_room: true,
            // The reaction's own time is this act's: it is shown the row now or not at all.
            read_the_turn_at_its_occurrence: level.is_some(),
            awaits_confirmation: false,
        };
        let verdict = judge_put(&standing, facts, at, at, 0).map_err(put_refused)?;
        verdict.chain
    } else if level.is_some() {
        take_back_move(&chain, &standing).map_err(nothing_to_take_back)?
    } else {
        return Err(put_refused(PutFault::NoLiveTurn));
    };
    let Some(level) = level.filter(|_| asked != ChainMove::Replayed) else {
        let as_it_stood = Reacted {
            stands: put,
            written: false,
        };
        return Ok(done(&as_it_stood, Batch::new()).ending_in(receipts::REACTION_REPLAYED));
    };

    // After every entry here that its writer was shown, whatever another machine's clock said when it wrote them: a
    // take-back is never older than the put it takes back, and of two who put a mark the first is named first.
    let after = entries
        .iter()
        .map(|entry| entry.occurred_at.0.saturating_add(1))
        .max();
    let said = Said {
        occurred_at: Moment(after.unwrap_or(0).max(at.0)),
        mark: args.mark,
        put,
        by,
        origin: None,
    };
    let claim = NewClaim {
        // Set by the move, from the row the claim is about.
        subject: EntityId(args.turn),
        predicate: kinds::REACTION,
        value: serde_json::to_string(&said).expect("plain data"),
        holds: Window::ALWAYS,
        place: call.cx.place,
        // Witnessed, and no statement of a person's that another's mark on the same message would contradict.
        source: Source::Observed,
        stake: Stake::Ordinary,
        level,
        // The turn too for a mark on a message of it, so the turn's erase takes the mark on every path.
        written_from: vec![turn.clone()],
        // The act's own id: no two acts write one entry, on one machine or on two.
        origin: call.cx.act.to_stored().to_vec(),
    };
    let memory = call.core.memory();
    let writer = WriteContext {
        writer: memory.writer().unwrap_or(Writer {
            id: call.cx.actor.id,
            class: WriterClass::Outside,
        }),
        at,
    };
    let declared = &call.body.decl.kinds;
    let kind = declared
        .iter()
        .find(|kind| kind.name == kinds::REACTION)
        .expect("the pack declares the kind it writes");
    let (_, batch) =
        memory.state_claim_about_record(call.view.view, kind, &writer, about, claim)?;
    let reacted = Reacted {
        stands: put,
        written: true,
    };
    let word = if put {
        receipts::REACTED
    } else {
        receipts::REACTION_TAKEN_BACK
    };
    Ok(done(&reacted, batch).ending_in(word))
}

fn mark_refused(fault: MarkFault) -> Refusal {
    let why = match fault {
        MarkFault::Empty => "a mark is not empty",
        MarkFault::TooLong => "a mark is at most 64 characters",
        MarkFault::ControlCharacter => "a mark holds no control character",
    };
    refuse(words::MARK_REFUSED, why.into())
}

fn put_refused(fault: PutFault) -> Refusal {
    match fault {
        PutFault::NoLiveTurn => refuse(
            words::LINK_REFUSED,
            "no such turn of this room, or no such message of that turn, is shown here".into(),
        ),
        // Not reached by an act of a person of the room: its reactor is its actor, and its time is now.
        PutFault::NotTheActor | PutFault::Denied | PutFault::Occurrence(_) => refuse(
            words::NOT_IN_ROOM,
            "a mark is put by a person or an agent of the room, in an act of their own".into(),
        ),
    }
}

fn nothing_to_take_back(_: NoReactionToRemove) -> Refusal {
    refuse(
        words::NO_REACTION,
        "the caller never put this mark there: only its own mark is taken back".into(),
    )
}

/// Whether this act is shown no reaction at all, so none on any row of a page. One row of them tells it, and the view
/// keeps the answer until a row it was read from changes (`View::kept`). One that stands on a row of the page stands
/// at a place that holds the act's: another world's are not asked for.
fn none_shown(call: &Call<'_>) -> bool {
    let world = call.cx.place.world;
    let what = [b"talk.reactions.none".as_slice(), &world.to_stored()].concat();
    let view = call.view.view;
    if let Some(kept) = view.kept(&what) {
        return kept == [1];
    }
    let any = Filter {
        inside: Some(Place::whole_world(world)),
        ..of_reactions()
    };
    let memory = call.core.memory();
    let found = memory.read_rows_after(view, &TABLE_CLAIM, &any, &[], None, 1);
    // A look its deadline cut short found nothing out.
    if view.past_deadline() {
        return false;
    }
    view.keep(&what, &[u8::from(found.is_empty())]);
    found.is_empty()
}

/// Gives each of `turns`, and each of its messages, the marks that stand on it and who put them, for the reads that
/// give a turn to their caller. Every form of a page is made from these turns, so a page of headers has them too.
pub(super) fn mark(call: &Call<'_>, turns: &mut [TurnSeen]) {
    // The few rows of one turn are looked up at once: only a page of many asks first whether there is a mark to find.
    if !GIVES_TURNS.contains(call.verb) || (turns.len() > 1 && none_shown(call)) {
        return;
    }
    let of_reactions = of_reactions();
    let mut conversation = LastConversation::default();
    let mut names = BTreeMap::new();
    for seen in turns {
        let (conv, turn) = (conversation.of(seen.row.room), seen.turn);
        let about = turn_row_key_in(conv, turn);
        seen.reactions = standing(call, &about, &of_reactions, &mut names);
        for message in &mut seen.messages {
            let about = message_row_key_in(conv, turn, message.message);
            message.reactions = standing(call, &about, &of_reactions, &mut names);
        }
    }
}

/// The marks that stand on the row at `about`: each once, the first put first, with each who put it. `names` holds
/// the names read so far, so a page reads each person's row once.
fn standing(
    call: &Call<'_>,
    about: &RowKey,
    of_reactions: &Filter,
    names: &mut BTreeMap<Id, Option<String>>,
) -> Vec<ReactionSeen> {
    let entries = entries(call, about, of_reactions);
    let mut puts: Vec<(usize, &Reactor, &str)> = standing_puts(&entries, &BoundIds::new())
        .into_iter()
        .filter_map(|((by, mark), puts)| Some((*puts.first()?, by, mark)))
        .collect();
    puts.sort_unstable_by_key(|(first, ..)| *first);
    let mut marks: Vec<ReactionSeen> = Vec::new();
    let mut held: BTreeMap<&str, usize> = BTreeMap::new();
    for (_, by, mark) in puts {
        let name = match by {
            Reactor::Person(person) => names
                .entry(*person)
                .or_insert_with(|| name_of(call, *person))
                .clone(),
            Reactor::Outside { .. } => None,
        };
        let at = *held.entry(mark).or_insert(marks.len());
        if at == marks.len() {
            marks.push(ReactionSeen {
                mark: mark.to_owned(),
                by: Vec::new(),
            });
        }
        marks[at].by.push(ReactorSeen {
            reactor: by.clone(),
            name,
        });
    }
    marks
}

/// The name People shows for `person` now, when this act is shown their row.
fn name_of(call: &Call<'_>, person: Id) -> Option<String> {
    let (_, row) = read_entity(call.view, &EntityId(person))?;
    (row.kind == PERSON && !row.label.trim().is_empty()).then_some(row.label)
}
