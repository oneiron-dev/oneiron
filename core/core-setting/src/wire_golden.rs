//! Setting signs positional slot edits, but a write naming a row uses the stored form.

use crate::{
    GovernanceProof, RowWrite, SettingActPayload, SettingPlace, SlotId, SlotWrite, Value, encode_value, row_place_id,
    slot_of_row_key, value_row_key,
};
use core_base::{Id, register::Name};
use core_rows::{scope::Place, store::RowKey};

#[test]
fn nested_value_pins_all_tags_including_absent() {
    let value = Value::List(vec![
        Value::Bool(true),
        Value::Int(-65),
        Value::Text("é".into()),
        Value::Name(Name::new("x")),
        Value::Map([("a".into(), Value::Absent)].into()),
    ]);
    // Zigzag -65 = 129. Text lengths count UTF-8 bytes, not characters.
    let bytes = b"\x04\x05\x00\x01\x01\x81\x01\x02\x02\xc3\xa9\x03\x01x\x05\x01\x01a\x06";
    assert_eq!(encode_value(&value), bytes.as_slice());
    assert_eq!(postcard::from_bytes::<Value>(bytes).unwrap(), value);
}

#[test]
fn stored_value_row_distinguishes_absent_from_unreadable() {
    use crate::{RowValue, SlotStanding, ValueRow};
    let mut row = ValueRow {
        key: Name::new("cap"),
        place: SettingPlace::Vault,
        value: RowValue::Set(Value::Absent),
        standing: SlotStanding::Settled,
    };
    let absent = b"\x03cap\x00\x00\x06\x01";
    assert_eq!(postcard::to_allocvec(&row).unwrap(), absent.as_slice());
    assert_eq!(postcard::from_bytes::<ValueRow>(absent).unwrap(), row);
    row.value = RowValue::Unreadable;
    row.standing = SlotStanding::Unreadable;
    let unreadable = b"\x03cap\x00\x01\x05";
    assert_eq!(postcard::to_allocvec(&row).unwrap(), unreadable.as_slice());
    assert_eq!(postcard::from_bytes::<ValueRow>(unreadable).unwrap(), row);
}

#[test]
fn batch_and_governed_vote_keep_the_same_signed_prefix() {
    let version = Id::from_stored(&[1; 33]).unwrap();
    let payload = SettingActPayload {
        writes: vec![
            SlotWrite::set(Name::new("a"), SettingPlace::Vault, &Value::Int(-1), vec![]),
            SlotWrite::clear(Name::new("b"), SettingPlace::Vault, vec![version]),
        ],
    };
    // Count, set (including the byte length of the inner Value), clear, one seen id.
    let bytes = [&[2, 1, b'a', 0, 0, 2, 1, 1, 0, 1, b'b', 0, 1, 1, 33][..], &[1; 33]].concat();
    assert_eq!(payload.encode(), bytes);
    assert_eq!(SettingActPayload::decode(&bytes), Some(payload.clone()));

    let area = Place::whole_world(version);
    let vote = GovernanceProof::Vote { version };
    let governed = [bytes.as_slice(), &[33], &[1; 33], &[0, 0, 0, 1, 33], &[1; 33]].concat();
    assert_eq!(payload.encode_governed(area, &vote), governed);
    assert_eq!(SettingActPayload::governance(&governed), Some((area, vote)));
}

#[test]
fn person_at_row_key_has_raw_ids_in_row_then_person_order() {
    let row = Id::from_stored(&[1; 33]).unwrap();
    let person = Id::from_stored(&[&[1][..], &[2; 32]].concat()).unwrap();
    let key = Name::new("ui.zoom");
    let place = SettingPlace::PersonAtRow { row, person };
    let bytes = [&b"ui.zoom\x00\x06"[..], &[1; 33], &[1], &[2; 32]].concat();
    let expected = RowKey::new(Name::new("setting.value"), bytes);
    assert_eq!(value_row_key(&key, &place), expected);
    assert_eq!(slot_of_row_key(&expected), Some(SlotId { key, place }));
}

#[test]
fn row_write_binds_the_binary_row_key_and_made_id() {
    let kind = Name::new("note");
    let row = RowKey::new(Name::new("tab"), [0, 255]);
    let made = Id::from_stored(&[1; 33]).unwrap();
    let place = SettingPlace::Row(row_place_id(&kind, &row, Some(&made)));
    let clear = SlotWrite::clear(Name::new("x"), place, vec![]);
    let write = RowWrite::naming(&kind, &row, &made, clear).unwrap();
    let bound =
        core_base::hex::decode::<33>("01aa73cc689c70664e49ddf109077dad346fb087625dd021fcba42690ed6590c3f").unwrap();
    let fields: &[&[u8]] = &[
        b"\x01\x85\xa3row\xc4\x02\x00\xff\xa4kind\xa4note\xa4made\xc4\x21",
        &[1; 33],
        b"\xa5table\xa3tab\xa5write\x84\xa3key\xa1x\xa4seen\x90\xa5place\x81\xa3Row\xc4\x21",
        &bound,
        b"\xa5value\xa5Clear",
    ];
    let bytes = fields.concat();
    assert_eq!(write.encode(), bytes);
    assert_eq!(RowWrite::decode(&bytes), Some(write));
}
