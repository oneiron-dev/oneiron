//! Freeze the peer protocol, not Unit's derived serde representation. The version
//! selects a different positional layout, including which fields are absent.

use crate::{CarriedRow, CarriedUse, CatalogueUnit, MarkUnit, MergeRule, Unit, decode, encode};
use crate::{Piece, PieceAsk, decode_ask, decode_piece, encode_ask, encode_piece, words};
use core_base::{Id, register::Name};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::store::{BlobHash, Row, RowKey, Stamp};
use core_secret::{PublicKey, Signature};
use core_vault::{ActBody, SignedAct};

fn id(fill: u8) -> Id {
    let mut bytes = [fill; 33];
    bytes[0] = 1;
    Id::from_stored(&bytes).unwrap()
}

fn key() -> RowKey {
    RowKey::new(Name::new("tab"), [0, 255])
}

fn row() -> Row {
    let stamp = Stamp { who: id(2), when: Moment(300), basis: id(3), machine: id(4) };
    Row::new(Name::new("note"), Place::whole_world(id(1)), stamp, vec![0x80, 0])
}

const KEY: &[u8] = b"\x03tab\x02\x00\xff";
const READERS: &[u8] = &[1, 1, 3, 1, 2]; // Some, one Level term, one-byte body
const BLOB: CarriedUse = CarriedUse { hash: BlobHash([5; 32]), len: 128 };

// Literal key and four-field row shared by all the row and mark frames. The
// optional readers slot (formats 4 and 5 only) follows these bytes.
fn key_and_row() -> Vec<u8> {
    let fields: &[&[u8]] = &[
        KEY,
        b"\x04note",
        &[33],
        &[1; 33],
        &[0, 0, 0],
        &[33, 1],
        &[2; 32],
        &[0xac, 2],
        &[33, 1],
        &[3; 32],
        &[33, 1],
        &[4; 32],
        &[2, 0x80, 0],
    ];
    fields.concat()
}

fn hash(hex: &str) -> [u8; 32] {
    core_base::hex::decode(hex).unwrap()
}

#[track_caller]
fn frame(unit: Unit, parts: &[&[u8]]) {
    let bytes = parts.concat();
    assert_eq!(encode(&unit), bytes);
    assert_eq!(decode(&bytes).unwrap(), unit);
    if bytes[0] == 5 {
        for extra in [0, 1] {
            let mut extended = bytes.clone();
            extended.push(extra);
            assert_eq!(decode(&extended).unwrap_err().word, words::UNIT_FORMAT);
        }
    }
}

#[test]
fn row_frames_before_and_after_blob_uses_and_readers() {
    let plain = CarriedRow::new(key(), row(), MergeRule::LaterStamp, vec![]);
    let body = key_and_row();
    let digest = hash("2e482ef216ce244641056f33615b68d2b77ab4460cec2e52d6ec190a0bf086c3");
    frame(Unit::Row(plain.clone()), &[&[1, 0], &body, &[1, 0, 33, 1], &digest]);

    let digest = hash("7d0d092e4f4060ee0f86fd5854ceec2f95371788b57ea896e94aa94cdb074614");
    frame(
        Unit::Row(plain.using(vec![BLOB])),
        &[&[3, 0], &body, &[1, 0, 33, 1], &digest, &[1, 32], &[5; 32], &[0x80, 1]],
    );

    let held = row().with_readers(Some(Readers::level(2)));
    let carried = CarriedRow::new(key(), held, MergeRule::ByIdentity, vec![]);
    let digest = hash("073487f703ad6c179477a1bba2d2c16521899f1e93e5af3c393dec6ef34919ef");
    // Format 4 must include even the empty uses list.
    frame(Unit::Row(carried), &[&[4, 0], &body, READERS, &[0, 0, 33, 1], &digest, &[0]]);
}

#[test]
fn legacy_mark_and_catalogue_tags_do_not_move() {
    let body = key_and_row();
    let mark = MarkUnit::new(key(), row());
    let digest = hash("7296a7acddb90da863043619560af57c73a3b63b9f96239883f302aed9215535");
    frame(Unit::DeleteMark(mark.clone()), &[&[1, 2], &body, &[33, 1], &digest]);
    frame(Unit::EraseMark(mark), &[&[1, 3], &body, &[33, 1], &digest]);
    let pinned = hash("499b0fd02f843dd94c29ffef0140c00dd88d7ebd2b53c655bd32a9eee3eca3c7");
    frame(Unit::Catalogue(CatalogueUnit::new(key(), row())), &[&[1, 4], &body, &pinned]);
}

#[test]
fn format_five_places_beside_uses_after_row_digest_but_before_mark_digest() {
    let body = key_and_row();
    let with = vec![(key(), row().with_readers(Some(Readers::level(2))))];
    let uses = vec![(key(), vec![BLOB])];
    let beside = [&[1][..], KEY, &[1, 32], &[5; 32], &[0x80, 1]].concat();
    let carried = CarriedRow::new(key(), row(), MergeRule::BothStand, with.clone()).using_beside(uses.clone());
    let digest = hash("478ae6cd813b226558aaff765364e850ed98fffe092226bed4f6ce9f5cfaede5");
    frame(Unit::Row(carried), &[&[5, 0], &body, &[0, 3, 1], &body, READERS, &[33, 1], &digest, &[0], &beside]);
    let mark = MarkUnit::with_beside(key(), row(), with).using_beside(uses);
    let digest = hash("72051ad3b753fd22423a19c03677d26f2c3e593d64d8e0c54e1bbcff44cb3406");
    frame(Unit::DeleteMark(mark), &[&[5, 1], &body, &[0, 1], &body, READERS, &beside, &[33, 1], &digest]);
}

#[test]
fn act_frame_omits_the_actor_slot_until_format_two() {
    // Framing only: fixed dummy public bytes, no signing or signature verification.
    let mut act = SignedAct {
        body: ActBody {
            vault: None,
            kind: Name::new("edit"),
            payload: vec![255],
            signer: PublicKey::from_stored(&[1; 33]).unwrap(),
            seq: 1,
            parents: vec![],
            at: Moment(128),
            actor: None,
        },
        signature: Signature::from_stored(&[1, 0xab, 0xcd]).unwrap(),
    };
    let body = [&b"\x00\x04edit\x01\xff\x21"[..], &[1; 33], &[1, 0, 0x80, 1]].concat();
    let signature = [3, 1, 0xab, 0xcd];
    frame(Unit::Act(act.clone()), &[&[1, 1], &body, &signature]);
    let mut unnamed = vec![2];
    unnamed.extend(postcard::to_allocvec(&Unit::Act(act.clone())).unwrap());
    assert_eq!(decode(&unnamed).unwrap_err().word, words::UNIT_FORMAT);
    assert_eq!(decode(&[3, 1]).unwrap_err().word, words::UNIT_FORMAT);
    act.body.actor = Some(id(2));
    frame(Unit::Act(act), &[&[2, 1], &body, &[1, 33, 1], &[2; 32], &signature]);
}

#[test]
fn piece_wraps_the_ask_record_without_a_second_version_byte() {
    let ask = PieceAsk { row: key(), hash: BlobHash([5; 32]), from: 256, len: 3 };
    let record = [
        &b"\x84\xa3len\x03\xa3row\x82\xa3key\xc4\x02\x00\xff\xa5table\xa3tab"[..],
        b"\xa4from\xcd\x01\x00\xa4hash\xc4\x20",
        &[5; 32],
    ]
    .concat();
    let bytes = [&[1][..], &record].concat();
    assert_eq!(encode_ask(&ask), bytes);
    assert_eq!(decode_ask(&bytes).unwrap(), ask);

    let piece = Piece { ask, bytes: vec![0, 128, 255] };
    let mut bytes = [&b"\x01\x82\xa3ask"[..], &record, b"\xa5bytes\xc4\x03\x00\x80\xff"].concat();
    assert_eq!(encode_piece(&piece), bytes);
    assert_eq!(decode_piece(&bytes).unwrap(), piece);
    bytes.push(0);
    assert_eq!(decode_piece(&bytes).unwrap_err().word, words::UNIT_UNREADABLE);
    bytes.pop();
    bytes[0] = 0xff;
    assert_eq!(decode_piece(&bytes).unwrap_err().word, words::UNIT_FORMAT);
}
