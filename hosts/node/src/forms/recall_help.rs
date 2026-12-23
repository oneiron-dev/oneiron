//! What the schemas of the forms that hold a plan of `recall.ask` (`pack-recall-ranking`) say
//! beside their fields (row the-form-of-an-ask-says-the-unit-of-a-weight): the unit of its weights.
//! A weight is a whole number of thousandths, and its type alone does not say so: agents wrote 2
//! for a weight of 2.0.
//!
//! All of it is annotation (`description`), so it turns no weight away: a small one is taken as
//! before.

use core_base::register::Name;
use serde_json::{Value, json};

/// The input forms that hold a plan: of `recall.ask`, of `recall.step` (its search is an ask) and
/// of `recall.plan.save`.
const HOLD_A_PLAN: [&str; 3] = [
    "recall.form.ask_args",
    "recall.form.step_args",
    "recall.form.plan_save_args",
];

/// Said of the `weight` of a leg.
const LEG_SAYS: &str = "What the finds of this leg count for in the blend, in thousandths: `1000` \
    is `1.0`. Default when omitted or null: `1000`.";

/// Said of the `weights` of a `Blend`.
const BLEND_SAYS: &str = "The weights of the blend by their names (`relevance`, `recency`, \
    `salience`, `confidence`, `gravity`), each in thousandths: `1000` is `1.0`. One left out is \
    that of the Setting `recall.blend.w`.";

/// `schema`, the fields of the form `form`, with what is said of it here; any other form's as it
/// came.
pub(super) fn annotated(form: &Name, mut schema: Value) -> Value {
    if HOLD_A_PLAN.contains(&form.as_str()) {
        say_units(&mut schema);
    }
    schema
}

/// Says the unit of every weight under `schema`: of each leg, a round's own or one that its process
/// asks for next (`Again`), and of each `Blend`.
fn say_units(schema: &mut Value) {
    match schema {
        Value::Array(items) => items.iter_mut().for_each(say_units),
        Value::Object(fields) => {
            if let Some(named) = fields.get_mut("properties") {
                // Of the types in these forms a leg alone has both.
                if named.get("read").is_some()
                    && let Some(weight) = named.get_mut("weight")
                {
                    weight["description"] = json!(LEG_SAYS);
                }
                if let Some(weights) = named.pointer_mut("/Blend/properties/weights") {
                    weights["description"] = json!(BLEND_SAYS);
                }
            }
            fields.values_mut().for_each(say_units);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use crate::forms::Forms;
    use pack_recall_ranking::forms::names::{ASK_ARGS, PLAN_SAVE_ARGS, STEP_ARGS};
    use pack_recall_ranking::verbs::ASK;
    use serde_json::{Value, json};

    /// The forms of a host that links the recall pack.
    fn forms() -> Forms {
        let core = core_gate::tables::core_decl().unwrap();
        let recall = pack_recall_ranking::declaration();
        Forms::of(&core, &[recall], &[pack_recall_ranking::forms])
    }

    /// Wherever one of these forms holds a plan, the legs of a round, the legs its process asks for
    /// next and the blend say the unit of their weights, and nothing else of the schema is changed.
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
            assert!(
                schema == *forms.typed[&form].fields(),
                "{form}: more is changed than what its weights say"
            );
        }
    }

    /// The unit is said and refuses nothing: a plan whose weights are a few thousandths is taken,
    /// and its bytes hold them as they were written.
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
}
