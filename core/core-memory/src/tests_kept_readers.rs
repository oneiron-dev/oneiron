use crate::read::read_row_by_one_reader;
use core_base::fingerprint::{Id, Purpose};
use core_rows::conversation::{ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody, TurnId, Within, conversation_key, turn_key};
use core_rows::scope::{Axis,Moment,Place,Sight,Window,level};
use core_rows::store::{Batch, Change, Draft, Expected, RowKey, Stamp};
use core_scope::reader::{Proved, reader_scope};
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.kept_readers");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn world() -> Id {
    id("world")
}
fn place(axis: &str) -> Place {
    Place { relationship: Axis::One(id(axis)), ..Place::whole_world(world()) }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("ana"), when: Moment(at), basis: id("act"), machine: id("m") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
/// The private thread every test here starts, by the id its roster row is keyed by.
fn the_thread() -> Option<Within> {
    Some(Within::Thread(id("the thread")))
}
/// A turn at `place` of the conversation held in `within` (`None`: a person's own), with that conversation's row.
fn say_in(handle: &mut WriteHandle, at: u64, within: Option<Within>, place: Place, text: &str) -> RowKey {
    let conversation = ConversationId::of(&[b"c", format!("{within:?}").as_bytes()]);
    let key = turn_key(conversation, TurnId::of(&[text.as_bytes()]));
    let body = TurnBody { conversation, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(at), follows: None, thread: None, text: text.into(), level: level::PRIVATE, kept: Vec::new() };
    let c = ConversationBody { person: id("ana"), at: Moment(at), level: level::PRIVATE, within, kept: Vec::new() };
    let batch = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::in_form(key.clone(), TABLE_TURN, place, &body).expect("a form encodes"));
    apply(handle, at, batch.put(Draft::in_form(conversation_key(conversation), TABLE_CONVERSATION, place, &c).expect("a form encodes")));
    key
}
fn say(handle: &mut WriteHandle, at: u64, place: Place, text: &str) -> RowKey {
    say_in(handle, at, the_thread(), place, text)
}
/// The value a member reads with: the sights their rosters give, as the Gate's `scope_of` makes it.
// Absence must not open a private turn to a vault-wide reader.
#[test]
fn a_threads_turn_before_its_roster_is_folded_is_the_owners_alone() {
    use crate::kept_readers::{given_to_the_owner_alone, roster_admits_row};
    let (store, mut handle) = Store::open_in_memory();
    let turn = say(&mut handle, 5, place("thread"), "the private word");
    let orphan = turn_key(ConversationId::of(&[b"not here"]), TurnId::of(&[b"an orphan"]));
    let body = TurnBody { conversation: ConversationId::of(&[b"not here"]), session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(6), follows: None, thread: None, text: "an orphan".into(), level: level::PRIVATE, kept: Vec::new() };
    apply(&mut handle, 6, Batch::new().put(Draft::in_form(orphan.clone(), TABLE_TURN, place("elsewhere"), &body).expect("a form encodes")));
    let view = store.snapshot();
    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });
    let admin = reader_scope(id("eve"), Moment(100), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor: level::RESTRICTED }]));
    for key in [&turn, &orphan] {
        assert!(read_row_by_one_reader(&view, &owner, key).is_some(), "the Owner reads {key:?}");
        assert!(read_row_by_one_reader(&view, &admin, key).is_none(), "a vault-wide reader is given nothing of {key:?}");
        assert!(!roster_admits_row(&view, &admin, key), "the roster judge admits no vault-wide reader to {key:?}");
        assert!(given_to_the_owner_alone(&view, key), "{key:?} is the Owner's alone");
    }
}
