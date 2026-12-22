//! Short references at the forms (row forms-round-trip-vault-ids): where the type of a verb's form holds an id or a
//! place, a call may write the reference a model was shown, and the answer made for a model shows it again. The bytes
//! and the whole answer stay as they were, and so do words that only spell a reference or an id.

use core_base::Id;
use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{Declaration, VerbDecl, Version};
use core_rows::document;
use core_rows::memory::{ClaimId, RecordBody, Source, TABLE_RECORD, Writer, WriterClass};
use core_rows::scope::{Axis, Location, Moment, Place};
use core_rows::store::{KindDecl, Shape, Stamp};
use core_secret::PublicKey;
use host_node::forms::{Forms, NotTheForm, WalkForms};
use proptest::prelude::*;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const CITE: Name = Name::new("fixids.cite");
const NEST: Name = Name::new("fixids.nest");
const PLACE: Name = Name::new("fixids.place");
const SEND: Name = Name::new("fixids.send");
const ROWS: Name = Name::new("fixids.rows");
const END: Name = Name::new("fixids.end");
const PICK: Name = Name::new("fixids.pick");
const RAW: Name = Name::new("fixids.raw");
const NOTE: Name = Name::new("fixids.note");
const PLAIN: Name = Name::new("fixids.plain");

/// A list of ids beside words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Cite {
    refs: Vec<Id>,
    caption: String,
}

/// An id inside a type that serde writes as nothing of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
struct Clear(Id);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Choice {
    Nothing,
    One(Id),
    Pair(Id, String),
    Named { id: ClaimId, word: String },
}

/// Ids in every kind of slot, each beside words or bytes that only look like one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Nest {
    maybe: Option<Id>,
    claim: ClaimId,
    clear: Clear,
    choices: Vec<Choice>,
    by_id: BTreeMap<ClaimId, BTreeMap<String, Vec<Id>>>,
    by_number: BTreeMap<u32, Option<ClaimId>>,
    words: BTreeMap<String, String>,
    bytes: Vec<u8>,
    inner: Option<Box<Nest>>,
}

mod looks {
    use super::*;

    /// A place to the eye and to serde, and none.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    pub struct Place {
        pub world: Id,
        pub facet: Axis,
        pub relationship: Axis,
        pub project: Axis,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Placed {
    at: Place,
    sits: Location,
    others: Vec<Option<Place>>,
    alike: looks::Place,
    key: PublicKey,
    caption: String,
}

/// Bytes a caller fills from its standard input, between two ids.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Send {
    from: Id,
    body: Vec<u8>,
    to: Id,
}

/// A row as an answer shows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Seen {
    kind: Name,
    place: Place,
    stamp: Stamp,
    #[serde(with = "core_rows::form::bytes")]
    body: Vec<u8>,
}

/// The end of a job, as `talk.turn.job_end` takes it: two shapes in JSON with no word to tell them, so serde keeps
/// the JSON aside and tries each.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct End {
    cite: Cite,
    pin: document::Version,
    at: Option<Place>,
}

impl<'de> Deserialize<'de> for End {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<End, D::Error> {
        #[derive(Deserialize)]
        struct Full {
            cite: Cite,
            pin: document::Version,
            at: Option<Place>,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Text {
            Full(Full),
            Plain(Cite),
        }
        let full = if from.is_human_readable() {
            match Text::deserialize(from)? {
                Text::Full(full) => full,
                Text::Plain(cite) => {
                    let (pin, at) = (document::Version::default(), None);
                    Full { cite, pin, at }
                }
            }
        } else {
            Full::deserialize(from)?
        };
        Ok(End {
            cite: full.cite,
            pin: full.pin,
            at: full.at,
        })
    }
}

/// A thing by its id, or by any words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
enum Pick {
    Counted { id: Id, count: u32 },
    Words { id: String },
}

fn walk(forms: &mut Forms) {
    forms.form::<Cite>(CITE);
    forms.form::<Nest>(NEST);
    forms.form::<Placed>(PLACE);
    forms.form::<Send>(SEND);
    forms.form::<Vec<Seen>>(ROWS);
    forms.form::<End>(END);
    forms.form::<Pick>(PICK);
    forms.bytes(RAW);
}

fn forms() -> Forms {
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let mut decl = Declaration::new(Name::new("fixids"), Version::new(1, 0, 0));
    decl.verbs = [CITE, NEST, PLACE, SEND, ROWS, END, PICK, RAW]
        .map(|form| VerbDecl::read(form.clone(), form.clone(), form))
        .into();
    decl.kinds = vec![
        KindDecl::new(NOTE, TABLE_RECORD, Shape::Record),
        KindDecl::new(PLAIN, Name::new("fixids.table"), Shape::Table),
    ];
    let walks: &[WalkForms] = &[walk];
    Forms::of(&core, &[decl], walks)
}

/// The `n`th id: `m1` to `m9` name the first nine, and nothing names the others.
fn id(n: u8) -> Id {
    let mut bytes = [n; 33];
    bytes[0] = 1;
    Id::from_stored(&bytes).expect("33 bytes of the first rule are an id")
}

fn number(text: &str, head: &str) -> Option<u8> {
    let n = text.strip_prefix(head)?.parse().ok()?;
    (1..=9).contains(&n).then_some(n)
}

/// The `n`th place: `sp1` to `sp9` name the first nine.
fn place(n: u8) -> Place {
    Place {
        project: Axis::One(id(n)),
        ..Place::whole_world(id(1))
    }
}

fn shown(id: Id) -> Option<String> {
    let n = id.to_stored()[1];
    (n <= 9).then(|| format!("m{n}"))
}

/// The forms of a host whose models are shown [`id`]s and [`place`]s by their numbers.
fn known() -> Forms {
    forms()
        .with_model_ids(Arc::new(|text| number(text, "m").map(id)), Arc::new(shown))
        .with_model_places(
            Arc::new(|text| number(text, "sp").map(place)),
            Arc::new(|at| (1..=9).find(|n| place(*n) == at).map(|n| format!("sp{n}"))),
        )
}

fn bytes_of<T: Serialize>(typed: &T) -> Vec<u8> {
    postcard::to_allocvec(typed).expect("the form as bytes")
}

/// The bytes the forms make of `call`, by each of the two ways a call comes in.
fn taken(forms: &Forms, verb: &Name, call: &Value) -> Result<Vec<u8>, NotTheForm> {
    let typed = forms
        .args(verb, &call.to_string(), None)
        .expect("a verb with a form");
    let rpc = forms
        .rpc_request_bytes(verb, call.clone())
        .expect("a typed verb");
    assert_eq!(typed, rpc, "both ways in take {call} alike");
    typed
}

/// Why the forms refuse `call`.
fn why(forms: &Forms, verb: &Name, call: &Value) -> String {
    taken(forms, verb, call)
        .expect_err("the call is refused")
        .why
}

/// One value of [`Nest`] with an id, known or not, in every slot, and words that spell each beside it.
fn nest(inner: Option<Box<Nest>>) -> Nest {
    Nest {
        maybe: Some(id(3)),
        claim: ClaimId(id(4)),
        clear: Clear(id(5)),
        choices: vec![
            Choice::Nothing,
            Choice::One(id(6)),
            Choice::Pair(id(40), "m6".into()),
            Choice::Named {
                id: ClaimId(id(7)),
                word: id(7).to_hex(),
            },
        ],
        by_id: BTreeMap::from([(
            ClaimId(id(8)),
            BTreeMap::from([("m8".into(), vec![id(8), id(9)]), (id(8).to_hex(), vec![])]),
        )]),
        by_number: BTreeMap::from([(7, Some(ClaimId(id(1)))), (8, None)]),
        words: BTreeMap::from([("m1".into(), "m1".into()), (id(2).to_hex(), "sp2".into())]),
        bytes: id(1).to_stored().to_vec(),
        inner,
    }
}

#[test]
fn an_id_written_as_its_33_numbers_is_taken_beside_a_reference() {
    let call = json!({"refs": [id(1).to_stored().to_vec(), "m2"], "caption": ""});
    let typed = Cite {
        refs: vec![id(1), id(2)],
        caption: String::new(),
    };
    assert_eq!(taken(&known(), &CITE, &call), Ok(bytes_of(&typed)));
}

fn placed() -> Placed {
    let like = place(2);
    Placed {
        at: place(2),
        sits: Location::At(place(3)),
        others: vec![None, Some(Place::whole_world(id(4))), Some(place(40))],
        alike: looks::Place {
            world: like.world,
            facet: like.facet,
            relationship: like.relationship,
            project: like.project,
        },
        key: PublicKey::from_stored(&id(1).to_stored())
            .expect("the bytes of an id are a key's too"),
        caption: "sp2".into(),
    }
}

#[test]
fn before_places_have_references_a_place_is_shown_with_those_of_its_ids() {
    let ids_only =
        forms().with_model_ids(Arc::new(|text| number(text, "m").map(id)), Arc::new(shown));
    let short = ids_only
        .model_output(&PLACE, &bytes_of(&placed()))
        .expect("the form");
    let at =
        json!({"world": "m1", "facet": "Whole", "relationship": "Whole", "project": {"One": "m2"}});
    assert_eq!(short["at"], at);
    assert_eq!(
        short["sits"],
        json!({"At": {"world": "m1", "facet": "Whole", "relationship": "Whole", "project": {"One": "m3"}}})
    );
    assert_eq!(taken(&ids_only, &PLACE, &short), Ok(bytes_of(&placed())));
}

#[test]
fn an_unknown_and_a_foreign_reference_are_named_at_their_field() {
    let forms = known();
    for text in ["m99", "sp1", "laptop:m1", "m1@laptop", "old-mac/m2"] {
        let call = json!({"refs": ["m1", text], "caption": text});
        let refused = taken(&forms, &CITE, &call).expect_err("nobody knows it");
        assert_eq!(
            refused.why,
            format!("the field refs[1]: unknown reference `{text}`")
        );
        assert_eq!((refused.verb, refused.form), (CITE, CITE));
        let (at, wants) = refused.wants.expect("what the form wants there");
        assert_eq!(
            (at.as_str(), &wants["required"]),
            ("", &json!(["refs", "caption"]))
        );
    }
    let mut call = forms
        .output(&PLACE, &bytes_of(&placed()))
        .expect("the form");
    for text in ["sp99", "laptop:sp2"] {
        call["sits"] = json!({"At": text});
        assert_eq!(
            why(&forms, &PLACE, &call),
            format!("the field sits.At: unknown reference `{text}`")
        );
    }
}

fn seen(kind: Name, body: Vec<u8>) -> Seen {
    let stamp = Stamp {
        who: id(1),
        when: Moment(7),
        basis: id(50),
        machine: id(3),
    };
    Seen {
        kind,
        place: place(2),
        stamp,
        body,
    }
}

#[test]
fn an_opened_row_shows_references_and_a_body_that_does_not_open_tells_no_lookup_of_its_ids() {
    let body = bytes_of(&RecordBody {
        text: "m6".into(),
        fields: BTreeMap::from([("by".into(), id(6).to_hex())]),
        writer: Writer {
            id: id(6),
            class: WriterClass::Agent,
        },
        source: Source::Observed,
        level: 0,
    });
    let longer = [body.clone(), vec![0]].concat();
    let rows = vec![
        seen(NOTE, body.clone()),
        seen(PLAIN, body.clone()),
        seen(NOTE, longer.clone()),
    ];
    let asked: Arc<Mutex<Vec<Id>>> = Arc::default();
    let log = asked.clone();
    let forms = known().with_model_ids(
        Arc::new(|_| None),
        Arc::new(move |id| {
            log.lock().unwrap().push(id);
            shown(id)
        }),
    );
    let short = forms
        .model_output(&ROWS, &bytes_of(&rows))
        .expect("the rows");
    let stamp = json!({"who": "m1", "when": 7, "basis": id(50), "machine": "m3"});
    let row = |kind: Name, body: Value| {
        json!({
            "kind": kind,
            "place": "sp2",
            "stamp": stamp,
            "body": body,
        })
    };
    let open = json!({
        "text": "m6",
        "fields": {"by": id(6).to_hex()},
        "writer": {"id": "m6", "class": "Agent"},
        "source": "Observed",
        "level": 0,
    });
    let hidden = [row(PLAIN, json!(body)), row(NOTE, json!(longer))];
    assert_eq!(short, json!([row(NOTE, open), hidden[0], hidden[1]]));
    // The rows that stay shut hold the same id: it is asked for once, for the one that opened.
    let asked = asked
        .lock()
        .unwrap()
        .iter()
        .filter(|asked| **asked == id(6))
        .count();
    assert_eq!(asked, 1);
    // The whole answer opens the same rows, and holds no reference.
    let whole = forms.output(&ROWS, &bytes_of(&rows)).expect("the rows");
    assert_eq!(whole[0]["body"]["writer"]["id"], json!(id(6)));
    assert_eq!(whole[1]["body"], json!(body));
    assert_eq!(whole[0]["place"], json!(place(2)));
}

#[test]
fn a_part_the_form_reads_by_itself_takes_references_too() {
    let forms = known();
    let typed = End {
        cite: Cite {
            refs: vec![id(1), id(2), id(1)],
            caption: "m1".into(),
        },
        pin: document::Version::of([document::OpId(id(5))]),
        at: Some(place(4)),
    };
    let refs = json!({"refs": ["m1", "m2", "m1"], "caption": "m1"});
    let call = json!({"cite": refs, "pin": "m5", "at": "sp4"});
    assert_eq!(taken(&forms, &END, &call), Ok(bytes_of(&typed)));
    let short = json!({"cite": refs, "pin": {"heads": ["m5"]}, "at": "sp4"});
    assert_eq!(
        forms.model_output(&END, &bytes_of(&typed)),
        Some(short.clone())
    );
    assert_eq!(taken(&forms, &END, &short), Ok(bytes_of(&typed)));
    // The other shape, and an unknown reference in either.
    let plain = End {
        pin: document::Version::default(),
        at: None,
        ..typed
    };
    assert_eq!(taken(&forms, &END, &refs), Ok(bytes_of(&plain)));
    let call = json!({"cite": refs, "pin": "m55", "at": "sp4"});
    assert_eq!(
        why(&forms, &END, &call),
        "the field pin: unknown reference `m55`"
    );
    let call = json!({"cite": refs, "pin": "m5", "at": "sp44"});
    assert_eq!(
        why(&forms, &END, &call),
        "the field at: unknown reference `sp44`"
    );
    let call = json!({"refs": ["m1", "m2", "m33"], "caption": "m33"});
    assert_eq!(
        why(&forms, &END, &call),
        "the field refs[2]: unknown reference `m33`"
    );
}

#[test]
fn no_entry_of_a_map_is_lost_to_two_spellings_of_one_id() {
    // Lookups that give two ids one reference, and one that a map's words may also spell.
    let forms = forms().with_model_ids(
        Arc::new(|_| Some(id(1))),
        Arc::new(|own| Some(if own == id(3) { "m3" } else { "m1" }.into())),
    );
    let mut typed = nest(None);
    typed.by_id = [1, 2, 3].map(|n| (ClaimId(id(n)), BTreeMap::new())).into();
    let short = forms
        .model_output(&NEST, &bytes_of(&typed))
        .expect("the form");
    assert_eq!(
        short["by_id"],
        json!({(id(1).to_hex()): {}, (id(2).to_hex()): {}, "m3": {}})
    );
    let mut call = serde_json::to_value(nest(None)).expect("the form as JSON");
    call["words"] = json!({});
    for other in ["m2", &id(1).to_hex()] {
        call["by_id"] = json!({"m1": {}, (other): {}});
        let said = why(&forms, &NEST, &call);
        assert!(
            said.starts_with("the field by_id: invalid value: string, expected an id: "),
            "{said}"
        );
    }
}

proptest! {}
