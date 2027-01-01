//! Turn decisions made by resolve.read and the observation listener.

use super::tag_stand_in as tag;
use super::*;
use core_pack_api::rows::conversation::{
    ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId, turn_key,
};
use core_pack_api::rows::memory::{
    EdgeBody, EntityBody, TABLE_EDGE, Writer, WriterClass, edge_key, entity_draft,
};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::Draft;
use pack_entity_resolution::forms::LinkState;
use pack_entity_resolution::tag_forms::{
    ContextLink, Freshness, ReadOutput as Tags, SpeakerLink, SpeakerTarget, TurnObserved,
};
use proofs_host::decode;
use proofs_host::models::{Rows, encode, id, stamp};

/// Read the keeper's form rather than the stand-in tagger's older turn entities. Steps
/// supplies exactly the rows visible to the resolver, and the tagger's reading of them.
fn keeper_read(
    vault: &mut Vault,
    steps: &Steps,
    body: TurnBody,
    mut observation: Observation,
    mut shown: Rows,
) -> Vec<Link> {
    let turn = turn_key(body.conversation, TurnId(id("turn")));
    let draft = Draft::in_form(turn.clone(), TABLE_TURN, home(), &body).unwrap();
    shown.0.extend([draft.stamped(&stamp("turn"))]);
    if observation.messages.is_empty() {
        observation.messages.push(turn.clone());
    }
    let tags = Tags {
        turns: vec![TurnObserved {
            turn: turn.clone(),
            state: Freshness::Current,
            observation,
        }],
        labels: [("person".into(), tag::PERSON.as_str().into())].into(),
        ..Tags::default()
    };
    let inner = steps.clone();
    steps.next(verbs::READ, move |call| {
        inner.next(tag::READ, move |_| {
            Ok(Answer {
                output: encode(&tags),
                ..Answer::default()
            })
        });
        call.answer_over(&shown)
    });
    links(vault, &turn)
}

fn said(author: EntityId, text: &str) -> TurnBody {
    TurnBody {
        conversation: ConversationId(id("conversation")),
        session: SessionId(id("session")),
        author: author.0,
        at: Moment(1),
        follows: None,
        thread: None,
        text: text.into(),
        level: level::PRIVATE,
        kept: vec![],
    }
}

fn visible_people(people: &[EntityId]) -> Rows {
    let body = EntityBody::new(tag::PERSON, "Sam");
    let row = |who: &EntityId| entity_draft(*who, home(), &body).stamped(&stamp("person"));
    Rows(people.iter().map(row).collect())
}

#[test]
fn keeper_offsets_skip_unreadable_messages_without_reading_the_conversation_as_a_document() {
    use core_pack_api::rows::conversation::{MessageBody, MessageId, TABLE_MESSAGE, message_key};

    let steps = Steps::default();
    let mut vault = steered(&steps);
    let old = person(&mut vault, "Legacy");
    let zoe = person(&mut vault, "Zoë Li");
    let (_, document): (Id, Id) = vault.owner(tag::PUT_TURN, &"Legacy", home());

    // Deliberate prefix collision: only the entity key may resolve to "Legacy".
    let conversation = ConversationId(document);
    let turn = TurnId(id("turn"));
    let message = message_key(conversation, turn, MessageId(id("message")));
    let bad = message_key(conversation, turn, MessageId(id("bad")));
    let text = "  Café: Zoë Li!\n";
    let body = MessageBody {
        conversation,
        turn,
        order: 0,
        text: text.into(),
        level: level::PRIVATE,
        kept: vec![],
    };
    let mut rows = Rows(vault.rows_and_reopen().into_iter().collect());
    let draft = Draft::in_form(message.clone(), TABLE_MESSAGE, home(), &body).unwrap();
    rows.0.extend([
        Draft::new(bad.clone(), TABLE_MESSAGE, home(), vec![]).stamped(&stamp("bad")),
        draft.stamped(&stamp("good")),
    ]);
    let start = text.find("Zoë Li").unwrap() as u32;
    let mut tags = observation(
        &[(0, 6), (start, start + "Zoë Li".len() as u32), (0, 6)],
        Moment(0),
    );
    tags.messages = vec![bad, message.clone(), RowKey::by_id(TABLE_ENTITY, document)];
    for (i, m) in tags.mentions.iter_mut().enumerate() {
        m.message = i as u32;
    }
    let mut turn_body = said(old, "");
    turn_body.conversation = conversation;
    for visible in [true, false] {
        if !visible {
            rows.0.remove(&message);
            // A shorter, valid span in the entity text must still find nothing.
            tags.mentions[1].start = 0;
            tags.mentions[1].end = 6;
        }
        let found = keeper_read(
            &mut vault,
            &steps,
            turn_body.clone(),
            tags.clone(),
            rows.clone(),
        );
        let got: Vec<_> = found
            .into_iter()
            .map(|l| (l.mention.message, l.binding, l.rung))
            .collect();
        let mut expected = vec![(2, Binding::Known(old), Rung::ExactKey)];
        if visible {
            expected.insert(0, (1, Binding::Known(zoe), Rung::ExactKey));
        }
        assert_eq!(got, expected);
    }
}

#[test]
fn resolve_turn_binds_speaker_links_from_turn_author() {
    let steps = Steps::default();
    let mut vault = steered(&steps);
    let author = EntityId(id("speaker"));
    let you = EntityId(id("recipient"));
    let mut body = said(author, "I asked you to call me");
    let addressed = std::collections::BTreeMap::from([("addressed_to", vec![you.0])]);
    body.kept = core_pack_api::rows::form::encode(&addressed).unwrap();
    let mut tags = observation(&[(0, 1), (8, 11), (20, 22)], Moment(1));
    for (mention, target) in [
        (0, SpeakerTarget::Speaker),
        (1, SpeakerTarget::Addressee),
        (2, SpeakerTarget::Speaker),
    ] {
        tags.mentions[mention].label = "pronoun".into();
        tags.speaker_links.push(SpeakerLink {
            mention: mention as u32,
            target,
            confidence: 0.8,
        });
    }
    let mut read = |people: &[EntityId]| {
        let rows = visible_people(people);
        keeper_read(&mut vault, &steps, body.clone(), tags.clone(), rows)
            .into_iter()
            .map(|link| (link.mention.start, link.binding, link.rung))
            .collect::<Vec<_>>()
    };
    let speaker = |at, entity| (at, Binding::Known(entity), Rung::Speaker);
    assert_eq!(
        read(&[author, you]),
        [speaker(0, author), speaker(8, you), speaker(20, author)]
    );
    assert_eq!(read(&[you]), [speaker(8, you)]);
    assert!(read(&[]).is_empty());
}

#[test]
fn a_role_uses_the_authors_visible_relationship_not_an_unrelated_edge() {
    let steps = Steps::default();
    let mut vault = steered(&steps);
    let author = EntityId(id("speaker"));
    let manager = EntityId(id("manager"));
    let friend = EntityId(id("friend"));
    let mut rows = visible_people(&[author, manager, friend]);
    for (to, relation) in [
        (manager, Name::new("manager")),
        (friend, Name::new("friend")),
    ] {
        let key = edge_key(author, to, &relation);
        let edge = EdgeBody {
            from: author,
            to,
            relation,
            weight: 1.0,
            level: level::PUBLIC,
            writer: Writer {
                id: author.0,
                class: WriterClass::Human,
            },
        };
        let draft = Draft::of(key, TABLE_EDGE, home(), &edge);
        rows.0.extend([draft.stamped(&stamp("edge"))]);
    }
    let mut read = |rows| {
        let body = said(author, "my manager called");
        let tags = observation(&[(0, 10)], Moment(1));
        keeper_read(&mut vault, &steps, body, tags, rows).remove(0)
    };
    let link = read(rows.clone());
    assert_eq!(
        (link.binding, link.rung),
        (Binding::Known(manager), Rung::Role)
    );
    rows.0.remove(&RowKey::by_id(TABLE_ENTITY, manager.0));
    assert_eq!(read(rows).binding, Binding::Candidates(vec![]));
}

/// Supply a stored vector with the tag fixture's next entity put. The v1 vector entry is
/// (indexed row, vector, text fingerprint, space); Memory reads it through stored_vector.
fn with_vector(steps: &Steps, verb: Name, vector: [f32; 3]) {
    const VECTORS: Name = Name::new("memory.index.vector.entry");
    let is_turn = verb == tag::PUT_TURN;
    steps.next(verb, move |call| {
        let mut answer = call.answer()?;
        let (entity, label) = if is_turn {
            (decode::<(Id, Id)>(&answer.output).0, "a turn")
        } else {
            (decode::<Id>(&answer.output), "Sam")
        };
        let row = RowKey::by_id(TABLE_ENTITY, entity);
        let mut key = TABLE_ENTITY.as_str().as_bytes().to_vec();
        key.push(0);
        key.extend_from_slice(&row.key);
        let indexed = (row, home(), call.cx.at, level::PUBLIC, Vec::<Id>::new());
        let text = Id::of(Purpose::new("memory.index.text"), &[label.as_bytes()]);
        let entry = (indexed, vector.to_vec(), text, id("space"));
        let draft = Draft::of(RowKey::new(VECTORS, key), VECTORS, home(), &entry);
        answer.batch = answer.batch.put(draft);
        Ok(answer)
    });
}

#[test]
fn resolve_turn_ranks_multi_candidate_matches_via_rank_by_vector() {
    let steps = Steps::default();
    let mut vault = steered(&steps);
    let mut put = |v| {
        with_vector(&steps, tag::PUT_PERSON, v);
        person(&mut vault, "Sam")
    };
    let a = put([1.0, 0.0, 0.0]);
    let b = put([0.0, 1.0, 0.0]);
    let (first, last) = if a < b { (a, b) } else { (b, a) };
    let cases = [
        ([0.0, 1.0, 0.0], [last, first], Rung::Vector),
        ([0.99, 1.0, 0.0], [first, last], Rung::ExactKey), // too close
        ([0.0, 0.2, 1.0], [first, last], Rung::ExactKey),  // below the floor
    ];
    for (mut query, expected, rung) in cases {
        // The better vector always belongs to the second key, whatever ids the vault made.
        if first == b {
            query.swap(0, 1);
        }
        with_vector(&steps, tag::PUT_TURN, query);
        let said = turn(&mut vault, "Sam");
        observe(&mut vault, &said, &[(0, 3)]);
        let check = |link: Link| {
            assert_eq!(link.binding, Binding::Candidates(expected.to_vec()));
            assert_eq!(link.rung, rung, "query {query:?}");
        };
        check(links(&mut vault, &said).remove(0));
        vault.tick_after(1_000);
        let saved = stored_links(&mut vault)
            .into_iter()
            .find(|link| link.mention.turn == said);
        check(saved.expect("the listener also decided this turn"));
    }
}

#[test]
fn a_saved_confirmation_breaks_a_name_tie_until_taken_back() {
    let mut vault = vault();
    let samuel = person(&mut vault, "Samuel");
    let first = turn(&mut vault, "Sam");
    let mention = observe(&mut vault, &first, &[(0, 3)]).remove(0);
    vault.tick_after(1_000);
    confirm(&mut vault, &mention, samuel);
    person(&mut vault, "Sam");
    let second = turn(&mut vault, "Sam called");
    let later = observe(&mut vault, &second, &[(0, 3)]).remove(0);
    vault.tick_after(1_000);
    let link = links(&mut vault, &second).remove(0);
    assert_eq!(
        (link.binding, link.rung),
        (Binding::Known(samuel), Rung::Hint)
    );
    take_back(&mut vault, &mention);
    assert_ne!(need_of(&mut vault, &later), Need::Settled(samuel));
}

fn named(vault: &mut Vault, name: &str) -> MentionAt {
    let said = turn(vault, name);
    let mention = observe(vault, &said, &[(0, name.len() as u32)]).remove(0);
    vault.tick_after(1_000);
    mention
}

fn in_context(vault: &mut Vault, word: &str, label: &str, back: &MentionAt) -> MentionAt {
    let turn = turn(vault, word);
    let end = word.len() as u32;
    let mut observation = observation(&[(0, end)], Moment(0));
    observation.mentions[0].label = label.into();
    observation.context_links.push(ContextLink {
        mention: 0,
        turn: back.turn.clone(),
        message: back.message,
        start: back.start,
        end: back.end,
        confidence: 0.9,
    });
    let at = publish(vault, &turn, observation).remove(0);
    vault.tick_after(1_000);
    at
}

fn stored<'a>(links: &'a [Link], mention: &MentionAt) -> &'a Link {
    links
        .iter()
        .find(|link| &link.mention == mention)
        .expect("the listener stored this mention")
}

#[test]
fn antecedent_hint_tie_break_is_taken_back_across_different_names() {
    let mut vault = vault();
    let sam = person(&mut vault, "Sam");
    person(&mut vault, "Sam");
    let sammy = named(&mut vault, "Sammy");
    confirm(&mut vault, &sammy, sam);
    let tied = in_context(&mut vault, "Sam", "person", &sammy);

    // A different provisional row also names Sam, but this tie has no antecedent.
    let first = named(&mut vault, "Samantha");
    confirm(&mut vault, &first, sam);
    let samantha = person(&mut vault, "Samantha");
    let independent = named(&mut vault, "Samantha");
    let before = stored_links(&mut vault);
    for mention in [&tied, &independent] {
        let link = stored(&before, mention);
        assert_eq!(link.binding, Binding::Known(sam));
        assert_eq!((link.rung, link.state), (Rung::Hint, LinkState::Suggested));
    }

    take_back(&mut vault, &sammy);
    let after = stored_links(&mut vault);
    assert_eq!(stored(&after, &tied).binding, Binding::Candidates(vec![]));
    assert_eq!(stored(&after, &independent).binding, Binding::Known(sam));
    assert!(matches!(need_of(&mut vault, &tied), Need::Asked { .. }));

    confirm(&mut vault, &sammy, samantha);
    let again = stored_links(&mut vault);
    assert_eq!(stored(&again, &tied).binding, Binding::Candidates(vec![]));
    assert!(matches!(need_of(&mut vault, &tied), Need::Asked { .. }));
}

#[test]
fn transitive_context_to_hint_tie_break_is_taken_back_on_unsettle() {
    let mut vault = vault();
    let sam = person(&mut vault, "Sam");
    person(&mut vault, "Sam");
    let sammy = named(&mut vault, "Sammy");
    confirm(&mut vault, &sammy, sam);
    let he = in_context(&mut vault, "he", "pronoun", &sammy);

    // Only a settled earlier turn can break a tie. Confirm the pronoun's existing choice,
    // then restore its context link so the hint depends on Sammy through that link.
    confirm(&mut vault, &he, sam);
    let tied = in_context(&mut vault, "Sam", "person", &he);
    take_back(&mut vault, &he);
    let later = in_context(&mut vault, "he", "pronoun", &tied);
    let before = stored_links(&mut vault);
    for (mention, rung) in [
        (&he, Rung::Context),
        (&tied, Rung::Hint),
        (&later, Rung::Context),
    ] {
        let link = stored(&before, mention);
        assert_eq!(link.binding, Binding::Known(sam));
        assert_eq!((link.rung, link.state), (rung, LinkState::Suggested));
    }

    take_back(&mut vault, &sammy);
    let after = stored_links(&mut vault);
    let row = &stored(&after, &sammy).binding;
    assert!(matches!(row, Binding::Provisional(_)));
    assert_eq!(&stored(&after, &he).binding, row);
    for mention in [&tied, &later] {
        assert_eq!(stored(&after, mention).binding, Binding::Candidates(vec![]));
    }
    for mention in [&he, &tied, &later] {
        assert!(matches!(need_of(&mut vault, mention), Need::Asked { .. }));
    }
}
