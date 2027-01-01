//! Custody must survive closing the writer, even for byte ranges inside an escape.
use core_base::fingerprint::{Id, Purpose};
use core_rows::scope::Place;
use core_secret::{Keystore, scan::first_pattern_in, session_evidence::*, words};

fn synthetic_key() -> String {
    format!("sk-proj-{}", "AaBbCcDdEeFfGgHh0123456789ZzYyXxWwVvUuTt")
}

fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("test.session_evidence"), &[tag.as_bytes()])
}

#[test]
fn session_spans_reopen_for_the_same_people_at_the_same_raw_offsets() {
    let world = Place::whole_world(test_id("world"));
    let seat = test_id("seat");
    let key = synthetic_key();
    let other = format!("sk-proj-{}", "B".repeat(40));
    assert_eq!(key.len(), other.len());
    let escaped = key.replacen('A', r"\u0041", 1);
    let outer = other.replacen('B', r"\u0042", 1);
    let nested = outer.replace('\\', r"\\");
    let label = ["RSA ", "PRIVATE ", "KEY"].concat();
    let pem = format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----",
        "MIIEowIBAAKCAQEA".repeat(3)
    );
    let bare = pem.replace('\n', r"\n");
    let text = format!(
        r#"{{"msg":"é \uD83D\uDE00 before {escaped} after","pem":"{bare}","args":"{{\"token\":\"{nested}\"}}","plain":"{key}"}}"#
    );
    let raw = text.as_bytes();
    let spans = locate_spans(raw);
    let expected = [
        (&escaped, &key, None),
        (&bare, &pem, None),
        (&nested, &other, Some(outer.as_bytes())),
        (&key, &key, None),
    ];
    assert_eq!(spans.len(), expected.len());
    let folder = tempfile::tempdir().unwrap();
    let mut ks = Keystore::open(folder.path()).unwrap();
    let n = raw.len() as u64;
    assert_eq!(
        try_upload_prefix_id(&ks, world, seat, "chat", "run", "v1", n),
        None
    );
    assert_eq!(
        try_kept_snapshot_tag(&ks, world, seat, "chat", "run", "v1", n),
        None
    );
    let mut masked = raw.to_vec();
    let mut records = vec![];
    for (span, (literal, clear, outer)) in spans.iter().zip(expected) {
        let start = text.find(literal.as_str()).unwrap();
        let end = start + literal.len();
        assert_eq!((span.start, span.end), (start, end));
        assert_eq!(span.raw_bytes, literal.as_bytes());
        assert_eq!(span.decoded_bytes, clear.as_bytes());
        assert_eq!(span.outer_decoded_bytes.as_deref(), outer);
        masked[start..end].fill(b'*');
        let (raw, decoded) = (literal.as_bytes(), clear.as_bytes());
        let id = span_id(&mut ks, world, raw, decoded, outer).unwrap();
        records.push(seal_span(&mut ks, id, world, seat, raw, decoded, outer).unwrap());
    }
    assert_eq!(mask_raw(raw, &spans), masked);
    let (clean, markers) = build_parse_stream(raw, &spans, &ks).unwrap();
    assert_eq!(markers.len(), spans.len());
    for bytes in [&masked, &clean] {
        assert!(first_pattern_in(bytes, None).is_none());
    }

    let prefix = upload_prefix_id(&mut ks, world, seat, "chat", "run", "v1", n).unwrap();
    let tag = kept_snapshot_tag(&mut ks, world, seat, "chat", "run", "v1", n).unwrap();
    assert_ne!(tag, prefix);
    let (wrap, sealed) = seal_upload_piece(&mut ks, b"piece one", raw).unwrap();
    drop(ks);
    let mut ks = Keystore::open(folder.path()).unwrap();
    assert_eq!(
        try_upload_prefix_id(&ks, world, seat, "chat", "run", "v1", n),
        Some(prefix)
    );
    assert_eq!(
        try_kept_snapshot_tag(&ks, world, seat, "chat", "run", "v1", n),
        Some(tag)
    );
    assert_ne!(
        kept_snapshot_tag(&mut ks, world, seat, "chat", "run", "v2", n).unwrap(),
        tag
    );
    assert_eq!(
        open_upload_piece(&ks, &wrap, b"piece one", &sealed)
            .unwrap()
            .as_slice(),
        raw
    );
    assert_eq!(
        open_upload_piece(&ks, &wrap, b"piece two", &sealed)
            .unwrap_err()
            .word,
        words::CANNOT_OPEN
    );
    let mut reference =
        |s: &str| span_id(&mut ks, world, s.as_bytes(), s.as_bytes(), None).unwrap();
    assert_eq!(reference(&key), records.last().unwrap().id);
    assert_ne!(reference(&key), reference(&other));

    for (record, span) in records.iter().zip(&spans) {
        let denied = open_span(&ks, record, test_id("reader"), false).unwrap_err();
        assert_eq!(denied.word, words::REVEAL_WITHOUT_BASIS);
        for (caller, owner) in [(seat, false), (test_id("owner"), true)] {
            let opened = open_span(&ks, record, caller, owner).unwrap();
            assert_eq!(opened.raw.as_slice(), span.raw_bytes);
            assert_eq!(opened.decoded.as_slice(), span.decoded_bytes);
            assert_eq!(
                opened.outer_decoded.as_ref().map(|b| b.as_slice()),
                span.outer_decoded_bytes.as_deref()
            );
        }
    }
    for start in 0..=raw.len() {
        for end in start..=raw.len() {
            let mut page = masked[start..end].to_vec();
            for span in &spans {
                splice_range(&mut page, start as u64, span.start as u64, &span.raw_bytes);
            }
            assert_eq!(page, raw[start..end]);
        }
    }
}

#[test]
fn a_json_escape_at_each_byte_keeps_the_original_span() {
    let key = synthetic_key();
    for at in 0..key.len() {
        let mut inner = String::new();
        for (i, b) in key.bytes().enumerate() {
            if i == 0 || i == at {
                inner.push_str(&format!(r"\u{b:04x}"));
            } else {
                inner.push(char::from(b));
            }
        }
        let nested = inner.replace('\\', r"\\");
        let text = format!(r#"["é\uD83D\uDE00 {inner}\t","{{\"key\":\"{nested}\"}}"]"#);
        let spans = locate_spans(text.as_bytes());
        assert_eq!(spans.len(), 2, "byte {at}");
        for (span, literal) in spans.iter().zip([&inner, &nested]) {
            let start = text.find(literal.as_str()).unwrap();
            assert_eq!(
                (span.start, span.end),
                (start, start + literal.len()),
                "byte {at}"
            );
            assert_eq!(span.raw_bytes, literal.as_bytes());
            assert_eq!(span.decoded_bytes, key.as_bytes());
        }
        assert!(spans[0].outer_decoded_bytes.is_none());
        assert_eq!(
            spans[1].outer_decoded_bytes.as_deref(),
            Some(inner.as_bytes())
        );
    }
}
