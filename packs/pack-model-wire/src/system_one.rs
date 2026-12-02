// PORTED FROM crates/oneiron-llm/src/systemone/pack.rs @ fc850abbb26
//! System One's packing and parsing: many typed questions in one native request, each reply parsed to its question.
//! PORT, values in and out, of `crates/oneiron-llm/src/systemone/pack.rs` (179) and of the pure parts of
//! `systemone/mod.rs` (695: `build_question`, `parse_answer`, `parse_prediction`, `valid_probabilities`,
//! `stopped_at_token_cap`), with the cases of `systemone/tests.rs` (208). Its own HTTPS client, bearer and connect
//! wait (`mod.rs` lines 427 to 448) are not carried: the request is the broker's.

use crate::forms::{Failure, FailureClass, WireReply, WireRequest, WireResult};
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// The path after the route's base path.
pub const PATH: &str = "/systemone";

/// One typed question (old `SystemOnePackQuestion`): the question as JSON text and its score levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackQuestion {
    pub question: Value,
    pub score_levels: Vec<String>,
}

/// One native request that carries many questions over one state (old `SystemOnePackRequest`).
#[derive(Clone, Debug, PartialEq)]
pub struct PackRequest {
    pub questions: Vec<PackQuestion>,
    pub state: Value,
    /// Images as (media type, standard base64), each fitted to the Setting `wire_system_one.image_edge_max`.
    pub images: Vec<(String, String)>,
}

/// One reply, parsed to its question (old `SeatAnswer` of `parse_answer`).
#[derive(Clone, Debug, PartialEq)]
pub struct PackReply {
    pub question: usize,
    pub answer: Value,
    pub probabilities: Vec<(String, f64)>,
}

/// Old `IMAGES_HEADER`: the wire's opt-in for images and Box questions, sent with every request that has one.
const IMAGES_HEADER: &str = "typesafe-danger-zone-images";
/// Old `TOKEN_CAP_STOP`: the top-level `stop` of a reply whose read stopped at its token cap (ruling L9-19-WIRE).
pub const TOKEN_CAP_STOP: &str = "token_cap";
/// Old `MAX_DECISION_QUESTION_TEXT_BYTES` of `oneiron-store/src/model_decision/types.rs`.
const QUESTION_TEXT_MAX_BYTES: usize = 16_384;

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// The question's answer contract (old `AnswerContract`, read from `contract` with its `kind`), checked as old
/// `AnswerContract::validate` checks it.
#[derive(Clone, Debug, PartialEq)]
enum Contract {
    Noul,
    Choice(Vec<String>),
    Score { min: f64, max: f64 },
    Box,
    Point,
}

/// A question row as the old `validate_remote` admits it: its text and a valid contract, or none (a local
/// abstention, never a refusal of the pack).
fn contract_of(row: &PackQuestion) -> Option<(&str, Contract)> {
    let text = row.question.get("text")?.as_str().filter(|text| !text.trim().is_empty() && text.len() <= QUESTION_TEXT_MAX_BYTES)?;
    let contract = row.question.get("contract")?;
    let contract = match contract.get("kind")?.as_str()? {
        "noul" => Contract::Noul,
        "choice" => {
            let options: Vec<String> = contract.get("options")?.as_array()?.iter().map(|o| o.as_str().map(str::to_owned)).collect::<Option<_>>()?;
            let distinct = options.iter().collect::<BTreeSet<_>>().len() == options.len();
            if options.is_empty() || options.iter().any(|o| o.is_empty() || o.len() > 256) || !distinct {
                return None;
            }
            Contract::Choice(options)
        }
        "score" => {
            let (min, max) = (contract.get("min")?.as_f64()?, contract.get("max")?.as_f64()?);
            if !min.is_finite() || !max.is_finite() || min >= max || row.score_levels.len() < 2 {
                return None;
            }
            Contract::Score { min, max }
        }
        "box" => Contract::Box,
        "point" => Contract::Point,
        _ => return None,
    };
    Some((text, contract))
}

/// The tag request's JSON text (CallKind::Tag) read as a pack request: `{"questions": [{"question", "score_levels"}],
/// "state", "images": [[media type, base64]]}`.
pub fn read_request(tag_request: &str) -> WireResult<PackRequest> {
    let value: Value = serde_json::from_str(tag_request).map_err(|_| invalid("system one request"))?;
    let questions = value.get("questions").and_then(Value::as_array).ok_or(invalid("questions"))?;
    let questions = questions
        .iter()
        .map(|row| {
            let question = row.get("question").cloned().ok_or(invalid("question"))?;
            let levels = row.get("score_levels").and_then(Value::as_array).map_or(Ok(Vec::new()), |levels| {
                levels.iter().map(|level| level.as_str().map(str::to_owned).ok_or(invalid("score level"))).collect()
            })?;
            Ok(PackQuestion { question, score_levels: levels })
        })
        .collect::<WireResult<Vec<_>>>()?;
    let images = value.get("images").and_then(Value::as_array).map_or(Ok(Vec::new()), |images| {
        images
            .iter()
            .map(|image| match image.as_array().map(Vec::as_slice) {
                Some([Value::String(media), Value::String(data)]) => Ok((media.clone(), data.clone())),
                _ => Err(invalid("image")),
            })
            .collect()
    })?;
    Ok(PackRequest { questions, state: value.get("state").cloned().unwrap_or(Value::Null), images })
}

/// Old `MAX_CRITERION_BYTES` of `oneiron-verb-wire/src/llm/decision/questions/criteria.rs`.
const CRITERION_MAX_BYTES: usize = 512;

/// The criteria triple a call's state carries as `criteria` (old `QuestionCriteria` of
/// `oneiron/src/llm/decision/questions/criteria.rs`): every line a yes needs, any line that makes a no, and the lines
/// that are never a reason to say no. Their count is no refusal (FIX 9915).
struct Criteria {
    yes_if_all: Vec<String>,
    no_if_any: Vec<String>,
    not_a_reason_to_say_no: Vec<String>,
}

impl Criteria {
    /// Old `from_state`: a `criteria` that is not a valid nonempty triple (unknown keys, a blank line, a line past
    /// [`CRITERION_MAX_BYTES`], a NUL) is the caller's own state, no rubric.
    fn from_state(state: &Value) -> Option<Criteria> {
        let criteria = state.get("criteria")?.as_object()?;
        if criteria.keys().any(|key| !["yes_if_all", "no_if_any", "not_a_reason_to_say_no"].contains(&key.as_str())) {
            return None;
        }
        let list = |key: &str| -> Option<Vec<String>> {
            match criteria.get(key) {
                None => Some(Vec::new()),
                Some(lines) => lines.as_array()?.iter().map(|line| line.as_str().map(str::to_owned)).collect(),
            }
        };
        let criteria = Criteria { yes_if_all: list("yes_if_all")?, no_if_any: list("no_if_any")?, not_a_reason_to_say_no: list("not_a_reason_to_say_no")? };
        let mut lines = criteria.yes_if_all.iter().chain(&criteria.no_if_any).chain(&criteria.not_a_reason_to_say_no).peekable();
        lines.peek()?;
        let valid = lines.all(|line| !line.trim().is_empty() && line.len() <= CRITERION_MAX_BYTES && !line.contains('\0'));
        valid.then_some(criteria)
    }

    /// Old `describe`, under `yes_means` and `no_means`.
    fn describe(&self, needs: &str, vetoes: &str) -> String {
        let mut parts = Vec::with_capacity(3);
        if !self.yes_if_all.is_empty() {
            parts.push(format!("{needs}{}.", self.yes_if_all.join("; ")));
        }
        if !self.no_if_any.is_empty() {
            parts.push(format!("{vetoes}{}.", self.no_if_any.join("; ")));
        }
        if !self.not_a_reason_to_say_no.is_empty() {
            parts.push(format!("Never a no on its own: {}.", self.not_a_reason_to_say_no.join("; ")));
        }
        parts.join(" ")
    }

    /// Old `rubric_for`: the triple worded for a contract's own form (FIX 2181).
    fn rubric_for(&self, contract: &Contract) -> String {
        let [needs, vetoes, never] = match contract {
            Contract::Noul => ["Yes only if all of these hold:", "No if any of these holds:", "Not a reason to say no:"],
            Contract::Choice(_) => [
                "Choose an option only if all of these hold for it:",
                "Never choose an option for which any of these holds:",
                "Not a reason to pass over an option:",
            ],
            Contract::Score { .. } => ["Score high only if all of these hold:", "Score low if any of these holds:", "Not a reason to score lower:"],
            Contract::Box | Contract::Point => [
                "The target is only where all of these hold:",
                "It is not the target where any of these holds:",
                "Not a reason to call the target absent:",
            ],
        };
        let mut rubric = String::from("Criteria:");
        for (head, lines) in [(needs, &self.yes_if_all), (vetoes, &self.no_if_any), (never, &self.not_a_reason_to_say_no)] {
            if lines.is_empty() {
                continue;
            }
            rubric.push('\n');
            rubric.push_str(head);
            for line in lines {
                rubric.push_str("\n- ");
                rubric.push_str(line);
            }
        }
        rubric
    }
}

/// Old `build_question`: the wire's kind and criteria of one question. A yes/no question's criteria say what a yes
/// and a no mean; any other reads them as the rubric of its own form after its instructions (FIX 2181).
fn build_question(text: &str, contract: &Contract, score_levels: &[String], state: &Value) -> Value {
    let triple = Criteria::from_state(state);
    let (kind, criteria) = match contract {
        Contract::Noul => ("noul", triple.as_ref().map(|c| json!({ "true": c.describe("Every one of these holds: ", "None of these holds: "), "false": c.describe("One of these fails: ", "One of these holds: ") }))),
        Contract::Choice(options) => ("choice", Some(Value::Object(options.iter().map(|o| (o.clone(), Value::Null)).collect()))),
        Contract::Score { .. } => ("score", Some(json!(score_levels))),
        // The wire has no point: a Point asks for a box, read as its centre.
        Contract::Box | Contract::Point => ("box", None),
    };
    let instructions = match triple.filter(|_| *contract != Contract::Noul) {
        Some(criteria) => format!("{text}\n\n{}", criteria.rubric_for(contract)),
        None => text.to_owned(),
    };
    let mut question = json!({ "type": kind, "instructions": instructions });
    if let Some(criteria) = criteria {
        question["criteria"] = criteria;
    }
    question
}

/// Old `NATIVE_BUDGET_KEY`: the body key that carries the call's time left to a server that takes a native budget.
pub const NATIVE_BUDGET_KEY: &str = "budget_ms";

/// Old `pack.rs` sealing, `build_questions` and `build_question`: one native request. `pinned_model` is the model
/// the body names (old `<model>-<version>`: the provider's own name of the offer), which the reply must name too;
/// `budget_ms` is the call's time left for a server that takes a native budget (whole milliseconds, rounded down by
/// the caller), and a call with none left is answered as timed out, unsent. `image_edge_max` is the Setting
/// `wire_system_one.image_edge_max` (old `MAX_IMAGE_EDGE`). NOT kept: the fitting of each image to it (the old
/// downscale needs an image codec this crate does not name) and, with it, an image's name in the state.
pub fn build_request(request: &PackRequest, pinned_model: &str, budget_ms: Option<u64>, image_edge_max: u32) -> WireResult<WireRequest> {
    let _ = image_edge_max;
    if pinned_model.trim().is_empty() {
        return Err(invalid("model pin"));
    }
    if budget_ms == Some(0) {
        return Err(Failure { detail: NATIVE_BUDGET_KEY.into(), ..Failure::of(FailureClass::Timeout) });
    }
    // Old `validate_pack_context`: the shared state is one object.
    if !request.state.is_object() {
        return Err(invalid("state"));
    }
    let mut questions = Map::new();
    for (index, row) in request.questions.iter().enumerate() {
        if let Some((text, contract)) = contract_of(row) {
            questions.insert(format!("q{index}"), build_question(text, &contract, &row.score_levels, &request.state));
        }
    }
    if questions.is_empty() {
        return Err(invalid("no valid question"));
    }
    let mut assets = Map::new();
    for (index, (media_type, data)) in request.images.iter().enumerate() {
        let format = media_type.strip_prefix("image/").unwrap_or(media_type);
        assets.insert(format!("oneiron-image-{index}"), json!({ "type": "image", "format": format, "data_base64": data }));
    }
    let images = !assets.is_empty() || questions.values().any(|question| question["type"] == "box");
    let mut body = json!({ "model": pinned_model, "state": request.state, "questions": questions });
    if !assets.is_empty() {
        body["assets"] = Value::Object(assets);
    }
    if let Some(ms) = budget_ms {
        body[NATIVE_BUDGET_KEY] = json!(ms);
    }
    let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
    if images {
        headers.push((IMAGES_HEADER.to_owned(), "true".to_owned()));
    }
    Ok(WireRequest { method: "POST".into(), path: PATH.into(), query: Vec::new(), headers, body: body.to_string().into_bytes() })
}

/// Old `valid_probabilities`: every value finite and within 0..=1.
fn valid_probabilities(probabilities: &Map<String, Value>) -> bool {
    probabilities.values().all(|v| v.as_f64().is_some_and(|p| p.is_finite() && (0.0..=1.0).contains(&p)))
}

/// Old `stopped_at_token_cap`: the reply says its server stopped at its token cap before an answer.
fn stopped_at_token_cap(body: &[u8]) -> bool {
    serde_json::from_slice::<Value>(body).is_ok_and(|reply| reply.get("stop").and_then(Value::as_str) == Some(TOKEN_CAP_STOP))
}

fn probabilities_of(value: &Value) -> Option<&Map<String, Value>> {
    value.get("probabilities").and_then(Value::as_object).filter(|probs| valid_probabilities(probs))
}

/// Old `parse_prediction`: one answer against its question's contract, as `(answer, probability, probabilities)`.
fn parse_prediction(value: &Value, contract: &Contract, score_levels: &[String]) -> Option<(Value, f64, Vec<(String, f64)>)> {
    let kind = value.get("type")?.as_str()?;
    let confidence = || value.get("confidence").and_then(Value::as_f64);
    let listed = |probs: &Map<String, Value>| probs.iter().filter_map(|(k, v)| Some((k.clone(), v.as_f64()?))).collect::<Vec<_>>();
    let (answer, probability, probabilities) = match (contract, kind) {
        (Contract::Noul, "noul") => {
            let p = value.get("noul")?.as_f64()?;
            (json!({ "noul": p >= 0.5 }), p, Vec::new())
        }
        (Contract::Choice(options), "choice") => {
            let choice = value.get("choice")?.as_str()?;
            let probs = probabilities_of(value)?;
            if !options.iter().any(|o| o == choice) || probs.len() != options.len() || options.iter().any(|o| !probs.contains_key(o)) {
                return None;
            }
            (json!({ "choice": choice }), confidence()?, listed(probs))
        }
        (Contract::Score { min, max }, "score") => {
            let score = value.get("score")?.as_f64()?;
            let ceiling = (score_levels.len() - 1) as f64;
            if !score.is_finite() || !(0.0..=ceiling).contains(&score) {
                return None;
            }
            let probs = probabilities_of(value)?;
            if probs.len() != score_levels.len() || (0..score_levels.len()).any(|i| !probs.contains_key(&i.to_string())) {
                return None;
            }
            let legend = value.get("legend")?.as_object()?;
            if legend.len() != score_levels.len() || score_levels.iter().enumerate().any(|(i, label)| legend.get(&i.to_string()).and_then(Value::as_str) != Some(label)) {
                return None;
            }
            // Exact endpoints stay exact; the weighted interior avoids overflow in (max-min) for opposite-sign bounds.
            let mapped = if score == 0.0 {
                *min
            } else if score == ceiling {
                *max
            } else {
                let t = score / ceiling;
                ((1.0 - t) * min + t * max).clamp(*min, *max)
            };
            if !mapped.is_finite() {
                return None;
            }
            (json!({ "score": mapped }), confidence()?, listed(probs))
        }
        (Contract::Box | Contract::Point, "box") => {
            // The wire always answers a box; a target reported absent is null.
            let found = match value.get("box")? {
                Value::Null => None,
                edges => {
                    let edge = |key: &str| edges.get(key).and_then(Value::as_f64);
                    let (top, bottom, left, right) = (edge("top")?, edge("bottom")?, edge("left")?, edge("right")?);
                    let unknown = edges.as_object()?.keys().any(|k| !["top", "bottom", "left", "right"].contains(&k.as_str()));
                    let valid = [top, bottom, left, right].iter().all(|e| e.is_finite() && (0.0..=1.0).contains(e)) && top < bottom && left < right;
                    if unknown || !valid {
                        return None;
                    }
                    Some((top, bottom, left, right))
                }
            };
            let answer = match (contract, found) {
                (Contract::Point, Some((top, bottom, left, right))) => json!({ "point": { "x": (left + right) / 2.0, "y": (top + bottom) / 2.0 } }),
                (Contract::Point, None) => json!({ "point": null }),
                (_, Some((top, bottom, left, right))) => json!({ "box": { "top": top, "bottom": bottom, "left": left, "right": right } }),
                (_, None) => json!({ "box": null }),
            };
            (answer, confidence()?, Vec::new())
        }
        _ => return None,
    };
    (probability.is_finite() && (0.0..=1.0).contains(&probability)).then_some((answer, probability, probabilities))
}

/// Old `parse_answer`, `parse_prediction`, `valid_probabilities` and `stopped_at_token_cap`: each reply to its
/// question. `response_max_bytes` is the Setting `wire_system_one.response_max_bytes` (old `MAX_RESPONSE_BYTES`). A
/// malformed or missing row leaves its question out (an abstention); the others stand. The answer holds the old
/// `DecisionAnswer` and its probability: `{"noul"|"choice"|"score"|"box"|"point": ..., "probability": p}`.
/// A reply that names another model than `pinned_model` is refused whole (old: `wire.model != model`).
pub fn parse_replies(reply: WireReply<'_>, request: &PackRequest, pinned_model: &str, response_max_bytes: usize) -> WireResult<Vec<PackReply>> {
    if !(200..300).contains(&reply.status) {
        return Err(classify_status(reply));
    }
    if reply.body.len() > response_max_bytes {
        return Err(invalid("wire_system_one.response_max_bytes"));
    }
    if stopped_at_token_cap(reply.body) {
        // The house read's own token cap: the ladder steps up past it (ruling L2-31-ROUTE).
        return Err(Failure { detail: TOKEN_CAP_STOP.into(), ..Failure::of(FailureClass::Empty) });
    }
    let wire: Value = serde_json::from_slice(reply.body).map_err(|_| invalid("system one reply"))?;
    if wire.get("model").and_then(Value::as_str) != Some(pinned_model) {
        return Err(invalid("model pin"));
    }
    let answers = wire.get("answers").and_then(Value::as_object).ok_or(invalid("answers"))?;
    let mut replies = Vec::new();
    for (index, row) in request.questions.iter().enumerate() {
        let Some((_, contract)) = contract_of(row) else { continue };
        let Some(value) = answers.get(&format!("q{index}")) else { continue };
        if let Some((mut answer, probability, probabilities)) = parse_prediction(value, &contract, &row.score_levels) {
            answer["probability"] = json!(probability);
            replies.push(PackReply { question: index, answer, probabilities });
        }
    }
    Ok(replies)
}

/// A status of System One's server as one failure (old `ask_pack`): 5xx and 429 may go again; every other refuses.
pub fn classify_status(reply: WireReply<'_>) -> Failure {
    if reply.status >= 500 || reply.status == 429 {
        Failure { detail: format!("status {}", reply.status), ..Failure::of(FailureClass::ServerError) }
    } else {
        invalid(&format!("status {}", reply.status))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack() -> PackRequest {
        let question = |contract: Value| PackQuestion { question: json!({ "text": "Is it?", "contract": contract }), score_levels: vec!["low".into(), "mid".into(), "high".into()] };
        PackRequest {
            questions: vec![
                question(json!({ "kind": "noul" })),
                question(json!({ "kind": "choice", "options": ["a", "b"] })),
                question(json!({ "kind": "score", "min": -10.0, "max": 10.0 })),
                question(json!({ "kind": "point" })),
                question(json!({ "kind": "choice", "options": ["a", "a"] })),
            ],
            state: json!({ "note": "x" }),
            images: vec![("image/png".into(), "AAAA".into())],
        }
    }

    fn reply(body: &Value) -> Vec<u8> {
        body.to_string().into_bytes()
    }

    #[test]
    fn one_request_carries_every_valid_question_and_an_invalid_row_stays_local() {
        let request = build_request(&pack(), "stand-in-model-v1", None, 1_568).unwrap();
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        let questions = body["questions"].as_object().unwrap();
        assert_eq!(questions.keys().cloned().collect::<Vec<_>>(), ["q0", "q1", "q2", "q3"]);
        assert_eq!(body["questions"]["q3"]["type"], "box");
        assert!(request.headers.iter().any(|(name, _)| name == IMAGES_HEADER));
        let mut empty = pack();
        empty.questions.truncate(0);
        assert!(build_request(&empty, "stand-in-model-v1", None, 1_568).is_err());
        let mut bad_state = pack();
        bad_state.state = json!([]);
        assert!(build_request(&bad_state, "stand-in-model-v1", None, 1_568).is_err());
        let text = json!({ "questions": [{ "question": { "text": "q", "contract": { "kind": "noul" } } }], "state": {}, "images": [["image/png", "AA"]] }).to_string();
        assert_eq!(read_request(&text).unwrap().images.len(), 1);
    }

    #[test]
    fn each_reply_is_read_against_its_question_and_a_malformed_one_does_not_discard_the_others() {
        let body = reply(&json!({ "model": "stand-in-model-v1", "answers": {
            "q0": { "type": "noul", "noul": 0.8 },
            "q1": { "type": "choice", "choice": "b", "probabilities": { "a": 0.1, "b": 1.5 }, "confidence": 0.9 },
            "q2": { "type": "score", "score": 1.0, "probabilities": { "0": 0.1, "1": 0.8, "2": 0.1 }, "legend": { "0": "low", "1": "mid", "2": "high" }, "confidence": 0.7 },
            "q3": { "type": "box", "box": { "top": 0.2, "bottom": 0.4, "left": 0.1, "right": 0.3 }, "confidence": 0.6 },
        } }));
        let replies = parse_replies(WireReply { status: 200, headers: &[], body: &body }, &pack(), "stand-in-model-v1", 65_536).unwrap();
        assert_eq!(replies.iter().map(|r| r.question).collect::<Vec<_>>(), [0, 2, 3]);
        assert_eq!(replies[0].answer["noul"], true);
        assert_eq!(replies[1].answer["score"], 0.0);
        assert!((replies[2].answer["point"]["x"].as_f64().unwrap() - 0.2).abs() < 1e-9);
    }

    #[test]
    fn a_score_maps_its_endpoints_exactly_and_a_bad_legend_or_probability_is_refused() {
        let levels: Vec<String> = vec!["low".into(), "high".into()];
        let contract = Contract::Score { min: -f64::MAX, max: f64::MAX };
        let answer = |score: f64, legend: Value, confidence: f64| json!({ "type": "score", "score": score, "probabilities": { "0": 0.5, "1": 0.5 }, "legend": legend, "confidence": confidence });
        let legend = json!({ "0": "low", "1": "high" });
        assert_eq!(parse_prediction(&answer(1.0, legend.clone(), 0.5), &contract, &levels).unwrap().0["score"], f64::MAX);
        assert!(parse_prediction(&answer(1.0, json!({ "0": "low", "1": "mid" }), 0.5), &contract, &levels).is_none());
        assert!(parse_prediction(&answer(2.0, legend.clone(), 0.5), &contract, &levels).is_none());
        assert!(parse_prediction(&answer(1.0, legend, 1.5), &contract, &levels).is_none());
        let inverted = json!({ "type": "box", "box": { "top": 0.5, "bottom": 0.4, "left": 0.1, "right": 0.3 }, "confidence": 0.6 });
        assert!(parse_prediction(&inverted, &Contract::Box, &[]).is_none());
        assert_eq!(parse_prediction(&json!({ "type": "box", "box": null, "confidence": 0.2 }), &Contract::Box, &[]).unwrap().0["box"], Value::Null);
    }

    #[test]
    fn criteria_say_what_a_yes_means_and_are_the_rubric_of_any_other_form_fix_2181() {
        let state = json!({ "criteria": { "yes_if_all": ["it is red"], "no_if_any": ["it is broken"] } });
        let noul = build_question("Is it?", &Contract::Noul, &[], &state);
        assert_eq!(noul["criteria"]["true"], "Every one of these holds: it is red. None of these holds: it is broken.");
        assert_eq!(noul["instructions"], "Is it?");
        let score = build_question("How red?", &Contract::Score { min: 0.0, max: 1.0 }, &["low".into(), "high".into()], &state);
        assert_eq!(score["instructions"], "How red?\n\nCriteria:\nScore high only if all of these hold:\n- it is red\nScore low if any of these holds:\n- it is broken");
        // Not a valid triple: the caller's own state, no rubric.
        for bad in [json!({ "criteria": { "yes_if_all": [" "] } }), json!({ "criteria": { "other": ["x"] } }), json!({ "criteria": {} })] {
            assert_eq!(build_question("Q", &Contract::Box, &[], &bad)["instructions"], "Q");
        }
        let many = json!({ "criteria": { "yes_if_all": vec!["x"; 500] } });
        assert!(build_question("Q", &Contract::Noul, &[], &many)["criteria"]["true"].is_string());
    }

    /// Old test `negative_recheck_preserves_pin_and_complete_wrong_revision_is_refused`, its pin half.
    #[test]
    fn the_body_names_the_pinned_model_and_a_reply_that_names_another_is_refused_whole() {
        let sent: Value = serde_json::from_slice(&build_request(&pack(), "stand-in-model-v1", Some(1_500), 1_568).unwrap().body).unwrap();
        assert_eq!((sent["model"].as_str(), sent[NATIVE_BUDGET_KEY].as_u64()), (Some("stand-in-model-v1"), Some(1_500)));
        let unsealed: Value = serde_json::from_slice(&build_request(&pack(), "stand-in-model-v1", None, 1_568).unwrap().body).unwrap();
        assert!(unsealed.get(NATIVE_BUDGET_KEY).is_none(), "no budget for a server that takes none");
        assert!(build_request(&pack(), " ", None, 1_568).is_err(), "a request with no pin is not built");
        assert_eq!(build_request(&pack(), "stand-in-model-v1", Some(0), 1_568).unwrap_err().class, FailureClass::Timeout, "out of time: unsent");
        let read = |model: Value| parse_replies(WireReply { status: 200, headers: &[], body: &reply(&json!({ "model": model, "answers": { "q0": { "type": "noul", "noul": 0.8 } } })) }, &pack(), "stand-in-model-v1", 65_536);
        assert_eq!(read(json!("stand-in-model-v1")).unwrap().len(), 1);
        assert_eq!(read(json!("stand-in-model-v2")).unwrap_err().detail, "model pin");
        assert_eq!(read(Value::Null).unwrap_err().detail, "model pin");
    }

    #[test]
    fn a_token_cap_a_long_body_and_a_status_are_failures_of_their_class() {
        let read = |status: u16, body: &[u8], max: usize| parse_replies(WireReply { status, headers: &[], body }, &pack(), "stand-in-model-v1", max).unwrap_err();
        assert_eq!(read(200, &reply(&json!({ "stop": "token_cap" })), 65_536).detail, TOKEN_CAP_STOP);
        assert_eq!(read(200, &reply(&json!({ "answers": {} })), 4).detail, "wire_system_one.response_max_bytes");
        assert_eq!(read(503, b"", 65_536).class, FailureClass::ServerError);
        assert_eq!(read(429, b"", 65_536).class, FailureClass::ServerError);
        assert_eq!(read(400, b"", 65_536).class, FailureClass::InvalidRequest);
    }
}
