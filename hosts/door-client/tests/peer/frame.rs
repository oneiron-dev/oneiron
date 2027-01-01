//! MessagePack fixtures built independently of the wire decoder.
use rmpv::Value;

pub fn pack(value: Value) -> Vec<u8> {
    let mut data = Vec::new();
    rmpv::encode::write_value(&mut data, &value).unwrap();
    data
}

pub fn fields(kind: &str, id: u64, seq: u64, payload: &[u8]) -> Vec<(Value, Value)> {
    vec![
        ("payload".into(), Value::Binary(payload.to_vec())),
        ("type".into(), kind.into()),
        ("seq".into(), seq.into()),
        ("id".into(), id.into()),
    ]
}

pub fn envelope(kind: &str, id: u64, seq: u64, last: Option<bool>, payload: &[u8]) -> Vec<u8> {
    let mut frame = fields(kind, id, seq, payload);
    if let Some(last) = last {
        frame.push(("last".into(), last.into()));
    }
    pack(Value::Map(frame))
}
