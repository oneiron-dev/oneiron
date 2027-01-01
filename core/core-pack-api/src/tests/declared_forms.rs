//! ARCH-0053. Top-level forms are a set. Inside each shape, position carries meaning.

use super::{SENT, WIRE, WIRE_SEND, golden_declaration, n};
use crate::{
    Declaration, FORM_DEPTH_LIMIT, FieldDecl, FormDecl, FormShape, FormShape::*, PortOperation,
    Reach, Version, words,
};
use core_base::register::Name;
use serde_json::json;

const STATUS: Name = Name::new("mail.wire.status");

fn fields<const N: usize>(named: [(&str, FormShape); N]) -> Vec<FieldDecl> {
    named.map(|(name, shape)| FieldDecl { name: name.into(), shape }).into()
}

fn optional(shape: FormShape) -> FormShape {
    Optional(Box::new(shape))
}

fn list(shape: FormShape) -> FormShape {
    List(Box::new(shape))
}

fn map(key: FormShape, value: FormShape) -> FormShape {
    Map { key: Box::new(key), value: Box::new(value) }
}

fn query() -> FormShape {
    Record(fields([("words", Text), ("limit", optional(U32))]))
}

fn sent() -> FormShape {
    OneOf(fields([("Taken", Bytes), ("Refused", Text), ("Unknown", Nothing)]))
}

fn with_forms() -> Declaration {
    let mut decl = golden_declaration();
    let status = PortOperation::new(STATUS, Reach::ReadOutside, n("mail.asked"), n("mail.status"));
    decl.ports_offered[0].operations.push(status);
    let message = Record(fields([("subject", Text), ("from", Text), ("at", U64)]));
    decl.forms = [
        ("mail.query", query()),
        ("mail.hits", list(Form(n("mail.message")))),
        ("mail.message", message),
        ("mail.request", Bytes),
        ("mail.sent", sent()),
        ("mail.asked", U32),
        ("mail.status", Tuple(vec![U64, Bool])),
    ].map(|(name, shape)| FormDecl { name: n(name), shape }).into();
    decl
}

fn one_form(shape: FormShape) -> Declaration {
    let mut decl = Declaration::new(n("mail"), Version::new(1, 0, 0));
    decl.forms.push(FormDecl { name: n("mail.draft"), shape });
    decl
}

#[test]
fn verbs_ports_and_operations_resolve_forms_under_their_pin() {
    let mut decl = with_forms();
    let pin = decl.content_hash();
    let read = Declaration::decode_pinned(&decl.encode(), &pin).unwrap();
    assert_eq!(read, decl.canonical());
    let find = read.verbs.iter().find(|v| v.name == n("mail.find")).unwrap();
    let port = read.ports_offered.iter().find(|p| p.name == WIRE).unwrap();
    let send = port.operation(&WIRE_SEND).unwrap();
    let status = port.operation(&STATUS).unwrap();
    for (name, shape) in [
        (&find.input, query()),
        (&find.output, list(Form(n("mail.message")))),
        (&port.input, Bytes),
        (&port.output, sent()),
        (&send.request, Bytes),
        (&send.answer, sent()),
        (&status.request, U32),
        (&status.answer, Tuple(vec![U64, Bool])),
    ] {
        assert_eq!(read.form(name).unwrap().shape, shape, "{name}");
    }
    assert_eq!(read.forms.iter().filter(|f| f.name == SENT).count(), 1);
    assert_eq!(read.form(&n("mail.outcome")), None);

    decl.forms.iter_mut().find(|f| f.name == find.output).unwrap().shape = list(Text);
    assert_eq!(decl.form(&find.input), read.form(&find.input));
    assert_ne!(decl.content_hash(), pin);
    let err = Declaration::decode_pinned(&decl.encode(), &pin).unwrap_err();
    assert_eq!(err.word, words::DECLARATION_UNREADABLE);
}

#[test]
fn only_top_level_forms_are_sorted() {
    let mut decl = with_forms();
    let (bytes, pin) = (decl.encode(), decl.pin());
    for _ in 0..decl.forms.len() {
        decl.forms.rotate_left(1);
        for _ in 0..2 {
            decl.forms.reverse();
            assert_eq!(decl.encode(), bytes);
            assert_eq!(decl.pin(), pin);
        }
    }
    let mut unordered = decl.canonical();
    assert!(unordered.forms.is_sorted_by_key(|f| f.name.clone()));
    unordered.forms.swap(0, 1);
    let loose = core_rows::form::encode(&unordered).unwrap();
    assert_eq!(Declaration::decode(&loose).unwrap_err().word, words::DECLARATION_UNREADABLE);

    let first = fields([("to", Text), ("body", Bytes)]);
    let second = fields([("body", Bytes), ("to", Text)]);
    for (a, b) in [
        (Record(first.clone()), Record(second.clone())),
        (OneOf(first), OneOf(second)),
        (Tuple(vec![Text, Bool]), Tuple(vec![Bool, Text])),
    ] {
        let pair = [one_form(a), one_form(b)];
        assert_ne!(pair[0].pin(), pair[1].pin());
        for decl in pair {
            assert_eq!(Declaration::decode(&decl.encode()), Ok(decl));
        }
    }
}

#[test]
fn a_form_is_written_in_these_words() {
    let one = || fields([("f", Text)]);
    for (shape, written) in [
        (Nothing, json!("nothing")),
        (Bool, json!("bool")),
        (U8, json!("u8")),
        (U16, json!("u16")),
        (U32, json!("u32")),
        (U64, json!("u64")),
        (U128, json!("u128")),
        (I8, json!("i8")),
        (I16, json!("i16")),
        (I32, json!("i32")),
        (I64, json!("i64")),
        (I128, json!("i128")),
        (F32, json!("f32")),
        (F64, json!("f64")),
        (Text, json!("text")),
        (Bytes, json!("bytes")),
        (optional(Text), json!({"optional": "text"})),
        (list(Text), json!({"list": "text"})),
        (map(Text, U8), json!({"map": {"key": "text", "value": "u8"}})),
        (Tuple(vec![U8, Text]), json!({"tuple": ["u8", "text"]})),
        (Record(one()), json!({"record": [{"name": "f", "shape": "text"}]})),
        (OneOf(one()), json!({"one_of": [{"name": "f", "shape": "text"}]})),
        (Form(n("mail.message")), json!({"form": "mail.message"})),
    ] {
        let decl = one_form(shape);
        let said = serde_json::to_value(&decl).unwrap();
        assert_eq!(said["forms"], json!([{"name": "mail.draft", "shape": written}]));
        assert_eq!(Declaration::decode(&decl.encode()), Ok(decl));
    }
}

#[test]
fn a_shape_nested_past_the_limit_is_refused_and_ends_no_process() {
    let ways: [fn(FormShape) -> FormShape; 7] = [
        optional,
        list,
        |inner| map(inner, Text),
        |inner| map(Text, inner),
        |inner| Tuple(vec![Text, inner]),
        |inner| Record(fields([("f", inner)])),
        |inner| OneOf(fields([("C", inner)])),
    ];
    let refuse = |bytes: &[u8]| {
        assert_eq!(Declaration::decode(bytes).unwrap_err().word, words::DECLARATION_UNREADABLE);
    };
    for within in ways {
        let nested = |levels| one_form((1..levels).fold(Text, |inner, _| within(inner)));
        refuse(&nested(FORM_DEPTH_LIMIT + 1).encode());
        let limit = nested(FORM_DEPTH_LIMIT);
        assert_eq!(Declaration::decode(&limit.encode()), Ok(limit));
    }
    let level = b"\x81\xa8optional";
    let bytes = one_form(optional(Text)).encode();
    let at = bytes.windows(level.len()).position(|w| w == level).unwrap();
    refuse(&[&bytes[..at], &level.repeat(500_000), &bytes[at..]].concat());
    assert!(Declaration::decode(&bytes).is_ok());
}
