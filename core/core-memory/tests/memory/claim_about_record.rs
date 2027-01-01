use super::fixture::{Vault, human, id, whole, word};
use core_base::register::Name;
use core_memory::narrowed::ScopedMemory;
use core_memory::*;
use core_rows::conversation::{
    ConversationBody, ConversationId, MessageBody, MessageId, SessionId, TABLE_CONVERSATION,
    TABLE_MESSAGE, TABLE_TURN, TurnBody, TurnId, conversation_key, message_key, turn_key,
};
use core_rows::memory::{MemoryCalls, TABLE_CLAIM, claim_subject_of};
use core_rows::scope::{Moment, ReaderScope, Window, level};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_scope::{ScopeValue, Sight};

fn door(floor: u8) -> ScopedMemory<'static> {
    ScopedMemory::for_reader(ReaderScope::sealed(ScopeValue { reader: id("reader"), at: Moment(1000), sights: vec![Sight { place: whole(), window: Window::ALWAYS, floor }] }))
}
fn reaction(origin: &str) -> NewClaim {
    super::fixture::new_claim(EntityId::of(&[b"set by the move"]), "test.reaction.mark", "thumbs up", origin)
}

#[test]
fn a_claim_is_stated_about_a_turn_or_one_message_of_it_and_only_by_a_reader_of_it() {
    let mut v = Vault::new();
    let (conversation, turn) = (ConversationId::of(&[b"c"]), TurnId::of(&[b"t"]));
    let about_turn = turn_key(conversation, turn);
    let about_message = message_key(conversation, turn, MessageId::of(&[b"m"]));
    let (at, level, kept) = (Moment(5), level::PRIVATE, Vec::new);
    let home = ConversationBody {
        person: id("reader"),
        at,
        level,
        within: None,
        kept: kept(),
    };
    let said = TurnBody {
        conversation,
        session: SessionId::of(&[b"s"]),
        author: id("alder"),
        at,
        follows: None,
        thread: None,
        text: "the pond froze".into(),
        level,
        kept: kept(),
    };
    let later = MessageBody {
        conversation,
        turn,
        order: 0,
        text: "and the geese left".into(),
        level,
        kept: kept(),
    };
    let rows = Batch::new()
        .put(
            Draft::in_form(
                conversation_key(conversation),
                TABLE_CONVERSATION,
                whole(),
                &home,
            )
            .expect("a form encodes"),
        )
        .put(
            Draft::in_form(about_turn.clone(), TABLE_TURN, whole(), &said).expect("a form encodes"),
        )
        .put(
            Draft::in_form(about_message.clone(), TABLE_MESSAGE, whole(), &later)
                .expect("a form encodes"),
        );
    v.apply(&human(5), rows);

    let kind = KindDecl::new(Name::new("test.reaction"), TABLE_CLAIM, Shape::Claim);
    let (reader, below) = (door(level::PRIVATE), door(level::PUBLIC));
    let state = |v: &Vault, by: &ScopedMemory<'_>, at: u64, about: &RowKey, origin: &str| {
        by.state_claim_about_record(&v.view(), &kind, &human(at), about, reaction(origin))
    };
    for (at, about, origin) in [
        (6, &about_turn, "act-1"),
        (7, &about_turn, "act-2"),
        (8, &about_message, "act-1"),
    ] {
        let (_, batch) = state(&v, &reader, at, about, origin).expect("a reader of the row");
        v.apply(&human(at), batch);
    }
    let view = v.view();
    let about = |row: &RowKey| {
        let subject = claim_subject_of(row).expect("a claim may be about this row");
        let under = view.scan(&TABLE_CLAIM, &subject.0.to_stored());
        under
            .into_iter()
            .map(|(key, _)| RowKey::new(TABLE_CLAIM, key))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (about(&about_turn).len(), about(&about_message).len()),
        (2, 1),
        "each claim stands under its own row's subject, and two entries about one row are two claims"
    );
    for claim in about(&about_turn).iter().chain(&about(&about_message)) {
        assert!(
            reader.read_row(&view, claim).is_some() && below.read_row(&view, claim).is_none(),
            "a claim is read by a reader of the row it is about alone"
        );
    }

    let nowhere = turn_key(conversation, TurnId::of(&[b"no such turn"]));
    for refused in [
        state(&v, &below, 9, &about_turn, "act-3"),
        state(&v, &reader, 9, &nowhere, "act-3"),
        state(&v, &reader, 9, &conversation_key(conversation), "act-3"),
    ] {
        assert_eq!(word(refused), core_memory::words::NOT_SHOWN);
    }
}
