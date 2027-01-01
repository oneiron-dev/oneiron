//! The Unix door's two wire forms and the record it writes before returning an answer.
use host_node::door::{self, OwnKey};
use proofs_host::program::{Home, read, text, with};
use serde_json::{Value, json};

#[test]
fn door_call_omit_raw_and_wire_compact_skip_output_raw_while_default_preserves_it() {
    let home = Home::with(&["talk"]);
    let room = home.room(&[]);
    let key = home.owner_key("reader").key();
    let read = json!({
        "verb": "talk.read.room", "place": home.place,
        "args": {"room": room, "after": null, "rows": 1}
    });
    let ordinary = home.ask("call", read.clone());
    let result = &ordinary["result"];
    assert_eq!(result["answer"], "done", "{ordinary}");
    assert!(result["output"]["turns"].is_array());
    assert!(!text(&result["output_raw"]).is_empty());
    let check = |answer: &Value, compact: bool| {
        let got = &answer["result"];
        assert_eq!(got["answer"], "done", "{answer}");
        assert_eq!(got["output"], result["output"]);
        assert!(got["receipt"].is_object());
        let expected = (!compact).then_some(&result["output_raw"]);
        assert_eq!(got.get("output_raw"), expected);
    };
    for (option, compact) in [
        (json!({}), false),
        (json!({"omit_raw": false}), false),
        (json!({"omit_raw": true}), true),
        (json!({"wire": "compact"}), true),
    ] {
        check(&home.ask("call", with(&read, option.clone())), compact);

        // A run of two proved reads, then serial items. The option applies to a line or just one item.
        let mut calls: Vec<_> = door::fresh_proofs_as(&home.door, &key, 2)
            .unwrap()
            .into_iter()
            .map(|(call, proof)| with(&read, json!({"call": call, "as": proof})))
            .collect();
        calls[1]["wire"] = json!("compact");
        calls.push(read.clone());
        calls.push(with(&read, json!({"omit_raw": true})));
        let batch = home.ask("calls", with(&option, json!({"calls": calls})));
        let answers = batch["result"]["answers"].as_array().unwrap();
        assert_eq!(answers.len(), 4);
        for (i, answer) in answers.iter().enumerate() {
            check(answer, compact || i == 1 || i == 3);
        }
    }
}

#[test]
fn door_answer_meta_matches_legacy_log_format_for_done_held_refused_and_calls_batches() {
    let mut home = Home::with_env(&[], &[(door::TURN_TRACE_VAR, "1")]);
    let seat = home.seat("reader");
    home.member(&seat);
    let (call, proof) = door::fresh_proofs_as(&home.door, &seat.key(), 1)
        .unwrap()
        .remove(0);
    let read_own = json!({"verb": "people.read_own", "args": null});
    let missing = json!({"verb": "setting.read", "args": "test.no_such_key"});
    let enrol =
        OwnKey::in_memory().enrol_args(read(&home.status["vault"]), read(home.first_person()));
    let done = home.ask("call", read_own.clone());
    assert_eq!(done["result"]["answer"], "done", "{done}");
    let held = home.ask("call", json!({"verb": "people.enrol_key", "args": enrol}));
    assert_eq!(held["result"]["answer"], "held", "{held}");
    let refused = home.ask("call", missing.clone());
    assert!(refused["error"]["data"]["receipt"].is_object(), "{refused}");
    let batch = home.ask("calls", json!({"calls": [
        {"verb": "not a\nname"}, read_own, missing,
        {"call": call, "as": proof, "verb": "people.read_own", "place": home.place, "args": null}
    ]}));
    let answers = &batch["result"]["answers"];
    assert_eq!(answers.as_array().unwrap().len(), 4);
    assert!(answers[0]["error"].is_object());
    assert!(
        answers[2]["error"]["data"]["receipt"].is_object(),
        "{batch}"
    );
    assert_eq!(answers[1]["result"]["output"], *home.first_person());
    assert_eq!(answers[3]["result"]["output"], seat.id, "{batch}");
    let stop = home.ask("stop", json!({}));
    home.ended(); // The final log must include the stop itself.

    let log: Vec<_> = home
        .said_lines("door.")
        .into_iter()
        .filter(|line| line.starts_with("door.open:") || line.starts_with("door.call:"))
        .collect();
    let requests = [
        ("call", vec![("people.read_own", &done)]),
        ("call", vec![("people.enrol_key", &held)]),
        ("call", vec![("setting.read", &refused)]),
        (
            "calls",
            vec![
                ("-", &answers[0]),
                ("people.read_own", &answers[1]),
                ("setting.read", &answers[2]),
                ("people.read_own", &answers[3]),
            ],
        ),
        ("stop", vec![("-", &stop)]),
    ];
    let owner = format!("person {}", text(home.first_person()));
    let count: usize = requests.iter().map(|(_, calls)| 1 + calls.len()).sum();
    let mut lines = log[log.len() - count..].iter();
    for (method, calls) in requests {
        let open = lines.next().unwrap();
        let mut fields = open.split(' ').skip(1);
        let accepted: u128 = fields.next().unwrap().parse().unwrap();
        let number: u64 = fields.next().unwrap().parse().unwrap();
        let by = if method == "stop" { "-" } else { &owner };
        assert_eq!(open, &format!("door.open: {accepted} {number} owners {by}"));
        let mut at = None;
        for (verb, answer) in calls {
            let line = lines.next().unwrap();
            let at =
                at.get_or_insert_with(|| line.split(' ').nth(1).unwrap().parse::<u128>().unwrap());
            let data = answer
                .get("result")
                .unwrap_or_else(|| &answer["error"]["data"]);
            let receipt = &data["receipt"];
            let mut expected = format!("door.call: {at} {number} {method} {verb} ");
            if receipt.is_null() {
                expected.push('-');
            } else {
                let no_changes = receipt["changed"] == json!([]) && receipt["acts"] == json!([]);
                expected.push_str(if no_changes { "read" } else { "act" });
                let actor = &receipt["actor"];
                assert_eq!(actor["kind"], "Person");
                if actor["id"] != *home.first_person() {
                    assert_eq!(actor["id"], seat.id);
                    expected.push_str(&format!(" person {}", text(&seat.id)));
                }
            }
            assert_eq!(line, &expected);
        }
    }
}
