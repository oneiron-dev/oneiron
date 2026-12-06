//! Need G50, run 4, piece 1: the commit's kept floors and ABSENCE. Machine 2 holds a private thread's turn and its
//! conversation (which names the thread) before the act that starts the thread is counted there.

use super::*;
use core_base::fingerprint::Purpose;
use core_rows::conversation::{ConversationBody, ConversationId, MessageBody, MessageId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, Within, conversation_key, message_key, session_key, turn_key};
use core_rows::scope::{Axis, Moment, level};
use core_rows::store::{Change, Expected, Stamp};
use core_scope::reader::Sources;
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.gate.kept_floor");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn place(axis: &str) -> Place {
    Place { relationship: Axis::One(id(axis)), ..Place::whole_world(id("world")) }
}
fn apply(w: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("ana"), when: Moment(at), basis: id("act"), machine: id("machine 2") };
    w.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
/// A conversation held in `within`, born with its session and one turn at `at`: the batch, and the turn's key.
fn born(name: &str, within: Option<Within>, at: Place) -> (Batch, RowKey) {
    let c = ConversationId::of(&[name.as_bytes()]);
    let conversation = ConversationBody { person: id("ana"), at: Moment(1), level: level::PRIVATE, within, kept: Vec::new() };
    let turn = TurnBody { conversation: c, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(1), follows: None, thread: None, text: format!("the words of {name}"), level: level::PRIVATE, kept: Vec::new() };
    let session = SessionBody { conversation: c, at: Moment(1), anchor: None, seated: None, level: level::PRIVATE, kept: Vec::new() };
    let key = turn_key(c, TurnId::of(&[name.as_bytes()]));
    let batch = Batch::new()
        .put(Draft::in_form(session_key(c, SessionId::of(&[b"s"])), TABLE_SESSION, at, &session).expect("a form encodes"))
        .expect(conversation_key(c), Expected::Absent)
        .put(Draft::in_form(conversation_key(c), TABLE_CONVERSATION, at, &conversation).expect("a form encodes"))
        .expect(key.clone(), Expected::Absent)
        .put(Draft::in_form(key.clone(), TABLE_TURN, at, &turn).expect("a form encodes"));
    (batch, key)
}

#[test]
fn g50_a_kept_put_whose_act_was_served_a_turn_before_its_roster_is_refused() {
    let thread = Within::Thread(id("the thread"));
    let (store, mut w) = Store::open_in_memory();
    let (arrived, turn) = born("the thread's", Some(thread), place("thread"));
    apply(&mut w, 5, arrived);
    let check = |batch: &Batch, served: &[&RowKey]| check_kept_rows_over(&store.snapshot(), batch, &[], &Sources::Proved(Vec::new()), served).map_err(|r| r.word);

    let (at_the_room, _) = born("a copy at the room", None, place("room"));
    assert_eq!(check(&at_the_room, &[&turn]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "an act served the turn before its roster puts nothing");
    let (at_home, _) = born("a copy at home", None, place("home"));
    assert_eq!(check(&at_home, &[&turn]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "nor at home");
    assert_eq!(check(&at_the_room, &[]), Ok(()), "the same put by an act served nothing of it lands");
    let (in_the_thread, _) = born("another in the thread", Some(thread), place("thread"));
    assert_eq!(check(&in_the_thread, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a conversation that names a roster not folded here is not born");

    apply(&mut w, 6, Batch::new().put(Draft::new(core_memory::kept_readers::roster_key(thread), core_scope::KIND_THREAD_AUDIENCE, place("thread"), b"the thread's roster".to_vec())));
    assert_eq!(check(&in_the_thread, &[&turn]), Ok(()), "the roster folded: a turn of the thread at its place lands");
    // A turn that arrived without its conversation: a message of it says nowhere it belongs (a session or turn with
    // no conversation is refused first by the shape check, `memory.wrong_shape`).
    let alone = Batch::new().put(born("an orphan", None, place("home")).0.wants.into_iter().filter_map(|want| match want {
        Want::Put(d) if d.key.table == TABLE_TURN => Some(d),
        _ => None,
    }).next().expect("the turn's draft"));
    apply(&mut w, 7, alone);
    let (c, t) = (ConversationId::of(&[b"an orphan"]), TurnId::of(&[b"an orphan"]));
    let m = MessageBody { conversation: c, turn: t, order: 0, text: "more of it".into(), level: level::PRIVATE, kept: Vec::new() };
    let key = message_key(c, t, MessageId::of(&[b"m"]));
    let message = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::in_form(key, TABLE_MESSAGE, place("home"), &m).expect("a form encodes"));
    assert_eq!(check(&message, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a message of a turn whose conversation stands nowhere here is not born");
    let (no_roster_named, _) = born("a person's own at the thread's place", None, place("thread"));
    assert_eq!(check(&no_roster_named, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a conversation at a roster's place names that roster");
}
