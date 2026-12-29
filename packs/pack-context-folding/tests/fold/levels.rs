//! The level of what a fold writes (the owner's rule of 6 Dec 2026): a fold's text is derived text and carries the
//! HIGHEST level of the span it folds; a SEALED row is folded by no one; and until the one leave judge lands, no
//! span above PUBLIC is handed to the writer (fail closed, need G109).

use crate::set_up::{home, run};
use core_pack_api::rows::store::RowKey;
use pack_context_folding::forms::{PacketArgs, PacketPut};
use pack_context_folding::{verbs};
use proofs_host::{Vault};

fn packet(vault: &mut Vault, read: Vec<RowKey>) -> PacketPut {
    vault.owner(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold: the bed plan".into(), read }, home())
}

/// How many packet rows stand stored; the vault is opened again after.
fn packets(vault: &mut Vault) -> usize {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.iter().filter(|(key, row)| key.table == core_pack_api::rows::memory::TABLE_ENTITY && row.kind == pack_context_folding::kinds::PACKET).count()
}

// Loss guarded: derived text is written from a sealed row.
#[test]
fn a_packet_written_from_a_sealed_row_is_refused_and_nothing_is_written() {
    use crate::set_up::{turn, turn_at};
    use core_pack_api::rows::scope::level;
    let mut vault = crate::set_up::vault();
    let read = vec![turn(&mut vault, "a public turn", home()), turn_at(&mut vault, "a sealed turn", home(), level::SEALED)];
    let sealed = proofs_host::refused(vault.owner_answer(verbs::PACKET_PUT, &PacketArgs { run: run(), text: "kept for the next fold".into(), read }, home()));
    assert_eq!(sealed.word, pack_context_folding::words::SPAN_SEALED, "{sealed}");
    assert_eq!(packets(&mut vault), 0, "no packet stands");
    let public = turn(&mut vault, "a public turn", home());
    let _ = packet(&mut vault, vec![public]);
    assert_eq!(packets(&mut vault), 1, "a packet from a public row lands");
}


/// G109 defense in depth: a private fold carries `Bind::OnDevice` on its `model.generate.unkept` call, so even if the
/// call is held for Owner approval and a cloud offer is bound to `compaction` while held (without
/// `model.roles.local_only`), approving the held call refuses the cloud offer and sends zero private words off-machine.
#[test]
fn a_private_fold_call_carries_on_device_bind_and_refuses_cloud_offer_added_while_held() {
    use crate::set_up::turn_at;
    use crate::writer::{NOTE, Replies, TEXTS, epochs, vault_with_home_and_cloud_writers};
    use core_gate::types::ReceiptEnd;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::scope::level;
    use pack_context_folding::forms::{CompactArgs, CompactAsked};
    use pack_model_routing::forms::{FailureClass, RowsChanged, Season};
    use std::collections::BTreeMap;

    let (mut vault, local_heard, cloud_heard) =
        vault_with_home_and_cloud_writers(Replies::Summary);
    let place = home();
    let bind_compaction = |vault: &mut Vault, offers: &[&str]| {
        let season = Season {
            name: "latest".into(),
            roles: BTreeMap::from([(
                "compaction".to_string(),
                offers.iter().map(|s| (*s).to_string()).collect(),
            )]),
            replaced: None,
        };
        let _: RowsChanged = vault.owner(pack_model_routing::verbs::SEASON_PUT, &season, place);
    };

    // Case 1: while the private fold's `model.generate.unkept` call is held, `compaction` is switched to the cloud
    // offer alone (no `model.roles.local_only`). Approval must end `RouteRefused` and send zero words to cloud.
    let turns: Vec<RowKey> = TEXTS
        .iter()
        .map(|text| turn_at(&mut vault, text, place, level::PRIVATE))
        .collect();
    let _: CompactAsked = vault.owner(
        verbs::COMPACT,
        &CompactArgs {
            run: run(),
            turns: turns.clone(),
            note: Some(NOTE.into()),
        },
        place,
    );
    let _ = vault.ticks_and_refusals(8);
    let asks = vault.open_asks();
    assert!(
        asks.iter()
            .any(|ask| ask.verb.as_ref() == Some(&pack_model_routing::verbs::GENERATE_UNKEPT)),
        "private fold model.generate.unkept call must be held for Owner approval: {asks:?}"
    );
    assert!(local_heard.lock().unwrap().is_empty());
    assert!(cloud_heard.lock().unwrap().is_empty());
    assert_eq!(epochs(&mut vault), 0);

    bind_compaction(&mut vault, &["offer-cloud"]);
    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (r, _) = vault.confirm_every_open_ask();
        receipts.extend(r);
    }
    let route_refused = receipts.iter().any(|receipt| {
        receipt.verb == pack_model_routing::verbs::GENERATE_UNKEPT
            && receipt.end == ReceiptEnd::Refused
            && receipt.word == Some(FailureClass::RouteRefused.word())
    });
    assert!(
        route_refused,
        "approved held private fold call must refuse cloud offer with RouteRefused: {receipts:?}"
    );
    assert!(
        cloud_heard.lock().unwrap().is_empty(),
        "zero private words may leave to the cloud writer"
    );
    assert_eq!(epochs(&mut vault), 0);

    // Case 2: while a second private fold call is held, the cloud offer is added FIRST ahead of the local offer.
    // Approval must pass over the cloud offer (`RouteRefused`), send zero words to cloud, and run only on-device.
    bind_compaction(&mut vault, &["offer-local"]);
    let run2 = Id::of(Purpose::new("fold.levels_on_device_test"), &[b"run-2"]);
    let turns2: Vec<RowKey> = TEXTS
        .iter()
        .map(|text| turn_at(&mut vault, text, place, level::PRIVATE))
        .collect();
    let _: CompactAsked = vault.owner(
        verbs::COMPACT,
        &CompactArgs {
            run: run2,
            turns: turns2,
            note: Some(NOTE.into()),
        },
        place,
    );
    let _ = vault.ticks_and_refusals(8);
    let asks = vault.open_asks();
    assert!(
        asks.iter()
            .any(|ask| ask.verb.as_ref() == Some(&pack_model_routing::verbs::GENERATE_UNKEPT)),
        "second private fold model.generate.unkept call must be held for Owner approval: {asks:?}"
    );
    bind_compaction(&mut vault, &["offer-cloud", "offer-local"]);
    let mut receipts = Vec::new();
    while !vault.open_asks().is_empty() {
        let (r, _) = vault.confirm_every_open_ask();
        receipts.extend(r);
    }
    assert!(
        cloud_heard.lock().unwrap().is_empty(),
        "cloud writer added first while held must still receive zero private words"
    );
    assert_eq!(
        local_heard.lock().unwrap().len(),
        1,
        "held private fold call should bypass cloud and run on-device only: {receipts:?}"
    );
}
