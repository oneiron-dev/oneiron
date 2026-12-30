//! The bytes of every form of this crate, kept in `kept_bytes.tsv`: each line is read as the crate's type and as the
//! type of the same name that `pack-talk` publishes, and written again to the same bytes.

#[path = "../../kept_bytes.rs"]
mod kept_bytes;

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
    kept.holds::<forms::PartArgs, pack_talk::forms::PartArgs>("PartArgs");
    kept.holds::<forms::PostArgs, pack_talk::forms::PostArgs>("PostArgs");
    kept.holds::<forms::Posted, pack_talk::forms::Posted>("Posted");
    kept.holds::<forms::QuoteArgs, pack_talk::forms::QuoteArgs>("QuoteArgs");
    kept.holds::<forms::ReactionSeen, pack_talk::forms::ReactionSeen>("ReactionSeen");
    kept.holds::<forms::ReactorSeen, pack_talk::forms::ReactorSeen>("ReactorSeen");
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
    kept.holds::<forms::ReadSpanArgs, pack_talk::forms::ReadSpanArgs>("ReadSpanArgs");
    kept.holds::<forms::ReadTurnArgs, pack_talk::forms::ReadTurnArgs>("ReadTurnArgs");
    kept.holds::<forms::RelaySource, pack_talk::forms::RelaySource>("RelaySource");
    kept.holds::<forms::RoomAfter, pack_talk::forms::RoomAfter>("RoomAfter");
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
    kept.holds::<forms::RoomPage, pack_talk::forms::RoomPage>("RoomPage");
    kept.holds::<forms::SpanRead, pack_talk::forms::SpanRead>("SpanRead");
    kept.holds::<forms::Turn, pack_talk::forms::Turn>("Turn");
    kept.holds::<forms::TurnHeader, pack_talk::forms::TurnHeader>("TurnHeader");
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
