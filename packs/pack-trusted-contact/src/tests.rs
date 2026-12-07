//! The pack's pure parts: the declaration and its pin, the fixed words (FIX 4435) and the send's rules as values
//! (FIX 11660). UNIT ONLY: none of these is a sentence of the gate; the relation is proved through the base host
//! (`tests/trusted_contact/gate.rs`).

use crate::send_rules::{DeliveryState, NoticeState, notice_state_of, retry_at};
use crate::*;
use core_pack_api::rows::scope::Moment;
use proptest::prelude::*;

/// The pin of the declaration as this run left it, kept as bytes beside the tests: a change of the declaration
/// changes it, and the fixture is then written again on purpose.
const PIN_FIXTURE: &str = include_str!("../tests/fixtures/declaration-pin.hex");

#[test]
fn the_declaration_validates_and_its_pin_is_the_fixtures() {
    core_pack::validate(&declaration()).expect("the declaration validates");
    let pin: String = postcard::to_allocvec(&declaration().pin()).expect("plain data").iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(pin, PIN_FIXTURE.trim(), "the declaration changed: write the fixture again on purpose");
}

/// No verb of the pack names another as its undo: ending withdraws an agreement, and a fresh naming is a new one
/// that needs a new acceptance (the Gate would call a `ByVerb` verb undoable).
#[test]
fn no_verb_of_the_pack_is_declared_undone_by_another() {
    for verb in declaration().verbs {
        assert!(!matches!(verb.access, core_pack_api::Access::Write { undo: core_pack_api::Undo::ByVerb { .. }, .. }), "{} names an undo", verb.name);
    }
}

/// The two lines as the old sink sent them (old `crates/oneiron/src/outbound/served_sink/content.rs`, lines 16 to
/// 34), compared with literal bytes and not with the files the code reads.
const ENGLISH: &str = "Having a hard night, please check in.";
const JAPANESE: &str = "つらい夜を過ごしています。様子を見に連絡してください。";

proptest! {
    /// Old FIX 4435: one line per language by the primary subtag, case apart, after `-` or `_`; English for any other.
    #[test]
    fn the_fixed_words_are_picked_by_the_primary_subtag(region in "[A-Za-z]{0,8}", sep in "[-_]", other in "[a-z]{2,3}") {
        prop_assert_eq!(fixed_words::line_for(Some(&format!("jA{sep}{region}"))), JAPANESE);
        if other != "ja" {
            prop_assert_eq!(fixed_words::line_for(Some(&other)), ENGLISH);
        }
        prop_assert_eq!(fixed_words::line_for(None), ENGLISH);
    }
}

#[test]
fn sent_is_only_a_delivered_outcome_and_only_a_failure_is_tried_again() {
    use DeliveryState::*;
    for state in [Sending, Delivered, Failed, Unknown, Cancelled, Held, Suppressed] {
        assert_eq!(notice_state_of(state) == NoticeState::Sent, state == Delivered, "{state:?}");
        assert_eq!(notice_state_of(state) == NoticeState::NotDelivered, state == Failed, "{state:?}");
    }
    assert_eq!((notice_state_of(Suppressed), notice_state_of(Cancelled), notice_state_of(Unknown)), (NoticeState::Withdrawn, NoticeState::Withdrawn, NoticeState::Uncertain));
}

/// MED send_rules.rs:14: the copy reads the PUBLISHED bytes of `channels.delivery`'s state (shared names of
/// `channels`, variants 0 to 6) as the same variant, and writes each back to the same byte.
#[test]
fn the_delivery_state_reads_the_published_bytes_of_each_variant() {
    use DeliveryState::*;
    for (byte, state) in [Sending, Delivered, Failed, Unknown, Cancelled, Held, Suppressed].into_iter().enumerate() {
        assert_eq!(postcard::from_bytes::<DeliveryState>(&[byte as u8]).expect("a published variant"), state);
        assert_eq!(postcard::to_allocvec(&state).expect("plain data"), vec![byte as u8]);
    }
    assert!(postcard::from_bytes::<DeliveryState>(&[7]).is_err(), "no eighth variant");
}

proptest! {
    /// Old FIX 11660: a retry waits for the later of the floor (60 seconds) and the channel's own edge.
    #[test]
    fn a_retry_waits_for_the_later_of_the_floor_and_the_channels_edge(at in 0u64..1 << 40, edge in proptest::option::of(0u64..1 << 41)) {
        let due = retry_at(Moment(at), edge.map(Moment)).0;
        prop_assert!(due >= at + send_rules::RETRY_AFTER_SECONDS * 1_000);
        prop_assert!(edge.is_none_or(|edge| due >= edge));
        prop_assert!(due == at + 60_000 || Some(due) == edge);
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 bad799900728a51ec25b6c0849918abd6497948c784638da70a5c32aec7390a9");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
