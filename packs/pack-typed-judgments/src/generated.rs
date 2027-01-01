//! A generation answers one question and optionally two side questions.
//! A missing label weight abstains, invalid JSON fails the read, and the
//! side readings survive even if the main answer is unusable.

use crate::model_forms::{Bind, CallAnswered, CallAsked, Message, Part, Role};
use crate::rung_read::{NO, YES, highest, provider};
use crate::values::{AnswerContract, DecisionAnswer, DecisionQuestion, Rung, chance};
use crate::walk::{Read, RungAnswer};
use core_pack_api::rows::scope::Moment;
use serde_json::{Map, Value, json};

/// A yes/no's labels as the generation answers them, yes first.
pub const NOUL_LABELS: [&str; 2] = [YES, NO];
/// The key of the question in the request and the reply (one question a request).
pub const QUESTION_KEY: &str = "q";
/// The key of the side question "does this need more thinking?".
pub const THINK_MORE_KEY: &str = "think_more";
/// The key of the person question "ask a person?" in the request and the reply.
pub const ASK_UP_KEY: &str = "ask_up";

fn labels_of(contract: &AnswerContract) -> Vec<&str> {
    match contract {
        AnswerContract::Choice { options } => options.iter().map(String::as_str).collect(),
        _ => NOUL_LABELS.to_vec(),
    }
}

fn weight_schema(labels: &[&str]) -> Value {
    let weights: Map<String, Value> = labels.iter().map(|&label| (label.to_owned(), unit())).collect();
    json!({"type": "object", "properties": weights, "required": labels, "additionalProperties": false})
}

fn unit() -> Value {
    json!({"type": "number", "minimum": 0, "maximum": 1})
}

/// The request: one user turn naming the question with its text and labels (or range) beside the state, the person
/// question after it when one is asked, the side question when one is asked, and the schema of the reply. None for a
/// box or a point (no generated read locates).
pub fn generate_request(
    question: &DecisionQuestion,
    state: &str,
    role: &str,
    deadline: Option<Moment>,
    think_more: Option<&str>,
    ask_up: Option<&str>,
) -> Option<CallAsked> {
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
            let labels = labels_of(&question.contract);
            properties.insert(QUESTION_KEY.into(), weight_schema(&labels));
            json!({"id": QUESTION_KEY, "question": question.text, "labels": labels})
        }
    };
    let mut questions = vec![shown];
    if let Some(text) = ask_up {
        properties.insert(ASK_UP_KEY.into(), weight_schema(&NOUL_LABELS));
        questions.push(json!({"id": ASK_UP_KEY, "question": text, "labels": NOUL_LABELS}));
    }
    let mut turn = Map::new();
    turn.insert("questions".into(), Value::Array(questions));
    if let Some(text) = think_more {
        properties.insert(
            THINK_MORE_KEY.into(),
            json!({"type": "object", "properties": {QUESTION_KEY: unit()}, "additionalProperties": false}),
        );
        turn.insert("paired".into(), json!({"id": THINK_MORE_KEY, "question": text}));
    }
    turn.insert("state".into(), Value::String(state.to_string()));
    let schema = json!({"type": "object", "properties": properties, "additionalProperties": false});
    Some(CallAsked {
        bind: Bind::Role(role.to_string()),
        messages: vec![Message {
            role: Role::User,
            parts: vec![Part::Text { text: Value::Object(turn).to_string(), signature: None }],
        }],
        tools: Vec::new(),
        params: Default::default(),
        schema: Some(schema.to_string()),
        deadline,
        nobody_waits: false,
        voice: None,
    })
}

fn weighted(entry: &Value, contract: &AnswerContract) -> Option<(DecisionAnswer, u16)> {
    let weights: Vec<_> = labels_of(contract)
        .into_iter()
        .map(|label| entry.get(label)?.as_f64().filter(|w| w.is_finite() && *w >= 0.0))
        .collect::<Option<_>>()?;
    let total: f64 = weights.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let (top, best) = highest(weights.iter().copied())?;
    Some(match contract {
        AnswerContract::Choice { options } => (DecisionAnswer::Choice(options[top].clone()), chance(best / total)),
        _ => (DecisionAnswer::Noul(top == 0), chance(weights[0] / total)),
    })
}

pub fn read_generated(question: &DecisionQuestion, rung: Rung, answered: &CallAnswered) -> Read {
    let pin = match provider(rung, answered) {
        Ok(pin) => pin,
        Err(stop) => return stop,
    };
    let text: String =
        answered.parts.iter().filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None }).collect();
    let Ok(reply) = serde_json::from_str::<Value>(text.trim()) else {
        return Read::Errored { pin: Some(pin) };
    };
    let think_more = reply
        .get(THINK_MORE_KEY)
        .and_then(|each| each.get(QUESTION_KEY))
        .and_then(Value::as_f64)
        .filter(|p| (0.0..=1.0).contains(p))
        .map(chance);
    let ask_up = reply.get(ASK_UP_KEY).and_then(|entry| weighted(entry, &AnswerContract::Noul)).map(|(_, p)| p);
    let contract = &question.contract;
    let read = reply.get(QUESTION_KEY).and_then(|entry| match contract {
        AnswerContract::Score { .. } => {
            let score = entry.get("score")?.as_f64()?;
            let p = entry.get("probability")?.as_f64()?;
            (0.0..=1.0).contains(&p).then(|| (DecisionAnswer::Score(score), chance(p)))
        }
        _ => weighted(entry, contract),
    });
    let (answer, chance_permille) = match read {
        Some((answer, p)) if contract.accepts(&answer) => (answer, Some(p)),
        _ => (DecisionAnswer::Abstain, None),
    };
    Read::Answer(RungAnswer { answer, chance_permille, pin, think_more_permille: think_more, ask_up_permille: ask_up })
}
