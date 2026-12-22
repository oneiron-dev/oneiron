//! The shapes a declaration states for the forms its offers name (ARCH-0053): each is found by the name the offer
//! says, moves the pin, and has one order; what stands inside a form keeps its place; and a declaration that names no
//! form is byte for byte the one it was.

use super::{
    GOLDEN_DECLARATION_HASH, GOLDEN_DECLARATION_V1, SENT, WIRE, WIRE_SEND, golden_declaration, n,
};
use crate::{
    ContentHash, Declaration, FORM_DEPTH_LIMIT, FieldDecl, FormDecl, FormShape, PortOperation,
    Reach, Version, words,
};
use core_base::hex;
use core_base::register::Name;
use serde_json::json;

const STATUS: Name = Name::new("mail.wire.status");

fn list(item: FormShape) -> FormShape {
    FormShape::List(Box::new(item))
}

fn optional(value: FormShape) -> FormShape {
    FormShape::Optional(Box::new(value))
}

fn map(key: FormShape, value: FormShape) -> FormShape {
    FormShape::Map {
        key: Box::new(key),
        value: Box::new(value),
    }
}

fn fields<const N: usize>(named: [(&str, FormShape); N]) -> Vec<FieldDecl> {
    let field = |(name, shape): (&str, FormShape)| FieldDecl {
        name: name.into(),
        shape,
    };
    named.map(field).into()
}

fn query() -> FormShape {
    FormShape::Record(fields([
        ("words", FormShape::Text),
        ("limit", optional(FormShape::U32)),
    ]))
}

/// The answer of a send, said by the whole port and by its operation: one form.
fn sent() -> FormShape {
    FormShape::OneOf(fields([
        ("Taken", FormShape::Bytes),
        ("Refused", FormShape::Text),
        ("Unknown", FormShape::Nothing),
    ]))
}

/// The golden declaration, whose port has one more operation, with the shapes of its forms; `mail.outcome` is left a
/// name.
fn with_forms() -> Declaration {
    let mut decl = golden_declaration();
    let status = PortOperation::new(
        STATUS,
        Reach::ReadOutside,
        n("mail.asked"),
        n("mail.status"),
    );
    decl.ports_offered[0].operations.push(status);
    let message = fields([
        ("subject", FormShape::Text),
        ("from", FormShape::Text),
        ("at", FormShape::U64),
    ]);
    let forms = [
        ("mail.query", query()),
        ("mail.hits", list(FormShape::Form(n("mail.message")))),
        ("mail.message", FormShape::Record(message)),
        ("mail.request", FormShape::Bytes),
        ("mail.sent", sent()),
        ("mail.asked", FormShape::U32),
        (
            "mail.status",
            FormShape::Tuple(vec![FormShape::U64, FormShape::Bool]),
        ),
    ];
    decl.forms = forms
        .map(|(name, shape)| FormDecl {
            name: n(name),
            shape,
        })
        .into();
    decl
}

/// A declaration of the mail pack that names one form.
fn one_form(shape: FormShape) -> Declaration {
    let mut decl = Declaration::new(n("mail"), Version::new(1, 0, 0));
    decl.forms = vec![FormDecl {
        name: n("mail.draft"),
        shape,
    }];
    decl
}

/// Both ways of a verb, a whole port and both ways of its operations each find the shape of the form they name in
/// the declaration as it is stored and read back, one form for a name two offers say. Another shape for one output,
/// and nothing else, is another declaration.
#[test]
fn each_offer_finds_the_shape_of_what_it_takes_and_gives_and_an_output_alone_moves_the_pin() {
    let decl = with_forms();
    let pin = decl.content_hash();
    let read = Declaration::decode_pinned(&decl.encode(), &pin).expect("reads under its own pin");
    assert_eq!(read, decl.canonical());

    let find = read
        .verbs
        .iter()
        .find(|v| v.name == n("mail.find"))
        .unwrap();
    let port = read.ports_offered.iter().find(|p| p.name == WIRE).unwrap();
    let (send, status) = (
        port.operation(&WIRE_SEND).unwrap(),
        port.operation(&STATUS).unwrap(),
    );
    let message = FormShape::Form(n("mail.message"));
    let status_answer = FormShape::Tuple(vec![FormShape::U64, FormShape::Bool]);
    for (offer, form, shape) in [
        ("the input of a verb", &find.input, query()),
        ("the output of a verb", &find.output, list(message)),
        ("the input of a whole port", &port.input, FormShape::Bytes),
        ("the output of a whole port", &port.output, sent()),
        (
            "the request of an operation",
            &status.request,
            FormShape::U32,
        ),
        ("the answer of an operation", &status.answer, status_answer),
        (
            "a request that is the port's own input",
            &send.request,
            FormShape::Bytes,
        ),
        (
            "an answer that is the port's own output",
            &send.answer,
            sent(),
        ),
    ] {
        assert_eq!(
            read.form(form).map(|f| &f.shape),
            Some(&shape),
            "{offer}, {form}"
        );
    }
    assert_eq!(
        read.forms.iter().filter(|f| f.name == SENT).count(),
        1,
        "shared, declared once"
    );
    assert_eq!(
        read.form(&n("mail.outcome")),
        None,
        "named by a verb, and still a name alone"
    );

    let mut other = decl.clone();
    let output = other
        .forms
        .iter_mut()
        .find(|f| f.name == find.output)
        .unwrap();
    output.shape = list(FormShape::Text);
    assert_eq!(
        other.form(&find.input),
        decl.form(&find.input),
        "the input says what it said"
    );
    assert_ne!(
        other.content_hash(),
        pin,
        "the output's shape is in the pin"
    );
    let refused = Declaration::decode_pinned(&other.encode(), &pin).unwrap_err();
    assert_eq!(
        refused.word,
        words::DECLARATION_UNREADABLE,
        "the old pin does not open it"
    );
}

/// The forms are a set: added in any order, they are one run of bytes and one pin, and bytes that hold them in
/// another order are not the declaration's form. The places inside a form are no set: they stay as declared, sorted
/// by nothing, and two of them the other way round are another shape.
#[test]
fn the_order_forms_are_added_in_changes_nothing_and_each_place_inside_a_form_is_kept() {
    let decl = with_forms();
    let (bytes, pin) = (decl.encode(), decl.pin());
    let mut added = decl.clone();
    for _ in 0..decl.forms.len() {
        added.forms.rotate_left(1);
        assert_eq!((added.encode(), added.pin()), (bytes.clone(), pin.clone()));
        let mut backwards = added.clone();
        backwards.forms.reverse();
        assert_eq!(
            (backwards.encode(), backwards.pin()),
            (bytes.clone(), pin.clone())
        );
    }
    let mut out_of_order = decl.canonical();
    assert!(
        out_of_order.forms.is_sorted_by_key(|f| f.name.clone()),
        "one order, by name"
    );
    out_of_order.forms.swap(0, 1);
    let loose = core_rows::form::encode(&out_of_order).unwrap();
    assert_eq!(
        Declaration::decode(&loose).unwrap_err().word,
        words::DECLARATION_UNREADABLE
    );

    let places = || fields([("to", FormShape::Text), ("body", FormShape::Bytes)]);
    let turned = || places().into_iter().rev().collect::<Vec<_>>();
    let (text, flag) = (FormShape::Text, FormShape::Bool);
    for (declared, other_way) in [
        (FormShape::Record(places()), FormShape::Record(turned())),
        (FormShape::OneOf(places()), FormShape::OneOf(turned())),
        (
            FormShape::Tuple(vec![text.clone(), flag.clone()]),
            FormShape::Tuple(vec![flag, text]),
        ),
    ] {
        let (one, other) = (one_form(declared.clone()), one_form(other_way.clone()));
        for (decl, shape) in [(&one, &declared), (&other, &other_way)] {
            let read = Declaration::decode(&decl.encode()).unwrap();
            assert_eq!(
                &read.forms[0].shape, shape,
                "each place is where it was declared"
            );
        }
        assert_ne!(
            one.pin(),
            other.pin(),
            "another order inside a form is another form"
        );
    }
}

/// Bytes frozen before this item existed read back under their frozen pin, name no form, and are written again byte
/// for byte with the same pin; forms that are declared and taken back leave nothing behind.
#[test]
fn a_declaration_that_names_no_form_keeps_the_bytes_and_the_pin_it_had_before_the_item_existed() {
    let frozen = hex::decode_vec(GOLDEN_DECLARATION_V1).unwrap();
    let pin = ContentHash(hex::decode::<32>(GOLDEN_DECLARATION_HASH).unwrap());
    let read = Declaration::decode_pinned(&frozen, &pin).expect("the old bytes read");
    assert_eq!(read.forms, Vec::new());
    assert_eq!(
        hex::encode(&read.encode()),
        GOLDEN_DECLARATION_V1,
        "written again as they were"
    );
    assert_eq!(read.content_hash(), pin);

    let mut changed = read.clone();
    changed.forms = with_forms().forms;
    assert_ne!(changed.content_hash(), pin);
    changed.forms.clear();
    assert_eq!((changed.encode(), changed.content_hash()), (frozen, pin));
}

/// The words a form is written in, in a PACK.md as in the stored bytes. Another spelling of one of them would move
/// the pin of every pack that declares a form.
#[test]
fn a_form_is_written_in_these_words() {
    let one = || fields([("f", FormShape::Text)]);
    for (shape, written) in [
        (FormShape::Nothing, json!("nothing")),
        (FormShape::Bool, json!("bool")),
        (FormShape::U8, json!("u8")),
        (FormShape::U16, json!("u16")),
        (FormShape::U32, json!("u32")),
        (FormShape::U64, json!("u64")),
        (FormShape::U128, json!("u128")),
        (FormShape::I8, json!("i8")),
        (FormShape::I16, json!("i16")),
        (FormShape::I32, json!("i32")),
        (FormShape::I64, json!("i64")),
        (FormShape::I128, json!("i128")),
        (FormShape::F32, json!("f32")),
        (FormShape::F64, json!("f64")),
        (FormShape::Text, json!("text")),
        (FormShape::Bytes, json!("bytes")),
        (optional(FormShape::Text), json!({"optional": "text"})),
        (list(FormShape::Text), json!({"list": "text"})),
        (
            map(FormShape::Text, FormShape::U8),
            json!({"map": {"key": "text", "value": "u8"}}),
        ),
        (
            FormShape::Tuple(vec![FormShape::U8, FormShape::Text]),
            json!({"tuple": ["u8", "text"]}),
        ),
        (
            FormShape::Record(one()),
            json!({"record": [{"name": "f", "shape": "text"}]}),
        ),
        (
            FormShape::OneOf(one()),
            json!({"one_of": [{"name": "f", "shape": "text"}]}),
        ),
        (
            FormShape::Form(n("mail.message")),
            json!({"form": "mail.message"}),
        ),
    ] {
        let decl = one_form(shape);
        let said = serde_json::to_value(&decl).unwrap();
        assert_eq!(
            said["forms"],
            json!([{"name": "mail.draft", "shape": written}])
        );
        assert_eq!(Declaration::decode(&decl.encode()), Ok(decl));
    }
}

/// A stranger's pack comes with its declaration as bytes. A shape is read to the limit by every way one shape stands
/// in another, and one level past it is refused; bytes far past it are refused too and end no process, and the read
/// after a refused one is whole.
#[test]
fn a_shape_nested_past_the_limit_is_refused_and_ends_no_process() {
    let ways: [&dyn Fn(FormShape) -> FormShape; 7] = [
        &optional,
        &list,
        &|inner| map(inner, FormShape::Text),
        &|inner| map(FormShape::Text, inner),
        &|inner| FormShape::Tuple(vec![FormShape::Text, inner]),
        &|inner| FormShape::Record(fields([("f", inner)])),
        &|inner| FormShape::OneOf(fields([("C", inner)])),
    ];
    for (way, within) in ways.iter().enumerate() {
        let nested = |levels| one_form((1..levels).fold(FormShape::Text, |inner, _| within(inner)));
        let (at_the_limit, past_it) = (nested(FORM_DEPTH_LIMIT), nested(FORM_DEPTH_LIMIT + 1));
        let refused = Declaration::decode(&past_it.encode()).expect_err("one level too deep");
        assert_eq!(
            refused.word,
            words::DECLARATION_UNREADABLE,
            "way {way}: {refused}"
        );
        assert_eq!(
            Declaration::decode(&at_the_limit.encode()),
            Ok(at_the_limit),
            "way {way}"
        );
    }
    let level = b"\x81\xa8optional".as_slice();
    let bytes = one_form(optional(FormShape::Text)).encode();
    let at = bytes
        .windows(level.len())
        .position(|w| w == level)
        .expect("the one level");
    let deep = [&bytes[..at], &level.repeat(500_000), &bytes[at..]].concat();
    assert_eq!(
        Declaration::decode(&deep).unwrap_err().word,
        words::DECLARATION_UNREADABLE
    );
    assert!(
        Declaration::decode(&bytes).is_ok(),
        "the next read is whole"
    );
}
