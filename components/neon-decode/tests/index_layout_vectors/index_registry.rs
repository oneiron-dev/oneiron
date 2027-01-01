// SPDX-License-Identifier: Apache-2.0
//! Public leases let us hold a round open without relying on inference timings.
use super::*;
use neon_decode::{
    device::Refusal,
    index::FileKind::{Segment, Tail, Text},
    index_wire::{parse_digest, parse_hex16, parse_scopes, DetachDrain, IndexRegistry, IndexSettings},
};
use std::{sync::mpsc, time::Duration};

#[test]
fn canonical_file_order_and_kind_numbers() {
    assert_eq!([Segment as u8, Text as u8, Tail as u8], [1, 2, 3]);
    let entry = |scope, base, kind, bytes, fill| FileEntry {
        scope,
        base,
        kind,
        bytes,
        sha256: [fill; 32],
        carry_fd: true,
    };
    let mut files = [
        entry(20, 0, Tail, 32831, 0x33),
        entry(10, 0x4000, Segment, 63168, 0x11),
        entry(10, 0x4000, Text, 32768, 0x22),
        entry(10, 0, Segment, 50560, 0x44),
    ];
    // Python hashlib over the independently assembled 260-byte input.
    let expected = "6291d96dcd05941ffb0810427d1086acd6665acf94cd31db9f0e8d1e3072c8ed";
    let wire: Vec<_> = files
        .iter()
        .map(|file| {
            let kind = match file.kind {
                Segment => "segment",
                Text => "text",
                Tail => "tail",
            };
            json!({"scope":hex16_word(file.scope), "base":hex16_word(file.base), "bytes":file.bytes,
               "kind":kind, "sha256":digest_word(&file.sha256)})
        })
        .collect();
    assert_eq!(digest_of(&wire), expected);
    for _ in 0..4 {
        assert_eq!(digest_word(&index_digest(&files)), expected);
        files.reverse();
        assert_eq!(digest_word(&index_digest(&files)), expected);
        files.reverse();
        files.rotate_left(1);
    }
}

fn refused<T>(result: Result<T, Refusal>, code: &str) {
    let refusal = result.err().expect("expected refusal");
    assert_eq!(refusal.body["code"], code, "{}", refusal.body);
}

#[test]
fn binding_scopes_and_digest_spelling() {
    let ten = "000000000000000a";
    assert_eq!(hex16_word(10), ten);
    assert_eq!(parse_hex16(&json!(ten)), Some(10));
    assert_eq!(parse_hex16(&json!("ffffffffffffffff")), Some(u64::MAX));
    for bad in [
        json!(ten.to_uppercase()),
        json!(&ten[1..]),
        json!("0x0000000000000a"),
        json!(10),
        json!("000000000000000a0"),
        json!(" 00000000000000a"),
        json!(null),
    ] {
        assert_eq!(parse_hex16(&bad), None, "{bad}");
    }
    assert_eq!(digest_word(&parse_digest(EMPTY_DIGEST).unwrap()), EMPTY_DIGEST);
    for bad in [EMPTY_DIGEST.to_uppercase(), EMPTY_DIGEST[1..].to_owned(), format!("sha256:{EMPTY_DIGEST}")] {
        assert!(parse_digest(&bad).is_none(), "{bad}");
    }
    assert_eq!(parse_scopes(Some(&json!([ten, "0000000000000014"]))).unwrap(), [10, 20]);
    refused(parse_scopes(None), "invalid_request");
    refused(parse_scopes(Some(&json!("all"))), "invalid_request");
    for scopes in [json!([]), json!([10]), json!([ten, ten])] {
        refused(parse_scopes(Some(&scopes)), "invalid_input");
    }
}

#[test]
fn optional_index_limits() {
    let read = IndexSettings::from_config;
    assert_eq!(read(&json!({})).unwrap(), IndexSettings::default());
    assert_eq!(IndexSettings::default().page_cache_pages, 4096);
    assert_eq!(read(&json!({"map_bytes_at_most": null})).unwrap().map_bytes_at_most, None);
    assert_eq!(
        read(&json!({"page_cache_pages": 1024, "map_bytes_at_most": 1 << 30})).unwrap(),
        IndexSettings { page_cache_pages: 1024, map_bytes_at_most: Some(1 << 30) }
    );
    for bad in [
        json!({"page_cache_pages": 0}),
        json!({"page_cache_pages": -1}),
        json!({"cache": 1}),
        json!({"map_bytes_at_most": "1"}),
        json!([]),
    ] {
        assert!(read(&bad).is_err(), "{bad}");
    }
}

fn attach(index: &IndexRegistry, number: u64, active: bool, scopes: &[u64]) -> Value {
    let dir = Dir::new();
    let (files, fds): (Vec<_>, _) = scopes
        .iter()
        .map(|&scope| {
            let bytes = tail_of(scope);
            (entry(scope, "tail", &bytes, true), transport::readonly_region(&dir.0, &bytes).unwrap())
        })
        .unzip();
    index.attach(&attach_body("v", number, active, &files), fds).unwrap()
}

fn wait_in_background(drain: DetachDrain) -> mpsc::Receiver<Value> {
    assert!(drain.must_wait());
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || send.send(drain.finish()).unwrap());
    recv
}

fn blocked(reply: &mpsc::Receiver<Value>) {
    assert_eq!(reply.recv_timeout(Duration::from_millis(150)), Err(mpsc::RecvTimeoutError::Timeout));
}

#[test]
fn followers_need_an_active_generation() {
    let index = IndexRegistry::new(IndexSettings::default());
    refused(index.enter_round("v"), "no_active_generation");
    refused(index.pin("v", None), "no_active_generation");
    attach(&index, 3, false, &[7]);
    refused(index.enter_round("v"), "no_active_generation");
    attach(&index, 4, true, &[7, 8]);
    let round = index.enter_round("v").unwrap();
    assert_eq!((round.number(), round.max_stride(&[7, 8]), round.cancelled()), (4, 1, false));
    assert_eq!(round.generation().scopes(), [7, 8]);
    let list = index.list(&json!({})).unwrap();
    let active = generation(&list, "v", 4);
    assert_eq!(active["active"], true);
    assert_eq!(active["in_flight"], 1);
    drop(round);
    let drain = index.detach(&json!({"vault": "v"})).unwrap();
    assert!(!drain.must_wait());
    assert_eq!(drain.finish()["unmapped_handles"].as_array().unwrap().len(), 2);
    refused(index.enter_round("v"), "no_active_generation");
    assert_eq!(index.mapped_bytes(), 0);
}

#[test]
fn vault_detach_waits_for_rounds_and_earlier_handle_detaches() {
    for by_handle in [false, true] {
        let index = IndexRegistry::new(IndexSettings::default());
        let first = attach(&index, 1, true, &[7]);
        let round = index.enter_round("v").unwrap();
        let vault = json!({"vault": "v"});
        let earlier = if by_handle { json!({"handle": first["handle"]}) } else { vault.clone() };
        let drain = index.detach(&earlier).unwrap();
        refused(index.enter_round("v"), "no_active_generation");
        let list = index.list(&vault).unwrap();
        let entry = generation(&list, "v", 1);
        assert_eq!(entry["detaching"], true);
        assert_eq!(entry["in_flight"], 1);
        let later = by_handle.then(|| wait_in_background(index.detach(&vault).unwrap()));
        let first_reply = wait_in_background(drain);
        blocked(later.as_ref().unwrap_or(&first_reply));
        assert!(index.mapped_bytes() > 0);
        drop(round);
        let reply = first_reply.recv().unwrap();
        assert_eq!(reply["unmapped_handles"], json!([first["handle"]]));
        assert_eq!(reply["detached"], true);
        assert_eq!(reply["cancelled_calls"], 0);
        assert_eq!(reply["unmapped_segments"], json!([sha(&tail_of(7))]));
        assert_eq!(reply["unmapped_bytes"], tail_of(7).len());
        if let Some(reply) = later {
            assert_eq!(reply.recv().unwrap()["unmapped_handles"], json!([]));
        }
        assert_eq!(index.mapped_bytes(), 0);
        assert_eq!(index.list(&json!({})).unwrap()["generations"], json!([]));
        refused(index.detach(&vault), "unknown_index");
    }
}

#[test]
fn forced_detach_cancels_active_readers_and_ends_the_pin() {
    let index = IndexRegistry::new(IndexSettings::default());
    let handle = &attach(&index, 40, false, &[7])["handle"];
    refused(index.pin("v", Some(41)), "unknown_index");
    let pin = index.pin("v", Some(40)).unwrap();
    let busy = index.detach(&json!({"handle": handle})).err().unwrap();
    assert_eq!(
        busy.body,
        json!({"code":"index_busy", "message":"index_busy", "handle":handle, "vault":"v",
                                 "generation":40, "pinned_sessions":1, "in_flight":0})
    );
    let round = pin.enter_round().unwrap();
    assert_eq!((round.number(), pin.max_stride(&[7]).unwrap()), (40, 1));
    let drain = index.detach(&json!({"handle":handle, "force":true})).unwrap();
    assert!(round.cancelled());
    refused(pin.enter_round(), "index_detached");
    refused(pin.max_stride(&[7]), "index_detached");
    refused(index.pin("v", Some(40)), "index_detaching");
    let reply = wait_in_background(drain);
    blocked(&reply);
    drop(round);
    let reply = reply.recv().unwrap();
    assert_eq!(reply["cancelled_calls"], 1);
    assert_eq!(reply["dropped_pinned_sessions"], 1);
    assert_eq!(reply["unmapped_handles"], json!([handle]));
    refused(pin.enter_round(), "index_detached");
    assert_eq!(index.mapped_bytes(), 0);
}

#[test]
fn replacing_a_generation_keeps_live_rounds_pins_and_shared_mappings() {
    let index = IndexRegistry::new(IndexSettings::default());
    let first = attach(&index, 1, true, &[7]);
    let round = index.enter_round("v").unwrap();
    let second = attach(&index, 2, true, &[8]);
    assert_eq!(second["replaced_handle"], first["handle"]);
    assert_eq!(second["previous_unmapped"], false);
    assert_eq!(second["previous_in_flight"], 1);
    assert_eq!(second["previous_sessions"], 0);
    drop(round);
    assert_eq!(index.pin("v", None).unwrap().number(), 2);
    let pin = index.pin("v", Some(2)).unwrap();
    let third = attach(&index, 3, true, &[9]);
    assert_eq!(third["previous_unmapped"], false);
    assert_eq!(third["previous_sessions"], 1);
    drop(pin);
    let fourth = attach(&index, 4, true, &[7, 9]);
    assert_eq!(fourth["replaced_handle"], third["handle"]);
    assert_eq!(fourth["previous_unmapped"], true);
    assert_eq!(fourth["kept_segments"], json!([sha(&tail_of(7)), sha(&tail_of(9))]));
    assert_eq!(fourth["newly_mapped_bytes"], 0);
    assert_eq!(numbers(&index.list(&json!({})).unwrap(), "v"), [(1, false), (2, false), (4, true)]);
    let reply = index.detach(&json!({"vault":"v", "before_generation":4})).unwrap().finish();
    assert_eq!(reply["unmapped_handles"], json!([first["handle"], second["handle"]]));
    assert_eq!(reply["unmapped_segments"], json!([sha(&tail_of(8))]));
    assert_eq!(index.mapped_bytes(), (tail_of(7).len() + tail_of(9).len()) as u64);
}
