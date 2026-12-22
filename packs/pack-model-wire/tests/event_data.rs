use pack_model_wire::wire_common::{EventData, EventRecord};
use proptest::prelude::*;

fn record(event: Option<&str>, data: &str) -> EventRecord {
    EventRecord {
        event: event.map(str::to_owned),
        data: data.to_owned(),
    }
}

fn read<'a>(chunks: impl IntoIterator<Item = &'a [u8]>) -> Vec<EventRecord> {
    let mut stream = EventData::new();
    let records = chunks
        .into_iter()
        .flat_map(|chunk| stream.push(chunk))
        .map(Result::unwrap)
        .collect();
    stream.finish().unwrap();
    records
}

#[test]
fn records_are_the_same_whole_bytewise_and_at_every_split() {
    let bytes = concat!(
        "\u{feff}data: café\r\n",
        "event: old\r: data: ignored\n",
        "event:  返信\r\n",
        "id: 17\nretry: 400\runknown: value\n",
        "data:  🍐: fruit \r\n\r\n",
        "data:[DONE]\n\n",
        "event: no data\r\r",
        ": keepalive\n\n",
        "data:\r\r",
        "data\ndata:\t\u{feff}text\ndata: \n\n",
    )
    .as_bytes();
    let expected = [
        record(Some(" 返信"), "café\n 🍐: fruit "),
        record(None, "[DONE]"),
        record(None, ""),
        record(None, "\n\t\u{feff}text\n"),
    ];
    assert_eq!(read([bytes]), expected);
    assert_eq!(read(bytes.chunks(1)), expected);
    for split in 0..=bytes.len() {
        assert_eq!(
            read([&bytes[..split], &bytes[split..]]),
            expected,
            "{split}"
        );
    }
}

#[test]
fn a_blank_line_dispatches_immediately_and_a_split_crlf_counts_once() {
    let mut stream = EventData::default();
    assert!(stream.push(b"data: one\r").is_empty());
    assert!(stream.push(b"\n").is_empty());
    assert_eq!(stream.push(b"\r"), [Ok(record(None, "one"))]);
    assert!(stream.push(b"\n").is_empty());
    assert!(stream.push(b"data: two\n").is_empty());
    assert_eq!(stream.push(b"\n"), [Ok(record(None, "two"))]);
    stream.finish().unwrap();
}

#[test]
fn only_the_first_bom_is_stripped() {
    let bom = "\u{feff}";
    assert!(read([bom.as_bytes()]).is_empty());
    let text = format!("{bom}{bom}data: ignored\n{bom}data: ignored\nevent:{bom}x\ndata:{bom}\n\n");
    assert_eq!(
        read(text.as_bytes().chunks(1)),
        [record(Some("\u{feff}x"), bom)]
    );
}

proptest! {
    #[test]
    fn data_lines_round_trip_at_any_chunk_width(
        lines in prop::collection::vec("[^\r\n]{0,16}", 1..6),
        width in 1usize..32,
    ) {
        let text = format!("data: {}\r\n\r\n", lines.join("\r\ndata: "));
        let records = read(text.as_bytes().chunks(width));
        prop_assert_eq!(records, [record(None, &lines.join("\n"))]);
    }
}
