//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-talk` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;
include!("../../test_form_pairs.rs");

use forms_talk as forms;
use pack_talk::forms::RoomFrom;

#[test]
fn kept_bytes_read_and_write_the_same() {
    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    kept.holds::<Vec<forms::Addressed>, Vec<pack_talk::forms::Addressed>>("Addressed, every case");
    kept.holds::<forms::AnsweredLink, pack_talk::forms::AnsweredLink>("AnsweredLink");
    kept.holds::<forms::AskAgain, pack_talk::forms::AskAgain>("AskAgain");
    kept.holds::<Vec<forms::AskHow>, Vec<pack_talk::forms::AskHow>>("AskHow, every case");
    kept.holds::<Vec<forms::End>, Vec<pack_talk::forms::End>>("End, every case");
    kept.holds::<Vec<forms::ExchangeKind>, Vec<pack_talk::forms::ExchangeKind>>(
        "ExchangeKind, every case",
    );
    kept.holds::<forms::ExchangePart, pack_talk::forms::ExchangePart>("ExchangePart");
    kept.holds::<Vec<forms::ExchangeRole>, Vec<pack_talk::forms::ExchangeRole>>(
        "ExchangeRole, every case",
    );
    kept.holds::<forms::ExchangeRun, pack_talk::forms::ExchangeRun>("ExchangeRun");
    kept.holds::<forms::Message, pack_talk::forms::Message>("Message");
    kept.holds::<forms::MessageHeader, pack_talk::forms::MessageHeader>("MessageHeader");
    kept.holds::<forms::MessageKept, pack_talk::kept_forms::MessageKept>("MessageKept");
    kept.holds::<forms::MessageKept, pack_talk::kept_forms::MessageKept>(
        "MessageKept, with `host_ended`",
    );
    kept.holds::<forms::MessageSeen, pack_talk::forms::MessageSeen>("MessageSeen");
    kept.holds::<forms::OnceFor, pack_talk::forms::OnceFor>("OnceFor");
    kept.holds::<Vec<forms::OnceScope>, Vec<pack_talk::forms::OnceScope>>("OnceScope, every case");
    matching_forms! { kept, forms, pack_talk::forms;
        PartArgs, PostArgs, Posted, QuoteArgs, ReactionSeen, ReactorSeen,
    }
    // As text the publisher's `after` is a `RoomFrom` (below); every other field says the same in both types.
    let published = kept
        .holds_postcard_of_publisher::<forms::ReadRoomArgs, pack_talk::forms::ReadRoomArgs>(
            "ReadRoomArgs",
        );
    let bytes = postcard::to_allocvec(&published).expect("plain data");
    let read: forms::ReadRoomArgs = postcard::from_bytes(&bytes).expect("the line's bytes");
    assert_eq!(
        serde_json::to_value(forms::ReadRoomArgs {
            after: None,
            ..read
        })
        .expect("plain data"),
        serde_json::to_value(pack_talk::forms::ReadRoomArgs {
            after: None,
            ..published
        })
        .expect("plain data"),
        "each field is read as the same field, with the same value"
    );
    matching_forms! { kept, forms, pack_talk::forms;
        ReadSpanArgs, ReadTurnArgs, RelaySource, RoomAfter,
    }
    // The publisher's type is `RoomFrom`: it is this enum in its bytes alone, and as text the value or the id itself.
    let published = kept
        .holds_postcard_of_publisher::<Vec<forms::RoomFromBytes>, Vec<pack_talk::forms::RoomFrom>>(
            "RoomFromBytes, every case",
        );
    let [RoomFrom::Read(after), RoomFrom::Turn(turn)] = published[..] else {
        panic!("a read's value, then a turn's id: {published:?}");
    };
    let bytes = postcard::to_allocvec(&published).expect("plain data");
    assert_eq!(
        postcard::from_bytes::<Vec<forms::RoomFromBytes>>(&bytes).expect("the line's bytes"),
        [
            forms::RoomFromBytes::Read(forms::RoomAfter {
                at: after.at,
                turn: after.turn,
            }),
            forms::RoomFromBytes::Turn(turn),
        ],
        "each case is read as the same case, with the same value"
    );
    kept.holds::<Vec<forms::RoomOrder>, Vec<pack_talk::forms::RoomOrder>>("RoomOrder, every case");
    matching_forms! { kept, forms, pack_talk::forms;
        RoomPage, SpanRead, Turn, TurnHeader,
    }
    kept.holds::<forms::TurnHeader, pack_talk::forms::TurnHeader>(
        "TurnHeader, with `thread`, `answers` and `addressed_to`",
    );
    kept.holds::<forms::TurnKept, pack_talk::kept_forms::TurnKept>("TurnKept");
    kept.holds::<forms::TurnKept, pack_talk::kept_forms::TurnKept>(
        "TurnKept, with `thread_participants`",
    );
    kept.holds::<Vec<forms::TurnMark>, Vec<pack_talk::forms::TurnMark>>("TurnMark, every case");
    kept.holds::<Vec<forms::TurnMark>, Vec<pack_talk::forms::TurnMark>>(
        "TurnMark, with `HostEnded`",
    );
    kept.holds::<forms::TurnPlacing, pack_talk::forms::TurnPlacing>("TurnPlacing");
    kept.holds::<forms::TurnRead, pack_talk::forms::TurnRead>("TurnRead");
    kept.holds::<forms::TurnSeen, pack_talk::forms::TurnSeen>("TurnSeen");
    matching_forms! { kept, forms, pack_talk::forms;
        FacetMention, TurnFacetRow, TurnFacetsArgs, TurnFacetsOut, TurnStampFacetArgs,
    }
    // The parts of a turn that are no message. A note part is given in each of its three states.
    kept.holds::<forms::CommentSeen, pack_talk::turn_files::CommentSeen>("CommentSeen");
    kept.holds::<Vec<forms::FilePartSeen>, Vec<pack_talk::turn_files::FilePartSeen>>(
        "FilePartSeen, every state",
    );
    kept.holds::<forms::TurnNotes, pack_talk::turn_files::TurnNotes>("TurnNotes, every state");
    kept.holds::<forms::ViewSeen, pack_talk::turn_files::ViewSeen>("ViewSeen");
    kept.all_were_read();
}

#[test]
fn turns_kept_before_participants_read_with_none() {
    use core_pack_api::base::fingerprint::Id;
    use core_pack_api::rows::form;

    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    let old = kept.holds_postcard_of_publisher::<forms::TurnKept, forms::TurnKept>("TurnKept");
    assert!(old.thread_participants.is_empty());

    // A plain turn with every optional field absent in the old named-field form.
    #[derive(serde::Serialize)]
    struct PlainTurn {
        room: Id,
        end: forms::End,
    }
    let stored = form::encode(&PlainTurn {
        room: old.room,
        end: forms::End::Complete,
    })
    .unwrap();
    let turn: forms::TurnKept = form::decode(&stored).unwrap();
    assert!(turn.thread_participants.is_empty());
    assert_eq!(form::encode(&turn).unwrap(), stored);
}

/// The published reader goes past the relay's evidence of either kind to the notes behind it, and to the end where none
/// are.
#[test]
fn a_relayed_turn_is_read_with_and_without_its_notes() {
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::Moment;
    use pack_talk::forms::{RelayEvidence, RelayKind, RelayTurnRead};
    use pack_talk::turn_files::TurnFiles;

    let mut kept = kept_bytes::Kept::of(include_str!("../kept_bytes.tsv"));
    let seen =
        kept.holds_postcard_of_publisher::<forms::TurnSeen, pack_talk::forms::TurnSeen>("TurnSeen");
    let id = |name: &str| Id::of(Purpose::new("forms.talk.test"), &[name.as_bytes()]);
    let note = forms::NotePartSeen {
        part: id("part"),
        order: 0,
        slot: 0,
        state: forms::NotePartState::Withheld,
    };
    for kind in [RelayKind::Words, RelayKind::Press] {
        let press = kind == RelayKind::Press;
        for notes in [vec![], vec![note.clone()]] {
            let parts = postcard::from_bytes(&postcard::to_allocvec(&notes).unwrap()).unwrap();
            let files = TurnFiles {
                turn: seen.turn,
                parts: vec![],
                views: vec![],
                comments: vec![],
                notes: parts,
            };
            let published = RelayTurnRead {
                turn: Some(seen.clone()),
                relay: Some(RelayEvidence {
                    kind: kind.clone(),
                    actor: id("actor"),
                    owner: id("owner"),
                    binding: id("binding"),
                    grant: id("grant"),
                    call: id("call"),
                    source: pack_talk::forms::RelaySource {
                        route: "phone".into(),
                        id: "42".into(),
                        at: Moment(7),
                    },
                    ask: press.then(|| id("ask")),
                    option: press.then(|| "yes".into()),
                }),
                turn_files: if notes.is_empty() {
                    vec![]
                } else {
                    vec![files]
                },
            };
            let bytes = postcard::to_allocvec(&published).unwrap();
            let text = serde_json::to_string(&published).unwrap();
            let read: forms::TurnReadWithNotes = postcard::from_bytes(&bytes).unwrap();
            assert_eq!(read, serde_json::from_str(&text).unwrap());
            assert_eq!(
                read.read.turn.as_ref().map(|turn| turn.turn),
                Some(seen.turn)
            );
            let given = read.turn_notes.into_iter().flat_map(|turn| turn.parts);
            assert_eq!(given.collect::<Vec<_>>(), notes, "{kind:?}");
        }
    }
}
