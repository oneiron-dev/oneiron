//! Frozen rule 1 digests and canonical MessagePack compatibility.

use core_base::fingerprint::{
    CanonicalReadError, Id, Purpose, RULE_VERSION, canonical_bytes, file_hash, read_canonical,
};
use serde::{Deserialize, Serialize};

const ALPHA: Purpose = Purpose::new("testing.alpha.v1");
const BETA: Purpose = Purpose::new("testing.beta.v1");

#[test]
fn rule_1_reproduces_its_pinned_examples() {
    let long = [7_u8; 4096];
    let pinned: [(Purpose, &[&[u8]], &str); 6] = [
        (ALPHA, &[], "01093487513a004aa6b153ac2528e14d6906c9ee2e80dda7281ef22f8658cead6a"),
        (ALPHA, &[b""], "01c8c6c12ef18c189796ba7396dbb20ec2f2b4529c1c10bdfc54606b63caa67533"),
        (ALPHA, &[b"ab"], "0122090eea05a82b760c3f257dc773a2ae5f3e8f8fe492774a2ddd6aadf071556b"),
        (ALPHA, &[b"a", b"b"], "0160b56314c25bac5a0729d40de9555deaf4ea13cc35fd5a09342757ccee4fcdd7"),
        (BETA, &[b"ab"], "01ff08d28bec407fe98930fbb9fbac6fae83584d5cdc451aca2e1fc5a2adf3cf2f"),
        (ALPHA, &[&long], "0176986e36841be1ae20aa177d0eae2785cd56cb728d2a5c52473b445b7ba5373f"),
    ];
    for (purpose, parts, hex) in pinned {
        assert_eq!(Id::of(purpose, parts).to_hex(), hex);
        assert_eq!(Id::of_secret(purpose, parts).to_hex(), hex);
    }
    assert_eq!(
        core_base::hex::encode(&file_hash(b"abc")),
        "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85"
    );
    assert_eq!(
        core_base::hex::encode(&file_hash(b"")),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
}

#[test]
fn a_new_optional_field_keeps_the_old_bytes_and_the_old_id() {
    #[derive(Serialize)]
    struct Old {
        name: &'static str,
        size: u32,
    }
    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct New {
        name: String,
        size: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    }
    let old = Old { name: "inbox", size: 3 };
    let bytes = canonical_bytes(&old).unwrap();
    let id = Id::of_record(ALPHA, &old).unwrap();
    let mut new = New { name: old.name.into(), size: old.size, note: None };
    assert_eq!(read_canonical::<New>(&bytes).unwrap(), new);
    assert_eq!(canonical_bytes(&new).unwrap(), bytes);
    assert_eq!(Id::of_record(ALPHA, &new).unwrap(), id);
    new.note = Some("x".into());
    assert_ne!(canonical_bytes(&new).unwrap(), bytes);
    assert_ne!(Id::of_record(ALPHA, &new).unwrap(), id);
    assert_ne!(Id::of_record(ALPHA, &Old { size: 4, ..old }).unwrap(), id);
}

#[test]
fn the_id_reader_takes_the_binary_the_hex_text_and_33_numbers_and_nothing_else() {
    #[derive(Serialize)]
    struct Legacy {
        rule: u8,
        bytes: [u8; 32],
    }
    let id = Id::of(ALPHA, &[b"read"]);
    let legacy = Legacy { rule: 1, bytes: *id.as_bytes() };
    let stored = id.to_stored();
    let binary = |bytes: &[u8]| [&[0xc4, bytes.len() as u8][..], bytes].concat();
    let numbers = |bytes: &[u8]| rmp_serde::to_vec(bytes).unwrap();
    let text = |hex: &str| rmp_serde::to_vec(hex).unwrap();
    let check = |bytes: &[u8], expected| {
        let human = &mut rmp_serde::Deserializer::new(bytes).with_human_readable();
        assert_eq!(Id::deserialize(human).ok(), expected);
        assert_eq!(rmp_serde::from_slice::<Id>(bytes).ok(), expected);
    };
    assert_eq!(canonical_bytes(&id).unwrap(), binary(&stored));
    check(&binary(&stored), Some(id));
    for bytes in [text(&id.to_hex()), numbers(&stored)] {
        check(&bytes, Some(id));
        assert_eq!(read_canonical::<Id>(&bytes), Err(CanonicalReadError::NotCanonical));
    }
    for bytes in [
        rmp_serde::to_vec_named(&legacy).unwrap(),
        rmp_serde::to_vec(&legacy).unwrap(),
        text(&id.to_hex().to_uppercase()),
        text(&id.to_hex()[2..]),
    ] {
        check(&bytes, None);
    }
    for wrong in [
        stored[..32].to_vec(),
        [&stored[..], &[7]].concat(),
        [&[0], &stored[1..]].concat(),
        [&[RULE_VERSION + 1], &stored[1..]].concat(),
    ] {
        check(&binary(&wrong), None);
        check(&numbers(&wrong), None);
    }
}
