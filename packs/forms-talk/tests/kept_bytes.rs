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
    kept.holds::<forms::Message, pack_talk::forms::Message>("Message");
    kept.holds::<forms::MessageKept, pack_talk::kept_forms::MessageKept>("MessageKept");
    kept.holds::<forms::OnceFor, pack_talk::forms::OnceFor>("OnceFor");
    kept.holds::<Vec<forms::OnceScope>, Vec<pack_talk::forms::OnceScope>>("OnceScope, every case");
    kept.holds::<forms::PartArgs, pack_talk::forms::PartArgs>("PartArgs");
    kept.holds::<forms::PostArgs, pack_talk::forms::PostArgs>("PostArgs");
    kept.holds::<forms::QuoteArgs, pack_talk::forms::QuoteArgs>("QuoteArgs");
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
    kept.holds::<forms::Turn, pack_talk::forms::Turn>("Turn");
    kept.holds::<forms::TurnKept, pack_talk::kept_forms::TurnKept>("TurnKept");
    kept.holds::<Vec<forms::TurnMark>, Vec<pack_talk::forms::TurnMark>>("TurnMark, every case");
    kept.holds::<forms::TurnPlacing, pack_talk::forms::TurnPlacing>("TurnPlacing");
    kept.all_were_read();
}
