//! A row written from a source AND from a row made of that source, after the source's band was lowered (the second
//! reading of the fourth Memory run of the fan-out): the two readings of the source differ only in their band, so
//! they are one state of it, and the row is read at the higher band instead of staying closed at every write.

use super::body_moves::{Vault, page, whole};
use super::unknown_reading::{card, card_shown_to, note, put, put_card, reader};
use core_memory::*;
use core_rows::scope::{Moment, level};

/// The promise "a closed derived row opens again at its own key when written from one known state": the note's
/// band is lowered where it sits, its summary is written again (and keeps the higher band as its floor), and a card
/// written from both reads the note as it stands now, at the higher band; the reader the higher band refused stays out.
#[test]
fn a_card_from_a_note_whose_band_was_lowered_and_from_its_summary_written_again_is_read_at_the_higher_band() {
    let mut v = Vault::new();
    let n = put(&mut v, 10, note(level::RESTRICTED, whole()));
    let d = put(&mut v, 15, page("act-2/summary", None, vec![n.clone()]));
    assert_eq!(put(&mut v, 30, note(level::SENSITIVE, whole())), n, "the note's band is lowered where it sits");
    assert_eq!(put(&mut v, 35, page("act-2/summary", None, vec![n.clone()])), d, "the summary is written again from the note as it stands");
    let c = card(b"card-of-the-note-and-its-summary");
    for at in [40, 50] {
        put_card(&mut v, at, &c, &[n.clone(), d.clone()]);
        assert_eq!(lineage_of(&v.view(), &c).expect("the lineage").sources[&n], SourceMark::Seen { place: whole(), written: Moment(30), level: level::RESTRICTED }, "the note as it stands, at the higher band (write at {at})");
        assert!(card_shown_to(&v, &c, &reader(level::RESTRICTED)), "the card written at {at} is read");
        assert!(!card_shown_to(&v, &c, &reader(level::SENSITIVE)), "and not by the reader the higher band refused");
    }
}
