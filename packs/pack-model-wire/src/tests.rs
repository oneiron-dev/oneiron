//! The declarations and the pure parts, on their own.

use crate::forms::{CallKind, DETAIL_MAX_BYTES, Failure, FailureClass, RESETS_MAX, SpentKind};
use crate::{Wire, bounded, call_kinds, codecs, declaration, declarations, requests};
use core_pack_api::decls::secret::RequestClass;
use proptest::prelude::*;

#[test]
fn every_wire_declares_a_pinned_pack_whose_names_sit_under_its_own() {
    assert_eq!(declarations().len(), Wire::ALL.len());
    for d in declarations() {
        let wire = Wire::of_pack(&d.name).expect("a wire's pack");
        assert_eq!(d.pin(), declaration(wire).pin(), "the pin of {} is stable", d.name);
        for verb in &d.verbs {
            assert!(verb.name.is_under(&d.name), "{} sits under {}", verb.name, d.name);
        }
        for key in &d.keys {
            assert!(key.name.is_under(&d.name), "{} sits under {}", key.name, d.name);
        }
    }
}

#[test]
fn a_wire_offers_an_operation_for_each_class_of_its_requests_and_no_other() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        let table = requests(wire);
        let operations: Vec<String> = d.ports_offered.iter().flat_map(|port| port.operations.iter().map(|op| op.name.as_str().to_string())).collect();
        for (class, last) in [(RequestClass::Read, "read"), (RequestClass::Send, "send"), (RequestClass::Destructive, "delete")] {
            let has = table.shapes.iter().any(|shape| shape.class == class);
            assert_eq!(operations.contains(&format!("{}.provider.{last}", wire.pack().as_str())), has, "{wire:?} {last}");
        }
        assert!(table.shapes.iter().all(|shape| shape.class != RequestClass::Pay), "no row is class pay");
    }
}

#[test]
fn the_hosted_speech_wire_alone_fills_the_cloner_and_its_delete_reaches_only_a_destructive_row() {
    for wire in Wire::ALL {
        let d = declaration(wire);
        assert_eq!(d.ports_filled.iter().any(|port| port.as_str() == "agentvoice.cloner"), wire == Wire::SpeechHosted);
    }
    let table = requests(Wire::SpeechHosted);
    assert!(table.shapes.iter().filter(|shape| shape.method == "DELETE").all(|shape| shape.class == RequestClass::Destructive));
}

#[test]
fn every_kind_a_wire_carries_has_a_codec_and_every_codec_name_is_one_wires() {
    let mut seen = std::collections::BTreeSet::new();
    for wire in Wire::ALL {
        assert!(!call_kinds(wire).is_empty() && !codecs(wire).is_empty());
        for codec in codecs(wire) {
            assert!(seen.insert(*codec), "{codec} is named by one wire only");
        }
    }
    assert!(call_kinds(Wire::Chat).contains(&CallKind::Generate));
}

/// The order of the closed list is the names file's: postcard numbers the variants from 0 in that order.
#[test]
fn the_failure_classes_encode_in_the_order_of_the_names_file() {
    let order = FailureClass::ALL_FOR_TESTS;
    for (number, class) in order.into_iter().enumerate() {
        assert_eq!(postcard::to_allocvec(&class).expect("plain data"), vec![number as u8]);
    }
}

proptest! {
    /// A failure as the port carries it: a detail of at most 200 bytes that is a prefix of the provider's, cut at a
    /// character's edge; at most 8 reset moments, the earliest, in order; a spent kind only on a spent quota.
    #[test]
    fn a_failure_is_bounded_as_the_port_carries_it(detail in "\\PC{0,300}", resets in proptest::collection::vec(any::<u64>(), 0..20), class in 0usize..14) {
        let class = crate::forms::FailureClass::ALL_FOR_TESTS[class];
        let failure = bounded(Failure { class, retry_after_secs: None, resets_at: resets.clone(), spent: Some(SpentKind::Window), detail: detail.clone() });
        prop_assert!(failure.detail.len() <= DETAIL_MAX_BYTES);
        prop_assert!(detail.starts_with(&failure.detail));
        prop_assert!(detail.len() <= DETAIL_MAX_BYTES || failure.detail.len() + 4 > DETAIL_MAX_BYTES);
        prop_assert!(failure.resets_at.len() <= RESETS_MAX);
        prop_assert!(failure.resets_at.windows(2).all(|pair| pair[0] < pair[1]));
        let mut earliest = resets;
        earliest.sort_unstable();
        earliest.dedup();
        earliest.truncate(RESETS_MAX);
        prop_assert_eq!(&failure.resets_at, &earliest);
        prop_assert_eq!(failure.spent.is_some(), class == FailureClass::QuotaSpent);
    }
}
