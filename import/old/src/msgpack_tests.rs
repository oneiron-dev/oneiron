//! Ordered pairs retain duplicate keys and the signed transcript's field order.
use crate::ImportRefusal;
use rmpv::Value;

pub(super) type Fields = Vec<(&'static str, Value)>;

pub(super) fn map<'a>(entries: impl IntoIterator<Item = (&'a str, Value)>) -> Value {
    Value::Map(entries.into_iter().map(|(key, value)| (key.into(), value)).collect())
}

pub(super) fn bytes(fields: Fields) -> Vec<u8> {
    let mut out = Vec::new();
    rmpv::encode::write_value(&mut out, &map(fields)).unwrap();
    out
}

pub(super) fn changed(mut fields: Fields, edits: impl IntoIterator<Item = (&'static str, Value)>) -> Vec<u8> {
    for (key, value) in edits {
        fields.iter_mut().find(|field| field.0 == key).unwrap().1 = value;
    }
    bytes(fields)
}

#[track_caller]
pub(super) fn refused<T: std::fmt::Debug>(kind: &str, result: Result<T, ImportRefusal>) -> &'static str {
    match result {
        Err(ImportRefusal::OldBodyRefused { body, reason }) if body == kind => reason,
        other => panic!("expected a refused {kind}, got {other:?}"),
    }
}

pub(super) fn requires_one_complete_body<T: std::fmt::Debug>(
    kind: &str,
    fields: Fields,
    read: fn(&[u8]) -> Result<T, ImportRefusal>,
) {
    let mut body = bytes(fields);
    for cut in 0..body.len() {
        assert_eq!(refused(kind, read(&body[..cut])), "body is not valid MessagePack", "{kind} at {cut}");
    }
    for suffix in 0..=u8::MAX {
        body.push(suffix);
        assert_eq!(refused(kind, read(&body)), "trailing bytes after body map");
        body.pop();
    }
    let ceiling = crate::CEILINGS.body_bytes;
    body.resize(ceiling as usize + 1, 0);
    let error = read(&body).unwrap_err();
    assert!(matches!(error, ImportRefusal::OverCeiling { found, ceiling: max, .. }
        if max == ceiling && found == max + 1), "{kind}: {error:?}");
}
