//! The generating rung (PORT of the old `R/generated.rs`, `request` and `answers`, and `generated_read/score.rs`): one
//! question asked as one generation with a JSON schema; the reply gives a weight per label, or a score and how sure
//! the generation is of it. Kept: the label with the most weight wins, the first on a tie (so a tied yes/no reads
//! yes), at its share of the question's weight; a yes/no's chance is P(yes) whichever way it reads; ONE label whose
//! weight is missing, negative or not finite makes the read abstain, never a weight of 0 (old `answers`, the weights
//! collected into an `Option`); a total of no weight abstains; a score outside its range, or with no chance in 0..=1,
//! abstains (a score is never guessed); the "think more" P(yes) of the reply is the side reading, and a missing or
//! out-of-range one is no reading; the person question "ask a person?" is asked LAST as a yes/no question of its own,
//! read by the same rule, and its P(yes) is the answer's ask-up reading, a reply that does not weigh both its labels
//! being no reading (old `ladder/mod.rs`, `asked` and `joined`); a reply stopped at the token cap answers nothing; a
//! reply that is not JSON FAILS the read (old `answers`, `invalid("generated decision read is not JSON")`) and the walk
//! takes it as every rung's error. Replaced: the durable step and the admission (the generation is a `model.generate`
//! call).

use crate::model_forms::{Bind, CallAnswered, CallAsked, Finish, Message, Part, Role};
use crate::values::{AnswerContract, DecisionAnswer, DecisionQuestion, ProviderPin, Rung};
use crate::walk::{Read, RungAnswer};
use core_pack_api::rows::scope::Moment;
use serde_json::{Map, Value, json};

/// A yes/no's labels as the generation answers them, yes first.
pub const NOUL_LABELS: [&str; 2] = ["yes", "no"];
/// The key of the question in the request and the reply (one question a request).
pub const QUESTION_KEY: &str = "q";
/// The key of the side question "does this need more thinking?".
pub const THINK_MORE_KEY: &str = "think_more";
/// The key of the person question "ask a person?" in the request and the reply.
pub const ASK_UP_KEY: &str = "ask_up";

fn labels_of(question: &DecisionQuestion) -> Vec<String> {
    match &question.contract {
        AnswerContract::Choice { options } => options.clone(),
        _ => NOUL_LABELS.iter().map(|l| (*l).to_string()).collect(),
    }
}

fn unit() -> Value {
    json!({"type": "number", "minimum": 0, "maximum": 1})
}

/// The request: one user turn naming the question with its text and labels (or range) beside the state, the person
/// question after it when one is asked, the side question when one is asked, and the schema of the reply. None for a
/// box or a point (no generated read locates).
pub fn generate_request(question: &DecisionQuestion, state: &str, role: &str, deadline: Option<Moment>, think_more: Option<&str>, ask_up: Option<&str>) -> Option<CallAsked> {
    if question.contract.locates() {
        return None;
    }
    let mut properties = Map::new();
    let shown = match question.contract {
        AnswerContract::Score { min, max } => {
            properties.insert(
                QUESTION_KEY.into(),
                json!({"type": "object", "properties": {"score": {"type": "number", "minimum": min, "maximum": max}, "probability": unit()},
                       "required": ["score", "probability"], "additionalProperties": false}),
            );
            json!({"id": QUESTION_KEY, "question": question.text, "range": [min, max]})
        }
        _ => {
            let labels = labels_of(question);
            let weights: Map<String, Value> = labels.iter().map(|l| (l.clone(), unit())).collect();
            properties.insert(QUESTION_KEY.into(), json!({"type": "object", "properties": weights, "required": labels, "additionalProperties": false}));
            json!({"id": QUESTION_KEY, "question": question.text, "labels": labels})
        }
    };
    let mut questions = vec![shown];
    if let Some(text) = ask_up {
        let weights: Map<String, Value> = NOUL_LABELS.iter().map(|l| ((*l).to_string(), unit())).collect();
        properties.insert(ASK_UP_KEY.into(), json!({"type": "object", "properties": weights, "required": NOUL_LABELS, "additionalProperties": false}));
        questions.push(json!({"id": ASK_UP_KEY, "question": text, "labels": NOUL_LABELS}));
    }
    let mut turn = Map::new();
    turn.insert("questions".into(), Value::Array(questions));
    if let Some(text) = think_more {
        properties.insert(THINK_MORE_KEY.into(), json!({"type": "object", "properties": {QUESTION_KEY: unit()}, "additionalProperties": false}));
        turn.insert("paired".into(), json!({"id": THINK_MORE_KEY, "question": text}));
    }
    turn.insert("state".into(), Value::String(state.to_string()));
    let schema = json!({"type": "object", "properties": properties, "additionalProperties": false});
    Some(CallAsked {
        bind: Bind::Role(role.to_string()),
        messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: Value::Object(turn).to_string(), signature: None }] }],
        tools: Vec::new(),
        params: Default::default(),
        schema: Some(schema.to_string()),
        deadline,
        nobody_waits: false,
        voice: None,
    })
}

fn chance(p: f64) -> u16 {
    (p.clamp(0.0, 1.0) * 1000.0).round() as u16
}

/// The weight `entry` gives each of `labels`, in their order, and their total: none when one label has no weight
/// that is a finite number of at least 0, or when the total is not above 0 (old `answers`).
fn weights_of(entry: Option<&Value>, labels: &[&str]) -> Option<(Vec<f64>, f64)> {
    let weights: Vec<f64> = labels.iter().map(|l| entry?.get(*l)?.as_f64().filter(|w| w.is_finite() && *w >= 0.0)).collect::<Option<_>>()?;
    let total: f64 = weights.iter().sum();
    (total > 0.0 && total.is_finite()).then_some((weights, total))
}

/// How the reply of `model.generate` reads for `question` at `rung`.
pub fn read_generated(question: &DecisionQuestion, rung: Rung, answered: &CallAnswered) -> Read {
    let pin = ProviderPin { rung, model: answered.served.model.clone(), version: answered.served.offer.clone() };
    // A reply answered in part is a failed call (as `rung_read::read_scores`).
    if answered.partial.is_some() {
        return Read::Errored { pin: Some(pin) };
    }
    if answered.finish == Finish::Length {
        return Read::TokenCap { pin };
    }
    let text: String = answered.parts.iter().filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None }).collect();
    let Ok(reply) = serde_json::from_str::<Value>(text.trim()) else {
        return Read::Errored { pin: Some(pin) };
    };
    let think_more = reply
        .get(THINK_MORE_KEY)
        .and_then(|each| each.get(QUESTION_KEY))
        .and_then(Value::as_f64)
        .filter(|p| (0.0..=1.0).contains(p))
        .map(chance);
    // The person question's P(yes): its share of the weight given to yes and no; a label with no weight is no reading.
    let ask_up = weights_of(reply.get(ASK_UP_KEY), &NOUL_LABELS).map(|(weights, total)| chance(weights[0] / total));
    let entry = reply.get(QUESTION_KEY);
    let read = match &question.contract {
        AnswerContract::Score { min, max } => entry.and_then(|e| {
            let score = e.get("score").and_then(Value::as_f64).filter(|s| s.is_finite() && s >= min && s <= max)?;
            let p = e.get("probability").and_then(Value::as_f64).filter(|p| p.is_finite() && (0.0..=1.0).contains(p))?;
            Some((DecisionAnswer::Score(score), chance(p)))
        }),
        _ => {
            let labels = labels_of(question);
            let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
            weights_of(entry, &labels).map(|(weights, total)| {
                let mut top = 0;
                for (i, w) in weights.iter().enumerate() {
                    if *w > weights[top] {
                        top = i;
                    }
                }
                match &question.contract {
                    AnswerContract::Choice { options } => (DecisionAnswer::Choice(options[top].clone()), chance(weights[top] / total)),
                    _ => (DecisionAnswer::Noul(top == 0), chance(weights[0] / total)),
                }
            })
        }
    };
    match read {
        Some((answer, p)) if question.contract.accepts(&answer) => {
            Read::Answer(RungAnswer { answer, chance_permille: Some(p), pin, think_more_permille: think_more, ask_up_permille: ask_up })
        }
        // No answer; the side readings stay readings either way.
        _ => Read::Answer(RungAnswer { answer: DecisionAnswer::Abstain, chance_permille: None, pin, think_more_permille: think_more, ask_up_permille: ask_up }),
    }
}
