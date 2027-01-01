//! Owner-side door method `project_frame` (rows company-signed-seat-and-home and
//! the-owners-door-signs-a-change-of-a-projects-members).
//!
//! Only reachable on `Side::Owners`. Accepts strictly `{}`, `{"card": ID}`, `{"lead": PERSON}`, or
//! `{"project": ID, "add_members"?: [PERSON], "remove_members"?: [PERSON], "lead"?: PERSON}` and
//! prints `{project, place}` plus `args_raw` (hex) when signing. Never signs arbitrary bytes and
//! never returns key material.

use super::{refused, unquoted, unquoted_text};
use crate::Host;
use core_gate::company_frame::{CardId, CompanyFrameRequest, ProjectId, SeatChange};
use core_people::PersonId;
use serde_json::value::RawValue;
use serde_json::{Value, json};

const EXPECTED_FORMS: &str = concat!(
    "project_frame takes {}, {\"card\": ID}, {\"lead\": PERSON}, or ",
    "{\"project\": ID, \"add_members\"?: [PERSON], ",
    "\"remove_members\"?: [PERSON], \"lead\"?: PERSON}"
);

type ParseError = (i64, String, Option<Value>);

fn parse_person_list(
    map: &serde_json::Map<String, Value>,
    field: &str,
) -> Result<Vec<PersonId>, ParseError> {
    let Some(val) = map.get(field) else {
        return Ok(Vec::new());
    };
    serde_json::from_value::<Vec<PersonId>>(val.clone()).map_err(|e| {
        (
            -32602,
            format!(
                "{field} is no list of person ids: {}",
                unquoted(&e.to_string(), val)
            ),
            None,
        )
    })
}

fn parse_seats_request(
    map: &serde_json::Map<String, Value>,
    project_val: &Value,
) -> Result<CompanyFrameRequest, ParseError> {
    let project: ProjectId = serde_json::from_value(project_val.clone()).map_err(|e| {
        (
            -32602,
            format!(
                "project is no project id: {}",
                unquoted(&e.to_string(), project_val)
            ),
            None,
        )
    })?;
    let unknown_key = map.keys().any(|k| {
        !matches!(
            k.as_str(),
            "project" | "add_members" | "remove_members" | "lead"
        )
    });
    if unknown_key {
        return Err((-32602, EXPECTED_FORMS.to_string(), None));
    }
    let add_members = parse_person_list(map, "add_members")?;
    let remove_members = parse_person_list(map, "remove_members")?;
    let lead = match map.get("lead") {
        Some(val) => Some(
            serde_json::from_value::<PersonId>(val.clone()).map_err(|e| {
                (
                    -32602,
                    format!("lead is no person id: {}", unquoted(&e.to_string(), val)),
                    None,
                )
            })?,
        ),
        None => None,
    };
    let change = SeatChange::new(project, add_members, remove_members, lead).map_err(refused)?;
    Ok(CompanyFrameRequest::Seats(change))
}

fn parse_request(raw: Option<&RawValue>) -> Result<CompanyFrameRequest, ParseError> {
    let Some(raw) = raw else {
        return Ok(CompanyFrameRequest::Root);
    };
    let value: Value = serde_json::from_str(raw.get()).map_err(|e| {
        (
            -32602,
            format!("the params do not read: {}", unquoted_text(&e, raw.get())),
            None,
        )
    })?;
    let Some(map) = value.as_object() else {
        return Err((
            -32602,
            "project_frame expects a JSON object".to_string(),
            None,
        ));
    };
    if map.is_empty() {
        return Ok(CompanyFrameRequest::Root);
    }
    if map.len() == 1 {
        if let Some(card_val) = map.get("card") {
            let card: CardId = serde_json::from_value(card_val.clone()).map_err(|e| {
                (
                    -32602,
                    format!("card is no card id: {}", unquoted(&e.to_string(), card_val)),
                    None,
                )
            })?;
            return Ok(CompanyFrameRequest::Card(card));
        }
        if let Some(lead_val) = map.get("lead") {
            let lead: PersonId = serde_json::from_value(lead_val.clone()).map_err(|e| {
                (
                    -32602,
                    format!(
                        "lead is no person id: {}",
                        unquoted(&e.to_string(), lead_val)
                    ),
                    None,
                )
            })?;
            return Ok(CompanyFrameRequest::Lead(lead));
        }
    }
    if let Some(project_val) = map.get("project") {
        return parse_seats_request(map, project_val);
    }
    Err((-32602, EXPECTED_FORMS.to_string(), None))
}

impl Host {
    pub(super) fn door_project_frame(
        &mut self,
        raw: Option<&RawValue>,
    ) -> Result<Value, (i64, String, Option<Value>)> {
        let request = parse_request(raw)?;
        let frame = self
            .gate
            .company_frame(request, self.clock.now().recording)
            .map_err(refused)?;
        let mut out = json!({
            "project": frame.project.0.to_hex(),
            "place": serde_json::to_value(&frame.place).unwrap_or(Value::Null),
        });
        if let Some(args_raw) = frame.args_raw {
            out["args_raw"] = Value::String(core_base::hex::encode(&args_raw));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{NOT_THE_OWNERS_SIDE, Side};
    use crate::{Host, Opening};
    use serde_json::{Value, json};

    // Guards against the seats side minting signed project frames meant for the Owner alone.
    #[test]
    fn project_frame_requests_from_the_seats_side_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let opening = Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"));
        let mut host = Host::open(Opening {
            first_person: "Owner".into(),
            ..opening
        })
        .unwrap();
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "project_frame", "params": {}});
        let (reply, _) = host.answer_line(&line.to_string(), Side::Seats, None);
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("result").is_none(), "{reply}");
        assert_eq!(
            reply.pointer("/error/data/word").and_then(Value::as_str),
            Some(NOT_THE_OWNERS_SIDE),
            "{reply}"
        );
    }
}
