//! Owner-side door method `project_frame` (row company-signed-seat-and-home).
//!
//! Only reachable on `Side::Owners`. Accepts strictly `{}`, `{"card": ID}`, or `{"lead": PERSON}`
//! and prints `{project, place}` plus `args_raw` (hex) when signing. Never signs arbitrary bytes
//! and never returns key material.

use super::{refused, unquoted, unquoted_text};
use crate::Host;
use core_gate::company_frame::{CardId, CompanyFrameRequest};
use core_people::PersonId;
use serde_json::value::RawValue;
use serde_json::{Value, json};

fn parse_request(
    raw: Option<&RawValue>,
) -> Result<CompanyFrameRequest, (i64, String, Option<Value>)> {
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
    Err((
        -32602,
        "project_frame takes {}, {\"card\": ID}, or {\"lead\": PERSON}".to_string(),
        None,
    ))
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
    use core_base::fingerprint::{Id, Purpose};
    use serde_json::{Value, json};

    fn open_host(dir: &tempfile::TempDir) -> Host {
        let opening = Opening {
            first_person: "Owner".into(),
            ..Opening::on_this_machine(dir.path().join("data"), dir.path().join("keys"))
        };
        Host::open(opening).expect("host opens")
    }

    fn ask(host: &mut Host, side: Side, method: &str, params: Value) -> Value {
        let line =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let (reply, _) = host.answer_line(&line, side, None);
        serde_json::from_str(&reply).expect("valid JSON-RPC reply")
    }

    #[test]
    fn seat_side_project_frame_requests_are_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);
        let dummy = Id::of(Purpose::new("test.door.company_frame"), &[b"x"]).to_hex();

        for params in [json!({}), json!({"card": dummy}), json!({"lead": dummy})] {
            let reply = ask(&mut host, Side::Seats, "project_frame", params);
            assert!(reply.get("result").is_none(), "seats side must not succeed");
            assert_eq!(
                reply.pointer("/error/data/word").and_then(Value::as_str),
                Some(NOT_THE_OWNERS_SIDE),
                "unexpected seat-side reply: {reply}"
            );
        }
    }

    #[test]
    fn owner_side_rejects_arbitrary_inputs_and_exposes_no_key() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);

        let root = ask(&mut host, Side::Owners, "project_frame", json!({}));
        let res = root.get("result").expect("root result");
        let obj = res.as_object().expect("JSON object");
        assert!(obj.get("project").and_then(Value::as_str).is_some());
        assert!(obj.get("place").and_then(Value::as_object).is_some());
        assert!(obj.get("args_raw").is_none(), "no args_raw on root read");
        assert_eq!(obj.len(), 2, "no key or extra fields returned");

        let dummy = Id::of(Purpose::new("test.door.company_frame"), &[b"y"]).to_hex();
        for bad in [
            json!({"bytes": "deadbeef"}),
            json!({"card": dummy, "lead": dummy}),
            json!({"card": Value::Null}),
            json!({"lead": Value::Null}),
            json!({"card": "not-hex"}),
            json!({"lead": "not-hex"}),
            json!({"extra": 1}),
        ] {
            let reply = ask(&mut host, Side::Owners, "project_frame", bad.clone());
            assert_eq!(
                reply.pointer("/error/code").and_then(Value::as_i64),
                Some(-32602),
                "bad params {bad} should be rejected with -32602, got {reply}"
            );
        }
    }

    #[test]
    fn owner_side_frames_and_runs_child_start_and_root_lead() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut host = open_host(&dir);
        let owner = host.gate.first_person().expect("owner").0.to_hex();

        let root = ask(&mut host, Side::Owners, "project_frame", json!({}))["result"].clone();
        let root_id = root["project"].as_str().expect("root id").to_string();
        let root_place = root["place"].clone();
        let world = root_place["world"].as_str().expect("world").to_string();

        // Admit two agents.
        let inv1 = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({
                "verb": "people.invite",
                "call": "inv1",
                "args": {"kind": "Agent", "label": "lead1", "lasts": 86400000, "by_link": false, "asks_account": false}
            }),
        );
        let agent1 = inv1["result"]["output"]["person"]
            .as_str()
            .expect("agent1")
            .to_string();
        let inv1_id = inv1["result"]["output"]["invitation"]
            .as_str()
            .expect("inv1_id");
        let acc1 = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({"verb": "people.accept", "call": "acc1", "args": {"invitation": inv1_id}}),
        );
        assert_eq!(acc1["result"]["answer"], "done");

        let inv2 = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({
                "verb": "people.invite",
                "call": "inv2",
                "args": {"kind": "Agent", "label": "lead2", "lasts": 86400000, "by_link": false, "asks_account": false}
            }),
        );
        let agent2 = inv2["result"]["output"]["person"]
            .as_str()
            .expect("agent2")
            .to_string();
        let inv2_id = inv2["result"]["output"]["invitation"]
            .as_str()
            .expect("inv2_id");
        let acc2 = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({"verb": "people.accept", "call": "acc2", "args": {"invitation": inv2_id}}),
        );
        assert_eq!(acc2["result"]["answer"], "done");

        // Propose child card under root in root's world.
        let prop = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({
                "verb": "project.propose",
                "call": "propose-co",
                "args": {
                    "card": {
                        "name": "atelier",
                        "goal": null,
                        "lead": agent1,
                        "board": [owner],
                        "members": [owner, agent1],
                        "parents": [root_id],
                        "world": world,
                        "slice": {"places": null, "powers": null}
                    },
                    "shown_to": owner
                }
            }),
        );
        assert_eq!(prop["result"]["answer"], "done", "{prop}");
        let card_id = prop["result"]["output"]
            .as_str()
            .expect("card_id")
            .to_string();

        // Frame card and start child project.
        let card_frame = ask(
            &mut host,
            Side::Owners,
            "project_frame",
            json!({"card": card_id}),
        )["result"]
            .clone();
        let child_id = card_frame["project"]
            .as_str()
            .expect("child_id")
            .to_string();
        let child_place = card_frame["place"].clone();
        assert_eq!(child_place["project"], json!({"One": child_id}));
        let start_args_raw = card_frame["args_raw"].as_str().expect("args_raw");

        let started = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({"verb": "project.start", "call": "start-co", "args_raw": start_args_raw}),
        );
        assert_eq!(started["result"]["answer"], "done", "{started}");
        let home_room = started["result"]["output"]["home_room"]
            .as_str()
            .expect("home_room")
            .to_string();

        // Default Owner scope.read_rooms lists the real home room.
        let rooms = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({"verb": "scope.read_rooms", "call": "rooms"}),
        );
        assert_eq!(rooms["result"]["answer"], "done", "{rooms}");
        let listed = rooms["result"]["output"].as_array().expect("rooms list");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["room"], home_room);
        assert_eq!(listed[0]["place"], child_place);

        // Name agent2 as root lead and verify project.read_root_lead and Owner on board.
        let lead_frame = ask(
            &mut host,
            Side::Owners,
            "project_frame",
            json!({"lead": agent2}),
        )["result"]
            .clone();
        assert_eq!(lead_frame["project"], root_id);
        assert_eq!(lead_frame["place"], root_place);
        let revise_args_raw = lead_frame["args_raw"].as_str().expect("lead args_raw");
        let revised = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({
                "verb": "project.revise",
                "call": "revise-root",
                "place": root_place,
                "args_raw": revise_args_raw
            }),
        );
        assert_eq!(revised["result"]["answer"], "done", "{revised}");

        let got_lead = ask(
            &mut host,
            Side::Owners,
            "call",
            json!({"verb": "project.read_root_lead", "call": "read-root-lead"}),
        );
        assert_eq!(got_lead["result"]["output"], agent2);
    }
}
