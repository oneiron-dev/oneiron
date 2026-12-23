//! What the served schemas of the forms say beside their numbers (row
//! every-unit-bearing-number-says-its-unit-in-its-form): the unit of each that has one and, where `1` is easily taken
//! for one whole, the number that is. The type alone does not say it: agents wrote 2 for a weight of 2.0.
//!
//! The units stand in one [`table`], in words for whoever makes or reads a call; no comment of the code goes into a
//! form. All of it is annotation (`description`), so it turns no number away: a small one is taken as before.
//!
//! A note whose field was renamed or is gone would be said of nothing, and nobody would see it. [`Forms::dead_units`]
//! finds it, and the home host's test `form_unit_notes`, which walks every linked pack's forms, holds that there is
//! none.

use super::{Forms, form_name};
use core_base::register::Name;
use serde_json::{Value, json};

mod table;
pub use table::UNITS;

/// The numbers of one form that have a unit: the form's name, then the field of each with the words that say its unit.
/// A field is the names on the way to the number with dots between them: of fields, of variants, and of a tuple's
/// places, from `0`. An option, a choice, a list and the values of a map have no name, and what they hold comes next.
pub type FormUnits = (&'static str, &'static [(&'static str, &'static str)]);

/// `schema`, the fields of the form `form`, with what is said of it here; any other form's as it came.
pub(super) fn annotated(form: &Name, mut schema: Value) -> Value {
    if let Ok(row) = UNITS.binary_search_by_key(&form.as_str(), |(form, _)| *form) {
        for (field, unit) in UNITS[row].1 {
            say(&mut schema, field, unit);
        }
    }
    schema
}

/// Says `unit` beside each number that stands at `field` under `schema`, and tells beside how many that was.
fn say(schema: &mut Value, field: &str, unit: &str) -> usize {
    let Value::Object(words) = schema else {
        return 0;
    };
    let (name, rest) = field.split_once('.').unwrap_or((field, ""));
    let named = |found: Option<&mut Value>| match found {
        Some(within) if !rest.is_empty() => say(within, rest, unit),
        Some(number) if holds_numbers(number) => {
            number["description"] = json!(unit);
            1
        }
        _ => 0,
    };
    words
        .iter_mut()
        .map(|(word, within)| match (word.as_str(), within) {
            ("properties", Value::Object(fields)) => named(fields.get_mut(name)),
            ("prefixItems", Value::Array(places)) => {
                let at = name.parse::<usize>().ok();
                named(at.and_then(|at| places.get_mut(at)))
            }
            ("anyOf" | "oneOf", Value::Array(kinds)) => {
                let said = kinds.iter_mut().map(|kind| say(kind, field, unit));
                said.sum::<usize>()
            }
            ("items" | "additionalProperties", within) => say(within, field, unit),
            _ => 0,
        })
        .sum()
}

/// Whether `node` is a number, or an option, a list or a map of numbers. One with no word at all may be: it is all that
/// is known of a tuple's places after an id.
fn holds_numbers(node: &Value) -> bool {
    let Value::Object(words) = node else {
        return false;
    };
    let within = |word: &str| words.get(word).is_some_and(holds_numbers);
    let kinds = words.get("anyOf").and_then(Value::as_array);
    words.is_empty()
        || matches!(node["type"].as_str(), Some("integer" | "number"))
        || within("items")
        || within("additionalProperties")
        || kinds.is_some_and(|kinds| kinds.iter().any(holds_numbers))
}

impl Forms {
    /// The notes of `units` that are said of nothing here, each as its form and its field: this host walked no such
    /// form, or the form has no number there. Of [`UNITS`], a host that walks every pack's forms has none.
    pub fn dead_units(&self, units: &[FormUnits]) -> Vec<String> {
        let mut dead = Vec::new();
        for (form, notes) in units {
            let own = form_name(form).and_then(|form| self.type_schema(&form).cloned());
            let mut schema = own.unwrap_or_default();
            for (field, unit) in *notes {
                if say(&mut schema, field, unit) == 0 {
                    dead.push(format!("{form} {field}"));
                }
            }
        }
        dead
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::WalkForms;
    use core_base::Id;
    use core_pack_api::forms::FormWalker;
    use pack_recall_ranking::forms::names::{ASK_ARGS, PLAN_SAVE_ARGS, STEP_ARGS};
    use pack_recall_ranking::verbs::ASK;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    /// The forms of a host that links the recall pack and four more.
    fn forms() -> Forms {
        let core = core_gate::tables::core_decl().unwrap();
        let recall = pack_recall_ranking::declaration();
        let walks: [WalkForms; 5] = [
            pack_recall_ranking::forms,
            pack_gpu_jobs::forms,
            pack_notes::forms,
            pack_talk::forms,
            pack_tasks::forms,
        ];
        Forms::of(&core, &[recall], &walks)
    }

    /// Wherever one of these forms holds a plan, the legs of a round, the legs its process asks for next and the blend
    /// say the unit of their weights. Beside that the form's other numbers say theirs, and nothing else of the schema
    /// is changed.
    #[test]
    fn every_weight_of_a_plan_says_its_unit() {
        let written = "/properties/plan/anyOf/0/oneOf/1/properties/Written";
        let fixed = "/process/oneOf/0/properties/Fixed/properties";
        let again = format!("{fixed}/next/oneOf/2/properties/Again/properties/gather/anyOf/0");
        let blend = format!("{fixed}/operations/items/oneOf/2/properties/Blend");
        let weights = [
            "/gather/items/properties/weight".to_owned(),
            format!("{again}/items/properties/weight"),
            format!("{blend}/properties/weights"),
        ];
        let forms = forms();
        for (form, plan) in [
            (ASK_ARGS, written.to_owned()),
            (
                STEP_ARGS,
                format!("/properties/step/oneOf/0/properties/Search{written}"),
            ),
            (PLAN_SAVE_ARGS, "/properties/plan".to_owned()),
        ] {
            let mut schema = forms.schema(&form).unwrap();
            for weight in &weights {
                let at = format!("{plan}/properties/rounds/items/properties{weight}");
                let node = schema.pointer_mut(&at).and_then(Value::as_object_mut);
                let node = node.unwrap_or_else(|| panic!("{form} holds nothing at {at}"));
                let says = node.remove("description").unwrap_or_default().to_string();
                assert!(
                    says.contains("thousandths") && says.contains("`1000` is `1.0`"),
                    "{form} at {at} says {says}"
                );
            }
            let mut others = forms.typed[&form].fields().clone();
            let (_, units) = UNITS
                .iter()
                .find(|(name, _)| *name == form.as_str())
                .unwrap();
            for (field, unit) in units.iter().filter(|(field, _)| !field.contains("weight")) {
                say(&mut others, field, unit);
            }
            assert!(
                schema == others,
                "{form}: more is changed than what its numbers say"
            );
        }
    }

    /// The unit is said and refuses nothing: a plan whose weights are a few thousandths is taken, and its bytes hold
    /// them as they were written.
    #[test]
    fn a_weight_of_a_few_thousandths_is_taken_as_written() {
        let weights = json!({"relevance": 5, "recency": 1});
        let fixed = json!({"operations": [{"Blend": {"weights": weights}}], "next": "Return"});
        let leg = json!({"read": "recall.arm.words", "weight": 2});
        let round = json!({"gather": [leg], "process": {"Fixed": fixed}});
        let plan = json!({"Written": {"name": "mine", "rounds": [round]}});
        let ask = json!({"question": "heron", "kinds": [], "seeds": [], "plan": plan});
        let forms = forms();
        let bytes = forms.args(&ASK, &ask.to_string(), None).unwrap().unwrap();
        let read = (forms.typed[&ASK_ARGS].to_text)(&bytes).unwrap();
        let round = &read["plan"]["Written"]["rounds"][0];
        assert_eq!(round["gather"][0]["weight"], 2);
        let blend = &round["process"]["Fixed"]["operations"][0]["Blend"];
        assert_eq!(blend["weights"], weights);
    }

    /// Each note of a form that is walked here is said of a number there.
    #[test]
    fn no_note_of_a_form_walked_here_is_dead() {
        let forms = forms();
        let walked = |(form, _): &&FormUnits| forms.type_schema(&Name::new(*form)).is_some();
        let units: Vec<FormUnits> = UNITS.iter().filter(walked).copied().collect();
        assert!(!units.is_empty());
        assert_eq!(forms.dead_units(&units), Vec::<String>::new());
    }

    /// All that the way to a number may go through.
    #[derive(Serialize, Deserialize)]
    struct Trip {
        place: String,
        until: Option<u64>,
        legs: Vec<Leg>,
        rates: BTreeMap<String, u32>,
    }

    #[derive(Serialize, Deserialize)]
    enum Leg {
        Walk { minutes: u32 },
        Ride(u32, String),
    }

    /// A note is found when its field was renamed or is gone, when it names a text or what holds the number in place of
    /// the number itself, and when nobody walks its form. One that is said of a number is not.
    #[test]
    fn a_note_that_is_said_of_no_number_is_found() {
        let mut forms = Forms::default();
        forms.form::<Trip>(Name::new("test.trip"));
        let said: FormUnits = (
            "test.trip",
            &[
                ("legs.Ride.0", "in minutes"),
                ("legs.Walk.minutes", "in minutes"),
                ("rates", "in cents"),
                ("until", "in days"),
            ],
        );
        assert_eq!(forms.dead_units(&[said]), Vec::<String>::new());
        let dead: [FormUnits; 2] = [
            (
                "test.trip",
                &[
                    ("legs", "in minutes"),
                    ("legs.Ride.1", "in minutes"),
                    ("legs.Ride.2", "in minutes"),
                    ("legs.Run.minutes", "in minutes"),
                    ("legs.minutes", "in minutes"),
                    ("place", "in days"),
                    ("until_day", "in days"),
                ],
            ),
            ("test.trips", &[("until", "in days")]),
        ];
        let found = [
            "test.trip legs",
            "test.trip legs.Ride.1",
            "test.trip legs.Ride.2",
            "test.trip legs.Run.minutes",
            "test.trip legs.minutes",
            "test.trip place",
            "test.trip until_day",
            "test.trips until",
        ];
        assert_eq!(forms.dead_units(&dead), found);
    }

    /// A unit that is said turns no number away: its form takes a 1 of each kind, and holds it as it was written.
    #[test]
    fn a_small_number_of_each_unit_is_taken_as_written() {
        let id = Id::from_stored(&[1; 33]).unwrap();
        let card = json!({
            "kind": "gpu", "count": 1, "memory_mib": 1, "features": [], "sharing": "Exclusive",
        });
        let request = json!({
            "threads": 1, "memory_mib": 1, "disk_mib": 1, "devices": [card], "tools": [],
            "whole_machine": false,
        });
        let civil = json!({"hour": 0, "minute": 1, "zone": "UTC", "days": []});
        let forms = forms();
        for (form, value) in [
            (
                "people.invite_args",
                json!({
                    "kind": "Agent", "label": "x", "lasts": 1, "by_link": false,
                    "asks_account": false,
                }),
            ),
            (
                "tasks.form.consult_args",
                json!({"task": null, "what": "x", "context": [], "who": id, "until": 1}),
            ),
            (
                "schedule.arming",
                json!({"job": "test.job", "subject": null, "trigger": {"Civil": civil}}),
            ),
            (
                "notes.form.kind_args",
                json!({
                    "kind": "test/x", "name": "x", "extraction": "allowed", "level": "vault",
                    "retention": "archive_after_days", "archive_after_days": 1,
                }),
            ),
            (
                "gpu.form.output_ask",
                json!({"order": id, "n": 0, "name": null, "from": 0, "len": 1}),
            ),
            (
                "gpu.form.workload_pin",
                json!({
                    "spec": [], "scope_form": "test.scope", "args": [], "request": request,
                    "network": "none", "require": [], "outputs": [], "retry_safe": false,
                    "resumable": false,
                }),
            ),
            (
                "gpu.form.scope_signal",
                json!({"key": id, "signal": {"Checkpoint": 1}}),
            ),
            (
                "gpu.form.pool_settled",
                json!({"generation": {"membership": 0, "boot": 0}, "intent": id, "charged": 1}),
            ),
        ] {
            let form = Name::new(form);
            let typed = &forms.typed[&form];
            assert_ne!(forms.schema(&form).as_ref(), Some(typed.fields()), "{form}");
            let bytes = (typed.to_bytes)(value.clone());
            let read = bytes.and_then(|bytes| (typed.to_text)(&bytes));
            assert_eq!(read, Ok(value), "{form}");
        }
    }
}
