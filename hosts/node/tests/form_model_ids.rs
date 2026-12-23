//! Short references at the forms: where the type of a verb's form holds an id or a place, a call may write the reference
//! a model was shown, and the answer made for a model shows it again. Words that only spell a reference or an id stay.

use core_base::Id;
use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{Declaration, VerbDecl, Version};
use core_rows::document;
use core_rows::memory::{ClaimId, RecordBody, Source, TABLE_RECORD, Writer, WriterClass};
use core_rows::scope::{Axis, Location, Moment, Place};
use core_rows::store::{KindDecl, Shape, Stamp};
use host_node::forms::Forms;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

const NEST: Name = Name::new("fixids.nest");
const ROWS: Name = Name::new("fixids.rows");
const END: Name = Name::new("fixids.end");
const NOTE: Name = Name::new("fixids.note");
const PLAIN: Name = Name::new("fixids.plain");

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
struct Clear(Id);

#[derive(Serialize, Deserialize)]
enum Choice {
    Nothing,
    One(Id),
    Pair(Id, String),
    Named { id: ClaimId, word: String },
}

/// Ids and places in every kind of slot, beside words and bytes that only look like one.
#[derive(Serialize, Deserialize)]
struct Nest {
    maybe: Option<Id>,
    clear: Clear,
    choices: Vec<Choice>,
    by_id: BTreeMap<ClaimId, BTreeMap<String, Vec<Id>>>,
    by_number: BTreeMap<u32, Option<ClaimId>>,
    words: BTreeMap<String, String>,
    bytes: Vec<u8>,
    at: Place,
    sits: Location,
}

/// A row as an answer shows it.
#[derive(Serialize, Deserialize)]
struct Seen {
    kind: Name,
    place: Place,
    stamp: Stamp,
    #[serde(with = "core_rows::form::bytes")]
    body: Vec<u8>,
}

/// Two shapes in JSON with no word to tell them, so serde keeps the JSON aside and tries each.
#[derive(Serialize)]
struct End {
    refs: Vec<Id>,
    pin: document::Version,
    at: Option<Place>,
}

impl<'de> Deserialize<'de> for End {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<End, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Text {
            Full(Vec<Id>, document::Version, Option<Place>),
            Plain { refs: Vec<Id> },
        }
        let (refs, pin, at) = match Text::deserialize(from)? {
            Text::Full(refs, pin, at) => (refs, pin, at),
            Text::Plain { refs } => (refs, document::Version::default(), None),
        };
        Ok(End { refs, pin, at })
    }
}

fn walk(forms: &mut Forms) {
    forms.form::<Nest>(NEST);
    forms.form::<Vec<Seen>>(ROWS);
    forms.form::<End>(END);
}

/// The `n`th id: `m1` to `m9` name the first nine, and nothing names the others.
fn id(n: u8) -> Id {
    let mut bytes = [n; 33];
    bytes[0] = 1;
    Id::from_stored(&bytes).unwrap()
}

/// The `n`th place: `sp1` to `sp9` name the first nine.
fn place(n: u8) -> Place {
    let project = Axis::One(id(n));
    Place {
        project,
        ..Place::whole_world(id(1))
    }
}

fn number(text: &str, head: &str) -> Option<u8> {
    let n = text.strip_prefix(head)?.parse().ok()?;
    (1..=9).contains(&n).then_some(n)
}

/// Forms whose models are shown ids by their numbers and, with `places`, places too.
fn forms(places: bool) -> Forms {
    let core = core_gate::tables::core_decl().unwrap();
    let mut decl = Declaration::new(Name::new("fixids"), Version::new(1, 0, 0));
    let verbs = [NEST, ROWS, END].map(|form| VerbDecl::read(form.clone(), form.clone(), form));
    decl.verbs = verbs.into();
    decl.kinds = vec![
        KindDecl::new(NOTE, TABLE_RECORD, Shape::Record),
        KindDecl::new(PLAIN, Name::new("fixids.table"), Shape::Table),
    ];
    let shown = |id: Id| {
        (1..=9)
            .find(|n| id == self::id(*n))
            .map(|n| format!("m{n}"))
    };
    let known = |text: &str| number(text, "m").map(id);
    let forms = Forms::of(&core, &[decl], &[walk]).with_model_ids(Arc::new(known), Arc::new(shown));
    if !places {
        return forms;
    }
    let shown = |at: Place| (1..=9).find(|n| place(*n) == at).map(|n| format!("sp{n}"));
    let known = |text: &str| number(text, "sp").map(place);
    forms.with_model_places(Arc::new(known), Arc::new(shown))
}

fn bytes_of(typed: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(typed).unwrap()
}

/// The bytes the forms make of `call`, by each of the two ways a call comes in, or why they refuse it.
fn taken(forms: &Forms, verb: &Name, call: &Value) -> Result<Vec<u8>, String> {
    let typed = forms.args(verb, &call.to_string(), None).unwrap();
    assert_eq!(typed, forms.rpc_request_bytes(verb, call.clone()).unwrap());
    typed.map_err(|refused| refused.why)
}

fn nest() -> Nest {
    let pair = Choice::Pair(id(40), "m6".into());
    let (named, word) = (ClaimId(id(7)), id(7).to_hex());
    let named = Choice::Named { id: named, word };
    let entries = BTreeMap::from([("m8".into(), vec![id(8), id(41)])]);
    Nest {
        maybe: Some(id(3)),
        clear: Clear(id(5)),
        choices: vec![Choice::Nothing, Choice::One(id(6)), pair, named],
        by_id: BTreeMap::from([(ClaimId(id(8)), entries), (ClaimId(id(9)), BTreeMap::new())]),
        by_number: BTreeMap::from([(7, Some(ClaimId(id(1)))), (8, None)]),
        words: BTreeMap::from([("m1".into(), "m1".into()), (id(2).to_hex(), "sp2".into())]),
        bytes: id(1).to_stored().to_vec(),
        at: place(2),
        sits: Location::At(place(40)),
    }
}

/// The answer for a model shows a reference in each slot of an id and in no other; taken back it is the same call. An id
/// may stand as its hex or its 33 numbers beside references, and before places have references they show those of their ids.
#[test]
fn an_id_written_as_its_33_numbers_is_taken_beside_a_reference() {
    let (typed, forms) = (bytes_of(&nest()), forms(true));
    let mut short = forms.model_output(&NEST, &typed).unwrap();
    let hex = |n| id(n).to_hex();
    let far = json!({"world": "m1", "facet": "Whole", "relationship": "Whole", "project": {"One": hex(40)}});
    let expected = json!({
        "maybe": "m3",
        "clear": "m5",
        "choices": ["Nothing", {"One": "m6"}, {"Pair": [hex(40), "m6"]}, {"Named": {"id": "m7", "word": hex(7)}}],
        "by_id": {"m8": {"m8": ["m8", hex(41)]}, "m9": {}},
        "by_number": {"7": "m1", "8": null},
        "words": {"m1": "m1", (hex(2)): "sp2"},
        "bytes": id(1).to_stored().to_vec(),
        "at": "sp2",
        "sits": {"At": far},
    });
    assert_eq!(short, expected);
    assert_eq!(taken(&forms, &NEST, &short).as_ref(), Ok(&typed));
    short["maybe"] = json!(id(3).to_stored().to_vec());
    short["clear"] = json!(hex(5));
    assert_eq!(taken(&forms, &NEST, &short).as_ref(), Ok(&typed));

    let forms = self::forms(false);
    let short = forms.model_output(&NEST, &typed).unwrap();
    let near =
        json!({"world": "m1", "facet": "Whole", "relationship": "Whole", "project": {"One": "m2"}});
    assert_eq!(short["at"], near);
    assert_eq!(taken(&forms, &NEST, &short), Ok(typed));
}

/// A reference nobody knows, and one of another machine, are named at their field; so are two spellings of one key.
#[test]
fn an_unknown_and_a_foreign_reference_are_named_at_their_field() {
    let forms = forms(true);
    let call = forms.model_output(&NEST, &bytes_of(&nest())).unwrap();
    for (field, of) in [("maybe", "m"), ("clear", "m"), ("at", "sp")] {
        for text in [
            format!("{of}99"),
            format!("laptop:{of}1"),
            format!("{of}1@laptop"),
        ] {
            let mut call = call.clone();
            call[field] = json!(text);
            let why = format!("the field {field}: unknown reference `{text}`");
            assert_eq!(taken(&forms, &NEST, &call), Err(why));
        }
    }
    let mut twice = call.clone();
    twice["choices"][1] = json!({"One": "sp1"});
    let why = taken(&forms, &NEST, &twice).unwrap_err();
    assert!(
        why.starts_with("the field choices[1].One: unknown reference"),
        "{why}"
    );
    let mut twice = call;
    twice["by_id"] = json!({"m8": {}, (id(8).to_hex()): {}});
    let why = taken(&forms, &NEST, &twice).unwrap_err();
    assert!(why.starts_with("the field by_id: "), "{why}");
}

/// No entry of a map is lost where a host would show two ids by one reference.
#[test]
fn no_entry_of_a_map_is_lost_to_two_spellings_of_one_id() {
    let one = |_| Some("m1".to_owned());
    let forms = forms(true).with_model_ids(Arc::new(|_| Some(id(1))), Arc::new(one));
    let short = forms.model_output(&NEST, &bytes_of(&nest())).unwrap();
    assert_eq!(short["by_id"].as_object().unwrap().len(), 2);
}

/// A row opens for its kind and shows references; a body that does not open is shown as its bytes.
#[test]
fn an_opened_row_shows_references_and_a_body_that_does_not_open_tells_no_lookup_of_its_ids() {
    let (writer, class) = (id(6), WriterClass::Agent);
    let body = bytes_of(&RecordBody {
        text: "m6".into(),
        fields: BTreeMap::from([("by".into(), id(6).to_hex())]),
        writer: Writer { id: writer, class },
        source: Source::Observed,
        level: 0,
        occurred: None,
    });
    let longer = [&body[..], &[0]].concat();
    let (who, when, basis, machine) = (id(1), Moment(7), id(50), id(3));
    let stamp = Stamp {
        who,
        when,
        basis,
        machine,
    };
    let rows = [(NOTE, &body), (PLAIN, &body), (NOTE, &longer)];
    let rows = rows.map(|(kind, body)| Seen {
        kind,
        place: place(2),
        stamp,
        body: body.clone(),
    });
    let (forms, rows) = (forms(true), bytes_of(&Vec::from(rows)));
    let short = forms.model_output(&ROWS, &rows).unwrap();
    let open = json!({
        "text": "m6", "fields": {"by": id(6).to_hex()}, "writer": {"id": "m6", "class": "Agent"},
        "source": "Observed", "level": 0,
    });
    for (n, body) in [open, json!(body), json!(longer)].iter().enumerate() {
        assert_eq!(
            (&short[n]["body"], &short[n]["place"]),
            (body, &json!("sp2"))
        );
    }
    let whole = forms.output(&ROWS, &rows).unwrap();
    assert_eq!(
        (&whole[0]["body"]["writer"]["id"], &whole[0]["place"]),
        (&json!(id(6)), &json!(place(2)))
    );
}

/// Where the form keeps the JSON aside and reads it itself, references are taken in either of its shapes.
#[test]
fn a_part_the_form_reads_by_itself_takes_references_too() {
    let forms = forms(true);
    let end = |pin, at| {
        bytes_of(&End {
            refs: vec![id(1), id(2)],
            pin,
            at,
        })
    };
    let full = end(
        document::Version::of([document::OpId(id(5))]),
        Some(place(4)),
    );
    assert_eq!(
        taken(&forms, &END, &json!([["m1", "m2"], "m5", "sp4"])),
        Ok(full)
    );
    let plain = end(document::Version::default(), None);
    assert_eq!(
        taken(&forms, &END, &json!({"refs": ["m1", "m2"]})),
        Ok(plain)
    );
    for (call, why) in [
        (
            json!([["m1"], "m55", "sp4"]),
            "the field [1]: unknown reference `m55`",
        ),
        (
            json!({"refs": ["m1", "m33"]}),
            "the field refs[1]: unknown reference `m33`",
        ),
    ] {
        assert_eq!(taken(&forms, &END, &call), Err(why.into()));
    }
}
