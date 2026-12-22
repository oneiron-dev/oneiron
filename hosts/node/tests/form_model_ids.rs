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

#[test]
fn both_spellings_of_a_reference_give_the_same_bytes_and_a_caption_stays_words() {
    let forms = known();
    let typed = Cite {
        refs: vec![id(1), id(2), id(1)],
        caption: "m1".into(),
    };
    let bytes = bytes_of(&typed);
    let short = json!({"refs": ["m1", "m2", "m1"], "caption": "m1"});
    let whole = json!({"refs": [id(1), id(2), id(1)], "caption": "m1"});
    assert_eq!(whole["refs"][1], json!(id(2).to_hex()));
    assert_eq!(taken(&forms, &CITE, &short), Ok(bytes.clone()));
    assert_eq!(taken(&forms, &CITE, &whole), Ok(bytes.clone()));
    assert_eq!(forms.model_output(&CITE, &bytes), Some(short));
    assert_eq!(forms.output(&CITE, &bytes), Some(whole.clone()));
    assert_eq!(forms.rpc_result_value(&CITE, &bytes), Some(whole));
}

#[test]
fn words_that_spell_a_whole_id_stay_whole_in_what_a_model_reads() {
    let forms = known();
    let caption = format!("see {} and m2", id(1).to_hex());
    for caption in [caption, id(1).to_hex(), "sp1".into(), "\"m1\"".into()] {
        let typed = Cite {
            refs: vec![id(1)],
            caption: caption.clone(),
        };
        let short = json!({"refs": ["m1"], "caption": caption});
        assert_eq!(taken(&forms, &CITE, &short), Ok(bytes_of(&typed)));
        assert_eq!(forms.model_output(&CITE, &bytes_of(&typed)), Some(short));
    }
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
fn an_id_is_found_in_every_typed_slot_and_nothing_else_is_taken_for_one() {
    let forms = known();
    let typed = nest(Some(Box::new(nest(None))));
    let bytes = bytes_of(&typed);
    let level = |inner: Value| {
        json!({
            "maybe": "m3",
            "claim": "m4",
            "clear": "m5",
            "choices": [
                "Nothing",
                {"One": "m6"},
                {"Pair": [id(40), "m6"]},
                {"Named": {"id": "m7", "word": id(7)}},
            ],
            "by_id": {"m8": {"m8": ["m8", "m9"], (id(8).to_hex()): []}},
            "by_number": {"7": "m1", "8": null},
            "words": {"m1": "m1", (id(2).to_hex()): "sp2"},
            "bytes": id(1).to_stored().to_vec(),
            "inner": inner,
        })
    };
    let short = level(level(Value::Null));
    assert_eq!(forms.model_output(&NEST, &bytes), Some(short.clone()));
    assert_eq!(taken(&forms, &NEST, &short), Ok(bytes.clone()));
    let whole = serde_json::to_value(&typed).expect("the form as JSON");
    assert_eq!(forms.output(&NEST, &bytes), Some(whole.clone()));
    assert_eq!(taken(&forms, &NEST, &whole), Ok(bytes));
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
fn a_whole_place_has_its_own_reference_and_what_only_looks_like_one_has_none() {
    let forms = known();
    let bytes = bytes_of(&placed());
    let object = |project: Value| {
        json!({
            "world": "m1",
            "facet": "Whole",
            "relationship": "Whole",
            "project": project,
        })
    };
    let short = json!({
        "at": "sp2",
        "sits": {"At": "sp3"},
        "others": [
            null,
            {"world": "m4", "facet": "Whole", "relationship": "Whole", "project": "Whole"},
            object(json!({"One": id(40)})),
        ],
        "alike": object(json!({"One": "m2"})),
        "key": id(1).to_hex(),
        "caption": "sp2",
    });
    assert_eq!(forms.model_output(&PLACE, &bytes), Some(short.clone()));
    assert_eq!(taken(&forms, &PLACE, &short), Ok(bytes.clone()));
    // The object is taken too, its ids short or whole, and a place shown whole reads back.
    for at in [
        object(json!({"One": "m2"})),
        object(json!({"One": id(2)})),
        json!(place(2)),
    ] {
        let mut call = short.clone();
        call["at"] = at;
        assert_eq!(taken(&forms, &PLACE, &call), Ok(bytes.clone()));
    }
    let whole = serde_json::to_value(placed()).expect("the form as JSON");
    assert_eq!(forms.output(&PLACE, &bytes), Some(whole));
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
fn the_reference_of_a_place_stands_for_nothing_but_a_place() {
    // Even lookups that know `sp1` as an id and `m1` as a place are not asked to.
    let forms = forms()
        .with_model_ids(Arc::new(|_| Some(id(1))), Arc::new(|_| None))
        .with_model_places(
            Arc::new(|_| Some(place(1))),
            Arc::new(|_| Some("m1".into())),
        );
    let said = why(&forms, &CITE, &json!({"refs": ["sp1"], "caption": ""}));
    assert_eq!(said, "the field refs[0]: unknown reference `sp1`");
    let mut call = forms
        .output(&PLACE, &bytes_of(&placed()))
        .expect("the form");
    call["at"] = json!("m1");
    let said = why(&forms, &PLACE, &call);
    assert_eq!(
        said,
        "the field at: invalid type: string, expected struct Place"
    );
    call["at"] = json!("sp1");
    let taken_at = taken(&forms, &PLACE, &call).expect("a place's own slot takes it");
    assert_ne!(taken_at, bytes_of(&placed()));
    call["at"] = json!(place(2));
    call["alike"] = json!("sp1");
    let said = why(&forms, &PLACE, &call);
    assert_eq!(
        said,
        "the field alike: invalid type: string, expected struct Place"
    );
    // A place whose reference would not be read back is shown as its object.
    let short = forms
        .model_output(&PLACE, &bytes_of(&placed()))
        .expect("the form");
    assert_eq!(short["at"], json!(place(2)));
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

#[test]
fn a_text_that_is_no_reference_is_refused_in_the_words_of_before_and_never_repeated() {
    let (before, after) = (forms(), known());
    let truncated = &id(1).to_hex()[..12];
    let no_rule = format!("00{}", &id(1).to_hex()[2..]);
    let upper = id(10).to_hex().to_uppercase();
    for text in [
        "",
        "my pin is m1",
        "hunter2",
        "correct-horse-7",
        "1",
        "m",
        "m1,m2",
        truncated,
        &no_rule,
        &upper,
    ] {
        let list = json!({"refs": [text], "caption": "words"});
        let mut key = serde_json::to_value(nest(None)).expect("the form as JSON");
        key["by_id"] = json!({(text): {}});
        for (verb, call, field) in [(CITE, list, "refs[0]"), (NEST, key, "by_id")] {
            let said = why(&after, &verb, &call);
            assert_eq!(said, why(&before, &verb, &call));
            assert!(
                said.starts_with(&format!(
                    "the field {field}: invalid value: string, expected an id: "
                )),
                "{said}"
            );
            assert!(
                text.len() < 2 || !said.contains(text),
                "{said} repeats {text}"
            );
        }
    }
}

#[test]
fn the_lookup_is_asked_for_the_exact_text_of_an_ids_slot_alone() {
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = asked.clone();
    let forms = forms().with_model_ids(
        Arc::new(move |text| {
            log.lock().unwrap().push(text.to_owned());
            number(text, "m").map(id)
        }),
        Arc::new(shown),
    );
    let call = json!({"refs": [id(5), "m2", "laptop:m3"], "caption": "m4"});
    let said = why(&forms, &CITE, &call);
    assert_eq!(said, "the field refs[2]: unknown reference `laptop:m3`");
    let mut asked = asked.lock().unwrap().clone();
    asked.sort();
    asked.dedup();
    assert_eq!(asked, ["laptop:m3", "m2"]);
}

#[test]
fn a_field_the_form_does_not_have_is_still_refused_by_its_name() {
    let call = json!({"refs": ["m1"], "caption": "", "note": "m1"});
    let said = why(&known(), &CITE, &call);
    assert_eq!(
        said,
        "unknown field `note`, expected one of `caption`, `refs`"
    );
    let mut call = known()
        .output(&PLACE, &bytes_of(&placed()))
        .expect("the form");
    call["at"]["world"] = json!("m1");
    call["at"]["wing"] = json!("m1");
    let said = why(&known(), &PLACE, &call);
    assert!(
        said.starts_with("unknown field `wing` in at, expected one of "),
        "{said}"
    );
}

#[test]
fn a_text_from_standard_input_fills_its_bytes_between_two_references() {
    let forms = known();
    let typed = Send {
        from: id(1),
        body: b"m1".to_vec(),
        to: id(2),
    };
    let send = |body: &str, to: &str| {
        let call = json!({"from": "m1", "body": body, "to": to}).to_string();
        forms
            .args(&SEND, &call, Some("body"))
            .expect("a verb with a form")
    };
    assert_eq!(send("m1", "m2"), Ok(bytes_of(&typed)));
    let refused = send("m1", "m77").expect_err("nobody knows it").why;
    assert_eq!(refused, "the field to: unknown reference `m77`");
    // Anything else that fails is told as before: the first reading's reason.
    let refused = send("words", "not a reference").expect_err("no id").why;
    assert_eq!(
        refused,
        "the field body: invalid type: string, expected a sequence"
    );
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
fn a_union_takes_a_reference_where_it_takes_the_whole_id_and_words_where_it_does_not() {
    let forms = known();
    let counted = Pick::Counted {
        id: id(1),
        count: 2,
    };
    for call in [
        json!({"id": "m1", "count": 2}),
        json!({"id": id(1), "count": 2}),
    ] {
        assert_eq!(taken(&forms, &PICK, &call), Ok(bytes_of(&counted)));
    }
    // Without the count it is words, whatever they spell: no id is put in their place.
    for text in ["m1", "m99", "sp1", "anything"] {
        let words = Pick::Words { id: text.into() };
        assert_eq!(
            taken(&forms, &PICK, &json!({"id": text})),
            Ok(bytes_of(&words))
        );
    }
}

#[test]
fn more_references_than_a_part_read_by_itself_may_hold_are_refused_and_whole_ids_never() {
    let forms = known();
    let call = |spelling: Value| json!({"refs": vec![spelling; 1100], "caption": ""});
    let typed = End {
        cite: Cite {
            refs: vec![id(1); 1100],
            caption: String::new(),
        },
        pin: document::Version::default(),
        at: None,
    };
    assert_eq!(
        taken(&forms, &END, &call(json!(id(1)))),
        Ok(bytes_of(&typed))
    );
    let said = why(&forms, &END, &call(json!("m1")));
    assert!(said.starts_with("more short references than "), "{said}");
    // Where the form's own type asks for each id there is no such bound.
    assert_eq!(
        taken(&forms, &CITE, &call(json!("m1"))),
        Ok(bytes_of(&typed.cite))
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

#[test]
fn each_hosts_forms_keep_their_own_references() {
    let one = known();
    let other = forms().with_model_ids(
        Arc::new(|text| (text == "m1").then(|| id(9))),
        Arc::new(|own| (own == id(9)).then(|| "m1".into())),
    );
    let call = json!({"refs": ["m1"], "caption": "m1"});
    for (forms, own) in [(&one, id(1)), (&other, id(9)), (&one, id(1))] {
        let typed = Cite {
            refs: vec![own],
            caption: "m1".into(),
        };
        assert_eq!(taken(forms, &CITE, &call), Ok(bytes_of(&typed)));
        assert_eq!(
            forms.model_output(&CITE, &bytes_of(&typed)),
            Some(call.clone())
        );
    }
    // A host that hands in no references takes none and shows none.
    let bytes = bytes_of(&Cite {
        refs: vec![id(1)],
        caption: "m1".into(),
    });
    assert_eq!(
        forms().model_output(&CITE, &bytes),
        forms().output(&CITE, &bytes)
    );
    let said = why(
        &forms(),
        &CITE,
        &json!({"refs": ["m1"], "caption": "words"}),
    );
    assert!(
        said.starts_with("the field refs[0]: invalid value: string, expected an id: "),
        "{said}"
    );
}

#[test]
fn a_form_that_is_bytes_and_a_verb_nobody_declared_are_as_in_the_whole_answer() {
    let forms = known();
    let bytes = id(1).to_stored();
    assert_eq!(
        forms.model_output(&RAW, &bytes),
        Some(json!(id(1).to_hex()))
    );
    let nobody = Name::new("fixids.nobody");
    assert_eq!(forms.model_output(&nobody, &bytes), None);
    assert_eq!(forms.model_output(&CITE, &[0xff; 3]), None);
}

fn any_id() -> impl Strategy<Value = Id> {
    (1u8..=12).prop_map(id)
}

/// Words, most of them spelt like a reference or an id.
fn any_words() -> impl Strategy<Value = String> {
    prop_oneof![
        (1u8..=12).prop_map(|n| format!("m{n}")),
        (1u8..=12).prop_map(|n| format!("sp{n}")),
        any_id().prop_map(|id| id.to_hex()),
        any::<String>(),
    ]
}

fn any_choice() -> impl Strategy<Value = Choice> {
    prop_oneof![
        Just(Choice::Nothing),
        any_id().prop_map(Choice::One),
        (any_id(), any_words()).prop_map(|(id, word)| Choice::Pair(id, word)),
        (any_id(), any_words()).prop_map(|(id, word)| Choice::Named {
            id: ClaimId(id),
            word
        }),
    ]
}

fn any_nest() -> impl Strategy<Value = Nest> {
    let ids = || prop::collection::vec(any_id(), 0..3);
    let by_id = prop::collection::btree_map(any_words(), ids(), 0..3);
    let level = (
        prop::option::of(any_id()),
        (any_id(), any_id()),
        prop::collection::vec(any_choice(), 0..4),
        prop::collection::btree_map(any_id().prop_map(ClaimId), by_id, 0..4),
        prop::collection::btree_map(any::<u32>(), prop::option::of(any_id()), 0..3),
        prop::collection::btree_map(any_words(), any_words(), 0..3),
        prop_oneof![
            any_id().prop_map(|id| id.to_stored().to_vec()),
            any::<Vec<u8>>()
        ],
    );
    let level = level.prop_map(
        |(maybe, (claim, clear), choices, by_id, by_number, words, bytes)| Nest {
            maybe,
            claim: ClaimId(claim),
            clear: Clear(clear),
            choices,
            by_id,
            by_number: by_number
                .into_iter()
                .map(|(n, id)| (n, id.map(ClaimId)))
                .collect(),
            words,
            bytes,
            inner: None,
        },
    );
    prop::collection::vec(level, 1..4).prop_map(|levels| {
        let nested = levels
            .into_iter()
            .fold(None, |inner, level| Some(Box::new(Nest { inner, ..level })));
        *nested.expect("one level at least")
    })
}

proptest! {
    /// The law of the row: what a model reads, written back as it stands, is the same call; so is the whole answer,
    /// and the whole answer is what serde writes. What is no id reads the same in both.
    #[test]
    fn what_a_model_reads_written_back_is_the_same_bytes(typed in any_nest(), nobody in any::<bool>()) {
        let forms = if nobody {
            forms().with_model_ids(Arc::new(|_| None), Arc::new(|_| None))
        } else {
            known()
        };
        let bytes = bytes_of(&typed);
        let whole = serde_json::to_value(&typed).expect("the form as JSON");
        let short = forms.model_output(&NEST, &bytes).expect("the form");
        prop_assert_eq!(taken(&forms, &NEST, &short), Ok(bytes.clone()));
        prop_assert_eq!(taken(&forms, &NEST, &whole), Ok(bytes.clone()));
        prop_assert_eq!(forms.output(&NEST, &bytes), Some(whole.clone()));
        prop_assert_eq!(&short["words"], &whole["words"]);
        prop_assert_eq!(&short["bytes"], &whole["bytes"]);
        if nobody {
            prop_assert_eq!(short, whole);
        }
    }
}
