use super::conversation::{self, Turn};
use super::gate::{home, owed_rows, page, pin, span};
use super::model::{self, Route, WORDS, candidates};
use super::stand_ins;
use super::test_notes::{self, NOTE, PRIVATE, notes, put};
use core_gate::ReceiptEnd;
use core_pack_api::rows::conversation::TurnBody;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use pack_claim_extraction::forms::{
    Candidate, OwedState, SettleAsked, Settled, SourceAt, SpansChanged, SpansNamed, Unread,
    UnreadWhy,
};
use pack_claim_extraction::{kinds, theirs, verbs};
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, TurnPlacing};
use proofs_host::{Build, Vault};

type Fields = &'static [(&'static str, &'static str)];
const OBS: Fields = &[("kind", "observation")];
const EXCLUDED: [Fields; 4] = [
    &[("kind", "observation"), ("level", "writer_only")],
    &[("kind", "observation"), ("extraction", "disabled")],
    &[("kind", "observation"), ("extraction", "private_only")],
    &[("kind", "diary")],
];
pub(super) const REPLY: &str = concat!(
    r#"{"candidates":[{"subject":"new:P1","predicate":"fact.moved","#,
    r#""value":"the heron survey","confidence":0.8,"#,
    r#""evidence_refs":[{"source":"S1","quote":"Ingrid moved the heron survey"}],"#,
    r#""prospective_queries":["when is the heron survey"]}],"#,
    r#""persons":[{"id":"new:P1","name":"Ingrid","evidence_turn_refs":["S1"]}]}"#,
);

fn open(build: Build) -> Vault {
    model::open(
        build,
        &[Route::Local],
        REPLY,
        pack_model_routing::body(),
        pack_claim_extraction::body(),
    )
}

fn edit(v: &mut Vault, key: RowKey, remove: usize, text: &str) -> SourceAt {
    test_notes::edit(v, home(), &key, remove, text);
    pin(v, key)
}

pub(super) fn observation(v: &mut Vault, origin: u64, label: &str) -> SourceAt {
    let key = put(v, home(), NOTE, origin, label, OBS);
    edit(v, key, 0, WORDS)
}

fn only_owed(v: &mut Vault) -> SourceAt {
    v.ticks(4);
    let page = page(v, home());
    assert_eq!(page.spans.len(), 1, "{page:?}");
    let row = page.spans.into_iter().next().unwrap();
    assert_eq!(row.state, OwedState::Owed);
    row.source
}

fn done(v: &mut Vault, source: SourceAt) {
    let named = SpansNamed {
        spans: vec![source.clone()],
    };
    let marked: SpansChanged = v.owner(verbs::OWED_DONE, &named, home());
    assert_eq!(marked.changed, 1);
    let page = page(v, home());
    assert_eq!(page.spans[0].source, source);
    assert_eq!(page.spans[0].state, OwedState::Read);
}

#[test]
fn real_entity_note_document_is_owed_and_extracted() {
    let mut v = open(notes());
    let eligible = observation(&mut v, 1, "Marsh Log");
    let key = put(&mut v, home(), PRIVATE, 2, "Private", OBS);
    let mut sources = vec![eligible.clone(), edit(&mut v, key, 0, WORDS)];
    for (n, fields) in EXCLUDED.into_iter().enumerate() {
        let key = put(
            &mut v,
            home(),
            NOTE,
            3 + n as u64,
            &format!("excluded {n}"),
            fields,
        );
        sources.push(edit(&mut v, key, 0, WORDS));
    }
    assert_eq!(only_owed(&mut v), eligible);
    let found = candidates(&mut v, sources.clone());
    let [candidate] = found.candidates.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(candidate.source, eligible);
    assert_eq!(candidate.text_row, eligible.key);
    assert_eq!(candidate.predicate, "fact.moved");
    assert_eq!(candidate.value, "the heron survey");
    let expected = sources.into_iter().skip(1).map(|source| Unread {
        source,
        why: UnreadWhy::NotEligible,
    });
    assert_eq!(found.unread, expected.collect::<Vec<_>>());
    done(&mut v, eligible);
}

#[test]
fn extract_hold_owed_note_policy_transition_deletes_stale_owed_row() {
    let mut v = open(notes());
    let initial = observation(&mut v, 1, "Transition");
    assert_eq!(only_owed(&mut v), initial);
    let update = |v: &mut Vault, fields: Fields| {
        let key = put(v, home(), NOTE, 1, "Transition", fields);
        assert_eq!(key, initial.key);
        pin(v, key)
    };
    for fields in EXCLUDED {
        let excluded = update(&mut v, fields);
        v.ticks(4);
        assert!(page(&mut v, home()).spans.is_empty());
        assert_eq!(owed_rows(&mut v), 0, "{fields:?}");
        let found = candidates(&mut v, vec![excluded.clone()]);
        assert!(found.candidates.is_empty());
        assert_eq!(
            found.unread,
            [Unread {
                source: excluded.clone(),
                why: UnreadWhy::NotEligible
            }]
        );
        let enabled = if fields == [("kind", "diary")] {
            update(&mut v, &[("kind", "diary"), ("extraction", "enabled")])
        } else {
            update(&mut v, OBS)
        };
        assert_ne!(enabled.version, excluded.version);
        assert_eq!(only_owed(&mut v), enabled);
    }
}

#[test]
fn live_room_turn_messages_heard_by_sweep_produce_owed_row() {
    let talk = Build::default().with_pack(pack_talk::declaration(), pack_talk::body());
    let mut v = open(talk);
    let room = v.make_room(home(), &[]);
    let args = PostArgs {
        placing: TurnPlacing {
            room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: WORDS.into(),
            quote: None,
        }],
        end: End::Complete,
        level: Some(level::PRIVATE),
    };
    let posted: Posted = v.owner_at(pack_talk::verbs::TURN_POST, &args, home());
    assert_eq!(posted.messages.len(), 1);
    let turn = pack_talk::kept_forms::turn_row_key(room, posted.turn);
    let message = pack_talk::kept_forms::message_row_key(room, posted.turn, posted.messages[0]);
    let source = only_owed(&mut v);
    assert_eq!(source.key, turn);
    let rows = v.rows_and_reopen();
    let (_, header) = rows.iter().find(|(k, _)| k == &turn).unwrap();
    assert!(header.read_in_form::<TurnBody>().unwrap().text.is_empty());
    let tie = RowKey::new(kinds::TURN_OF, message.key.clone());
    assert!(rows.iter().any(|(k, _)| k == &tie));
    let found = candidates(&mut v, vec![source.clone()]);
    let [candidate] = found.candidates.as_slice() else {
        panic!("{found:?}")
    };
    assert_eq!(candidate.source, source);
    assert_eq!(candidate.text_row, message);
    assert_eq!(candidate.predicate, "fact.moved");
    done(&mut v, source);
}

fn read(v: &mut Vault, source: &SourceAt) -> Candidate {
    let found = candidates(v, vec![source.clone()]);
    assert_eq!(found.candidates.len(), 1, "{found:?}");
    found.candidates.into_iter().next().unwrap()
}

fn settle(v: &mut Vault, candidate: Candidate) {
    let args = SettleAsked {
        candidates: vec![candidate],
    };
    let _: Settled = v.owner(theirs::CONSOLIDATE_SETTLE, &args, home());
}

fn settle_work(v: &mut Vault) -> Vec<ReceiptEnd> {
    let (receipts, refusals) = v.ticks_and_refusals(8);
    assert!(refusals.is_empty(), "{refusals:?}");
    receipts
        .into_iter()
        .filter(|r| r.verb == verbs::SETTLE_READ_WORK)
        .map(|r| r.end)
        .collect()
}

#[test]
fn extract_hold_settle_read_pins_owed_span_and_refuses_later_message_or_edit() {
    let (keeper, body) = conversation::keeper();
    let mut v = open(notes().with_pack(keeper, body));
    v.never_ask_for_reversible_work();
    stand_ins::install_supporter(&mut v);

    for (origin, label) in [(1, "unchanged"), (2, "edited")] {
        let before = observation(&mut v, origin, label);
        v.ticks(4);
        assert_eq!(span(&mut v, &before.key).state, OwedState::Owed);
        let candidate = read(&mut v, &before);
        settle(&mut v, candidate);
        let mut after = before.clone();
        if label == "edited" {
            let key = put(
                &mut v,
                home(),
                NOTE,
                origin,
                label,
                &[("kind", "observation"), ("rev", "2")],
            );
            assert_eq!(key, before.key);
            after = edit(
                &mut v,
                key,
                WORDS.len(),
                "Ingrid moved the heron survey to Wednesday because the rain held.",
            );
            assert_ne!(after.version, before.version);
        }
        assert!(settle_work(&mut v).contains(&ReceiptEnd::Applied));
        let saved = span(&mut v, &after.key);
        assert_eq!(saved.source, after);
        assert_eq!(
            saved.state,
            if label == "edited" {
                OwedState::Owed
            } else {
                OwedState::Read
            }
        );
    }

    for change in ["before settlement", "after settlement", "unchanged"] {
        let draft = Turn {
            message: Some(WORDS.into()),
            level: level::PUBLIC,
            ..Turn::new(change, "")
        };
        let id = draft.id;
        let posted = draft.post(&mut v, None, home());
        v.ticks(4);
        let before = span(&mut v, &posted.turn);
        assert_eq!(before.state, OwedState::Owed);
        let candidate = read(&mut v, &before.source);
        let message = pin(&mut v, posted.message.unwrap());
        assert_eq!(candidate.evidence[0].text, message);
        let append = |v: &mut Vault| {
            conversation::append(
                v,
                home(),
                id,
                level::PUBLIC,
                1,
                "Sven reported a fresh measurement.",
            );
        };
        if change == "before settlement" {
            append(&mut v);
            v.ticks(4);
            let updated = span(&mut v, &posted.turn);
            assert_ne!(updated.row, before.row);
            assert_eq!(updated.state, OwedState::Owed);
        }
        settle(&mut v, candidate);
        if change == "after settlement" {
            append(&mut v);
        }
        let work = settle_work(&mut v);
        let saved = span(&mut v, &posted.turn);
        if change == "before settlement" {
            assert!(work.is_empty(), "{work:?}");
        } else {
            assert!(work.contains(&ReceiptEnd::Applied), "{work:?}");
        }
        if change == "unchanged" {
            assert_eq!(saved.state, OwedState::Read);
        } else {
            assert_ne!(saved.row, before.row);
            assert_eq!(saved.state, OwedState::Owed);
        }
    }
}
