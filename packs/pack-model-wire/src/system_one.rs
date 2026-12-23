// PORTED FROM crates/oneiron-llm/src/systemone/pack.rs @ fc850abbb26
//! System One's packing: many typed questions in one native request. PORT, values in and out, of
//! `crates/oneiron-llm/src/systemone/pack.rs` (179) and of `build_question` of `systemone/mod.rs` (695), with the
//! cases of `systemone/tests.rs` (208). Its own HTTPS client, bearer and connect wait (`mod.rs` lines 427 to 448)
//! are not carried: the request is the broker's.

use crate::forms::{Failure, FailureClass, WireRequest, WireResult};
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

/// Old `IMAGES_HEADER`: the wire's opt-in for images and Box questions, sent with every request that has one.
const IMAGES_HEADER: &str = "typesafe-danger-zone-images";

fn invalid(detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(FailureClass::InvalidRequest) }
}

/// The question's answer contract (old `AnswerContract`, read from `contract` with its `kind`), checked as old
/// `AnswerContract::validate` checks it.
#[derive(Clone, Debug, PartialEq)]
enum Contract {
    Noul,
    Choice(Vec<String>),
    Score,
    Box,
    Point,
}

/// A question row as the old `validate_remote` admits it: its text and a valid contract, or none (a local
/// abstention, never a refusal of the pack). A text of any length is asked (old `MAX_DECISION_QUESTION_TEXT_BYTES`
/// dropped one over 16,384 bytes).
fn contract_of(row: &PackQuestion) -> Option<(&str, Contract)> {
    let text = row
        .question
        .get("text")?
        .as_str()
        .filter(|text| !text.trim().is_empty())?;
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
            Contract::Score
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
            Contract::Score => ["Score high only if all of these hold:", "Score low if any of these holds:", "Not a reason to score lower:"],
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
        Contract::Score => ("score", Some(json!(score_levels))),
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
/// the body names (old `<model>-<version>`: the provider's own name of the offer);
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
    fn criteria_say_what_a_yes_means_and_are_the_rubric_of_any_other_form_fix_2181() {
        let state = json!({ "criteria": { "yes_if_all": ["it is red"], "no_if_any": ["it is broken"] } });
        let noul = build_question("Is it?", &Contract::Noul, &[], &state);
        assert_eq!(noul["criteria"]["true"], "Every one of these holds: it is red. None of these holds: it is broken.");
        assert_eq!(noul["instructions"], "Is it?");
        let levels: [String; 2] = ["low".into(), "high".into()];
        let score = build_question("How red?", &Contract::Score, &levels, &state);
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
    fn the_body_names_the_pinned_model_and_a_request_with_none_or_no_time_left_is_not_built() {
        let sent: Value = serde_json::from_slice(&build_request(&pack(), "stand-in-model-v1", Some(1_500), 1_568).unwrap().body).unwrap();
        assert_eq!((sent["model"].as_str(), sent[NATIVE_BUDGET_KEY].as_u64()), (Some("stand-in-model-v1"), Some(1_500)));
        let unsealed: Value = serde_json::from_slice(&build_request(&pack(), "stand-in-model-v1", None, 1_568).unwrap().body).unwrap();
        assert!(unsealed.get(NATIVE_BUDGET_KEY).is_none(), "no budget for a server that takes none");
        assert!(build_request(&pack(), " ", None, 1_568).is_err(), "a request with no pin is not built");
        assert_eq!(build_request(&pack(), "stand-in-model-v1", Some(0), 1_568).unwrap_err().class, FailureClass::Timeout, "out of time: unsent");
    }
}
