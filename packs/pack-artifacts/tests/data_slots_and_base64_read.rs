//! The live verbs and byte encodings through the Gate of a rooted vault.

use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use pack_artifacts::forms::*;
use pack_artifacts::{body, declaration, file_key, kinds, receipts, verbs, words};
use proofs_host::models::id;
use proofs_host::{Build, Vault, decode, done, refused};

fn vault() -> Vault {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v
}

fn upload(v: &mut Vault, place: Place, bytes: &[u8]) -> RowKey {
    let args = Upload {
        file: None,
        name: "panel.bin".into(),
        media_type: "application/octet-stream".into(),
        bytes: bytes.to_vec(),
        fork_from: None,
        made_from: None,
        bytes_b64: None,
    };
    let uploaded: Uploaded = v.owner(verbs::UPLOAD, &args, place);
    file_key(uploaded.file)
}

#[test]
fn data_slot_set_get_list_cas_conflict_and_erase_cascade() {
    let mut v = vault();
    let place = Place::whole_world(id("desk"));
    let artifact = upload(&mut v, place, b"dashboard");
    let get = DataGetArgs {
        artifact: artifact.clone(),
        slot: "stats.total-1_A".into(),
    };
    let read = |v: &mut Vault| v.owner::<_, Option<DataSlotSeen>>(verbs::DATA_GET, &get, place);
    assert_eq!(read(&mut v), None);
    let mut set = DataSetArgs {
        artifact: artifact.clone(),
        slot: get.slot.clone(),
        value_json: r#"{ "total": 1 }"#.into(),
        expect_rev: Some(0),
    };
    let (bytes, receipt) = done(
        v.owner_answer(verbs::DATA_SET, &set, place),
        &verbs::DATA_SET,
    );
    let first: DataSlotSeen = decode(&bytes);
    assert_eq!(receipt.word, Some(receipts::DATA_SET));
    assert_eq!(first.rev, 1);
    assert_eq!(first.updated_by, receipt.actor.id);
    assert_eq!(first.updated_at, receipt.at);
    assert_eq!(first.value_json, set.value_json);
    set.value_json = "[2]".into();
    assert_eq!(
        refused(v.owner_answer(verbs::DATA_SET, &set, place)).word,
        words::SLOT_CONFLICT
    );
    assert_eq!(read(&mut v), Some(first));
    set.expect_rev = Some(1);
    let second: DataSlotSeen = v.owner(verbs::DATA_SET, &set, place);
    assert_eq!((second.rev, second.value_json.as_str()), (2, "[2]"));
    set.expect_rev = None;
    set.slot = "A".repeat(64);
    let other: DataSlotSeen = v.owner(verbs::DATA_SET, &set, place);
    assert_eq!(other.rev, 1);
    set.value_json = "[".into();
    assert_eq!(
        refused(v.owner_answer(verbs::DATA_SET, &set, place)).word,
        words::SLOT_INVALID
    );
    set.value_json = "null".into();
    for bad in ["", "a/b", "é", &"x".repeat(65)] {
        set.slot = bad.into();
        assert_eq!(
            refused(v.owner_answer(verbs::DATA_SET, &set, place)).word,
            words::SLOT_INVALID
        );
    }
    v.reopen();
    let args = DataListArgs {
        artifact: artifact.clone(),
    };
    let list: DataSlotList = v.owner(verbs::DATA_LIST, &args, place);
    assert_eq!(list.slots, [other, second]);
    let slots = |v: &mut Vault| {
        v.host()
            .gate()
            .store_snapshot()
            .scan(&kinds::DATA_SLOT, b"")
            .len()
    };
    assert_eq!(slots(&mut v), 2);
    let versions: Vec<VersionSeen> = v.owner(
        verbs::VERSIONS,
        &ArtifactAsked {
            artifact: artifact.clone(),
        },
        place,
    );
    assert_eq!(versions.len(), 1);
    v.erase(&artifact, place);
    assert_eq!(slots(&mut v), 0);
}

#[test]
fn data_slot_and_ephemeral_signals_never_leak_across_places_or_viewers() {
    let mut v = vault();
    let world = Place::whole_world(id("world"));
    let place = v.start_project("dashboard", world.world);
    let away = v.start_project("other", world.world);
    let member = v.let_in("reader", Some(place));
    let artifact = upload(&mut v, place, b"panel");
    let set = DataSetArgs {
        artifact: artifact.clone(),
        slot: "count".into(),
        value_json: "17".into(),
        expect_rev: None,
    };
    let slot: DataSlotSeen = v.owner(verbs::DATA_SET, &set, place);
    let get = DataGetArgs {
        artifact: artifact.clone(),
        slot: set.slot.clone(),
    };
    let list = DataListArgs {
        artifact: artifact.clone(),
    };
    let send = BroadcastArgs {
        artifact: artifact.clone(),
        channel: "count".into(),
        payload_json: "18".into(),
    };
    let ask = PresenceArgs {
        artifact: artifact.clone(),
        channel: None,
        since_seq: None,
    };
    let _: BroadcastAck = v.done_by(Some(member.key), verbs::BROADCAST, &send, place);
    let visible: DataSlotList = v.done_by(Some(member.key), verbs::DATA_LIST, &list, place);
    assert_eq!(visible.slots, [slot]);
    let seen: PresenceRead = v.done_by(Some(member.key), verbs::PRESENCE, &ask, place);
    assert_eq!(seen.signals[0].payload_json, "18");

    // The enclosing world can see the file, but has its own presence and cursor.
    let outer: PresenceRead = v.owner(verbs::PRESENCE, &ask, world);
    assert!(outer.signals.is_empty());
    assert_eq!(outer.latest_seq, 0);
    let another = upload(&mut v, place, b"another panel");
    let other = PresenceArgs {
        artifact: another.clone(),
        ..ask.clone()
    };
    let empty: PresenceRead = v.owner(verbs::PRESENCE, &other, place);
    assert_eq!(empty, outer);
    let missing: Option<DataSlotSeen> = v.owner(
        verbs::DATA_GET,
        &DataGetArgs {
            artifact: another,
            ..get.clone()
        },
        place,
    );
    assert!(missing.is_none());
    for answer in [
        v.owner_answer(verbs::DATA_GET, &get, away),
        v.owner_answer(verbs::DATA_LIST, &list, away),
        v.owner_answer(verbs::DATA_SET, &set, away),
        v.owner_answer(verbs::PRESENCE, &ask, away),
        v.owner_answer(verbs::BROADCAST, &send, away),
    ] {
        assert_eq!(refused(answer).word, words::NO_SUCH_ARTIFACT);
    }

    // A narrower view of the slots must also apply when the artifact is still visible.
    let key = RowKey::new(
        kinds::DATA_SLOT,
        [artifact.key.as_slice(), b"/slot/count"].concat(),
    );
    v.hold_rows(&[key], Readers::named([]));
    let hidden: DataSlotList = v.done_by(Some(member.key), verbs::DATA_LIST, &list, place);
    assert!(hidden.slots.is_empty());
    let hidden: Option<DataSlotSeen> = v.done_by(Some(member.key), verbs::DATA_GET, &get, place);
    assert_eq!(hidden, None);

    // The member still has the verbs, but the file itself is no longer shown.
    v.hold_rows(&[artifact], Readers::named([]));
    for answer in [
        v.call_as(&member.key, verbs::DATA_GET, &get, place),
        v.call_as(&member.key, verbs::DATA_LIST, &list, place),
        v.call_as(&member.key, verbs::DATA_SET, &set, place),
        v.call_as(&member.key, verbs::PRESENCE, &ask, place),
        v.call_as(&member.key, verbs::BROADCAST, &send, place),
    ] {
        assert_eq!(refused(answer).word, words::NO_SUCH_ARTIFACT);
    }
    assert_eq!(
        v.owner::<_, PresenceRead>(verbs::PRESENCE, &ask, place),
        seen
    );
}

#[test]
fn broadcast_and_presence_deliver_ephemeral_signals_with_zero_store_commits() {
    let mut v = vault();
    let place = Place::whole_world(id("panel"));
    let artifact = upload(&mut v, place, b"charts");
    let mut send = BroadcastArgs {
        artifact: artifact.clone(),
        channel: "cursor".into(),
        payload_json: "[0,1]".into(),
    };
    let before = v.host().gate().seq();
    let first: BroadcastAck = v.owner(verbs::BROADCAST, &send, place);
    send.channel = "zoom".into();
    send.payload_json = "3".into();
    let zoom: BroadcastAck = v.owner(verbs::BROADCAST, &send, place);
    send.channel = first.channel.clone();
    send.payload_json = "[4,2]".into();
    let moved: BroadcastAck = v.owner(verbs::BROADCAST, &send, place);
    assert!(first.seq < zoom.seq && zoom.seq < moved.seq);
    let mut ask = PresenceArgs {
        artifact,
        channel: None,
        since_seq: None,
    };
    let read = |v: &mut Vault, args: &PresenceArgs| {
        v.owner::<_, PresenceRead>(verbs::PRESENCE, args, place)
    };
    let all = read(&mut v, &ask);
    assert_eq!(all.latest_seq, moved.seq);
    assert_eq!(all.signals.len(), 2);
    assert_eq!(all.signals[0].seq, zoom.seq);
    let latest = &all.signals[1];
    assert_eq!((latest.seq, latest.at), (moved.seq, moved.at));
    assert_eq!(latest.payload_json, send.payload_json);
    ask.channel = Some("zoom".into());
    assert_eq!(read(&mut v, &ask).signals, all.signals[..1]);
    ask.since_seq = Some(zoom.seq);
    assert!(read(&mut v, &ask).signals.is_empty());
    ask.channel = None;
    assert_eq!(read(&mut v, &ask).signals, all.signals[1..]);
    assert_eq!(v.host().gate().seq(), before);
    for (channel, payload) in [("bad channel", "1"), ("zoom", "not json")] {
        send.channel = channel.into();
        send.payload_json = payload.into();
        assert_eq!(
            refused(v.owner_answer(verbs::BROADCAST, &send, place)).word,
            words::SLOT_INVALID
        );
    }
    ask.since_seq = None;
    assert_eq!(read(&mut v, &ask), all);
}

#[test]
fn presence_seq_stays_monotonic_and_delivers_after_ring_eviction_from_other_place() {
    let mut v = vault();
    let world = id("world");
    let place = v.start_project("dashboard", world);
    let away = v.start_project("other", world);
    let artifact = upload(&mut v, place, b"panel");
    let small = upload(&mut v, place, b"mini");
    let other = upload(&mut v, away, b"other");
    let send = |v: &mut Vault, here, key: &RowKey, n| {
        let args = BroadcastArgs {
            artifact: key.clone(),
            channel: format!("cursor-{n}"),
            payload_json: "null".into(),
        };
        v.owner::<_, BroadcastAck>(verbs::BROADCAST, &args, here)
    };
    let poll = |v: &mut Vault, key: &RowKey, since_seq| {
        let ask = PresenceArgs {
            artifact: key.clone(),
            channel: None,
            since_seq,
        };
        v.owner::<_, PresenceRead>(verbs::PRESENCE, &ask, place)
    };

    for (key, cursor) in [(&artifact, 50), (&small, 3)] {
        for n in 1..=cursor {
            send(&mut v, place, key, n);
        }
        assert_eq!(poll(&mut v, key, None).latest_seq, cursor);
    }
    for n in 1..=260 {
        send(&mut v, away, &other, n);
    }

    let empty = poll(&mut v, &artifact, Some(50));
    assert_eq!(empty.latest_seq, 50);
    assert!(empty.signals.is_empty());
    let ack = send(&mut v, place, &artifact, 51);
    assert_eq!(ack.seq, 51);
    let resumed = poll(&mut v, &artifact, Some(50));
    assert_eq!(resumed.latest_seq, 51);
    assert_eq!(resumed.signals.len(), 1);
    assert_eq!(resumed.signals[0].seq, 51);

    assert!(poll(&mut v, &small, None).signals.is_empty());
    for n in 4..=8 {
        send(&mut v, place, &small, n);
    }
    let resumed = poll(&mut v, &small, Some(3));
    assert_eq!(resumed.latest_seq, 8);
    let seqs: Vec<_> = resumed.signals.iter().map(|s| s.seq).collect();
    assert_eq!(seqs, [4, 5, 6, 7, 8]);
}

#[test]
fn artifacts_read_base64_encoding_shrinks_json_and_preserves_raw_compat() {
    let mut v = vault();
    let place = Place::whole_world(id("images"));
    let range = [[251, 255, 255].repeat(256), vec![255]].concat();
    let bytes = [&[0][..], &range, &[1]].concat();
    let artifact = upload(&mut v, place, &bytes);
    let len = range.len() as u64;
    let old = (&artifact, Some(1u64), 1u64, Some(len));
    let raw: BytesRead = v.owner(verbs::READ, &old, place);
    assert_eq!(raw.bytes, range);
    assert_eq!(raw.total, bytes.len() as u64);
    assert!(raw.bytes_b64.is_none());
    let as_json = serde_json::to_value(&raw).unwrap();
    assert!(as_json.get("bytes_b64").is_none());
    let mut read: ReadAsked = serde_json::from_value(serde_json::json!({
        "artifact": artifact, "version": 1, "from": 1, "len": len
    }))
    .unwrap();
    assert_eq!(v.owner::<_, BytesRead>(verbs::READ, &read, place), raw);
    read.encoding = Some("raw".into());
    assert_eq!(v.owner::<_, BytesRead>(verbs::READ, &read, place), raw);
    read.encoding = Some("base64".into());
    let encoded: BytesRead = v.owner(verbs::READ, &read, place);
    let compact = serde_json::to_value(&encoded).unwrap();
    assert!(compact.to_string().len() < as_json.to_string().len() / 2);
    assert_eq!(compact["bytes"], serde_json::json!([]));
    assert_eq!(
        encoded,
        BytesRead {
            bytes: Vec::new(),
            bytes_b64: Some("+///".repeat(256) + "/w=="),
            ..raw
        }
    );
    read.encoding = Some("hex".into());
    assert_eq!(
        refused(v.owner_answer(verbs::READ, &read, place)).word,
        words::INVALID_ENCODING
    );
}

#[test]
fn artifacts_read_media_ref_eliminates_json_byte_arrays_and_enforces_gate_visibility() {
    let mut v = vault();
    let place = Place::whole_world(id("gallery"));
    let reader = v.let_in("viewer", Some(place));
    // Synthetic PNG payload (640x480 RGBA header + 16 KiB body bytes)
    let mut png = Vec::with_capacity(16_416);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&640u32.to_be_bytes());
    png.extend_from_slice(&480u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.resize(16_416, 0xaa);

    let uploaded: Uploaded = v.owner(
        verbs::UPLOAD,
        &Upload {
            file: None,
            name: "hero.png".into(),
            media_type: "image/png".into(),
            bytes: png.clone(),
            fork_from: None,
            made_from: None,
            bytes_b64: None,
        },
        place,
    );
    let artifact = file_key(uploaded.file);

    let raw_read: BytesRead = v.owner(
        verbs::READ,
        &ReadAsked {
            artifact: artifact.clone(),
            version: Some(1),
            from: 0,
            len: None,
            encoding: Some("raw".into()),
        },
        place,
    );
    let ref_read: BytesRead = v.owner(
        verbs::READ,
        &ReadAsked {
            artifact: artifact.clone(),
            version: Some(1),
            from: 0,
            len: Some(0),
            encoding: Some("media_ref".into()),
        },
        place,
    );

    assert!(ref_read.bytes.is_empty());
    assert!(ref_read.bytes_b64.is_none());
    let mref = ref_read.media_ref.as_ref().expect("media_ref populated");
    assert_eq!(mref.artifact, artifact);
    assert_eq!(mref.version, 1);
    assert_eq!(mref.blob_hash, uploaded.hash);
    assert_eq!(mref.mime, "image/png");
    assert_eq!((mref.width, mref.height), (Some(640), Some(480)));
    assert_eq!(mref.byte_len, png.len() as u64);
    assert_eq!(
        mref.etag,
        format!("\"blake3:{}:full:original\"", uploaded.hash.to_hex())
    );
    assert!(mref.media_path.starts_with("/media/v1/artifacts/"));
    assert!(mref.media_path.contains(&uploaded.hash.to_hex()));
    assert!(
        mref.derivatives
            .iter()
            .any(|d| d.variant == MediaVariant::Thumb && d.format == MediaFormat::Webp)
    );

    // JSON payload collapses from >50 KiB JSON number array to a tiny <2 KiB media_ref descriptor.
    let raw_json = serde_json::to_string(&raw_read).unwrap();
    let ref_json = serde_json::to_string(&ref_read).unwrap();
    assert!(ref_json.len() * 20 < raw_json.len());
    let ref_val: serde_json::Value = serde_json::from_str(&ref_json).unwrap();
    assert!(ref_val.get("bytes_b64").is_none());
    assert!(ref_val.get("media_ref").is_some());

    // Gate visibility is strictly enforced for `encoding = "media_ref"`.
    let member_ref: BytesRead = v.done_by(
        Some(reader.key.clone()),
        verbs::READ,
        &ReadAsked {
            artifact: artifact.clone(),
            version: Some(1),
            from: 0,
            len: Some(0),
            encoding: Some("media_ref".into()),
        },
        place,
    );
    assert_eq!(member_ref, ref_read);
    v.hold_rows(&[artifact.clone()], Readers::named([]));
    let denied = v.call_as(
        &reader.key,
        verbs::READ,
        &ReadAsked {
            artifact,
            version: Some(1),
            from: 0,
            len: Some(0),
            encoding: Some("media_ref".into()),
        },
        place,
    );
    assert_eq!(refused(denied).word, words::NO_SUCH_ARTIFACT);
}
