use crate::set_up::{compact, entities, home, run, turn_at, vault};
use crate::test_model::bind;
use crate::writer::{CLOUD, LOCAL, NOTE, TEXTS, writers};
use core_gate::types::ReceiptEnd;
use core_pack_api::rows::scope::level;
use pack_context_folding::forms::{PacketArgs, PacketPut};
use pack_context_folding::{kinds, verbs, words};
use pack_model_routing::{forms::FailureClass, verbs::GENERATE_UNKEPT};
use proofs_host::{models::id, refused};

#[test]
fn a_packet_written_from_a_sealed_row_is_refused_and_nothing_is_written() {
    let mut v = vault();
    let public = turn_at(&mut v, "public", home(), level::PUBLIC);
    let sealed = turn_at(&mut v, "sealed", home(), level::SEALED);
    let mut packet = PacketArgs {
        run: run(),
        text: "kept for the next fold".into(),
        read: vec![public, sealed],
        fence_generation: None,
    };
    let denial = refused(v.owner_answer(verbs::PACKET_PUT, &packet, home()));
    assert_eq!(denial.word, words::SPAN_SEALED);
    assert_eq!(entities(&mut v, kinds::PACKET), 0);
    packet.read.pop();
    let _: PacketPut = v.owner(verbs::PACKET_PUT, &packet, home());
    assert_eq!(entities(&mut v, kinds::PACKET), 1);
}

#[test]
fn a_private_fold_call_carries_on_device_bind_and_refuses_cloud_offer_added_while_held() {
    let (mut v, writer) = writers(LOCAL);
    v.always_ask_for_effect(pack_model_routing::effects::WALK_BOUND);
    for (run, offers) in [(run(), vec![CLOUD]), (id("run-2"), vec![CLOUD, LOCAL])] {
        bind(&mut v, home(), "compaction", vec![LOCAL.into()]);
        let turns = TEXTS.map(|s| turn_at(&mut v, s, home(), level::PRIVATE));
        compact(&mut v, run, &turns, Some(NOTE));
        let (waiting, refused) = v.ticks_and_refusals(8);
        let asks = v.open_asks();
        assert!(
            asks.iter()
                .any(|a| a.verb.as_ref() == Some(&GENERATE_UNKEPT)),
            "{asks:?} {waiting:?} {refused:?}"
        );
        assert!(writer.lock().unwrap().requests.is_empty());
        assert_eq!(entities(&mut v, kinds::EPOCH), 0);

        let fallback = offers.contains(&LOCAL);
        bind(
            &mut v,
            home(),
            "compaction",
            offers.into_iter().map(String::from).collect(),
        );
        let mut receipts = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        loop {
            let asks = v.open_asks();
            if asks.is_empty() {
                break;
            }
            assert!(asks.iter().all(|a| seen.insert(a.ask)), "stalled {asks:?}");
            receipts.extend(v.confirm_every_open_ask().0);
        }
        let calls = writer.lock().unwrap();
        if fallback {
            assert_eq!(calls.offers, [LOCAL], "{receipts:?}");
        } else {
            let denied = |r: &core_gate::Receipt| {
                r.verb == GENERATE_UNKEPT
                    && r.end == ReceiptEnd::Refused
                    && r.word == Some(FailureClass::RouteRefused.word())
            };
            assert!(receipts.iter().any(denied), "{receipts:?}");
            assert!(calls.requests.is_empty(), "{receipts:?}");
            assert_eq!(entities(&mut v, kinds::EPOCH), 0);
        }
    }
}
