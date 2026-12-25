//! `people.read_invitations` at the door: `form_schema` answers its forms, and a call through the
//! door reads the waiting invitations as JSON.

use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people::{Invited, READ, READ_INVITATIONS, WaitingInvitations};
use core_pack_api::decls::grant::powers;
use core_people::invitee::secret_commitment;
use host_node::door::ask;
use proofs_host::program::{Home, program_is, shown, text};
use serde_json::{Value, json};

#[test]
fn the_door_answers_the_invitations_read_by_its_form_and_as_json() {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Home::with(&[]);

    // Both sides of the door serve `form_schema` for the verb's input and output forms.
    for door in [&home.door, &home.seats] {
        let input_schema = ask(door, "form_schema", &json!({"form": "people.nothing"})).unwrap();
        assert_eq!(input_schema["result"]["form"], "people.nothing");
        assert_eq!(input_schema["result"]["schema"], json!({"type": "null"}));

        let out_schema = ask(
            door,
            "form_schema",
            &json!({"form": "people.waiting_invitations"}),
        )
        .unwrap();
        assert_eq!(out_schema["result"]["form"], "people.waiting_invitations");
        let schema = &out_schema["result"]["schema"];
        assert_eq!(schema["type"], "object", "{}", shown(&out_schema));
        assert_eq!(schema["properties"]["invitations"]["type"], "array");
        let item = &schema["properties"]["invitations"]["items"];
        let props = item["properties"].as_object().expect("item properties");
        let mut keys: Vec<&str> = props.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "by_link", "ends_at", "id", "inviter", "kind", "label", "machine"
            ]
        );
        assert_eq!(
            props["ends_at"]["description"],
            "milliseconds since the Unix epoch"
        );
    }

    // `pack.list_verbs` reports `people.read_invitations` with those forms and read power.
    let verbs = home.owner("pack.list_verbs", Value::Null);
    let listed = verbs
        .as_array()
        .expect("verb list")
        .iter()
        .find(|v| v["name"] == READ_INVITATIONS.as_str())
        .expect("people.read_invitations listed");
    assert_eq!(listed["input"], "people.nothing");
    assert_eq!(listed["output"], "people.waiting_invitations");
    assert_eq!(listed["writes"], false);
    let roster = verbs
        .as_array()
        .expect("verb list")
        .iter()
        .find(|v| v["name"] == READ.as_str())
        .expect("people.read listed");
    assert_eq!(listed["power"], powers::READ.as_str());
    assert_eq!(listed["power"], roster["power"]);

    // Empty before any invitation is created.
    let empty = ask(
        &home.door,
        "call",
        &json!({"verb": READ_INVITATIONS.as_str(), "args": null}),
    )
    .unwrap();
    assert_eq!(empty["result"]["answer"], "done", "{}", shown(&empty));
    assert_eq!(empty["result"]["output"], json!({"invitations": []}));

    // Create one plain invitation and one link invitation through the door.
    let plain_invited = home.owner(
        "people.invite",
        json!({
            "kind": "Agent",
            "label": "Scout",
            "lasts": 600_000,
            "by_link": false,
            "asks_account": false,
        }),
    );
    let plain_id = text(&plain_invited["invitation"]).to_string();

    let link_call = ask(
        &home.door,
        "call",
        &json!({
            "verb": "people.invite",
            "args": {
                "kind": "Human",
                "label": "Nora",
                "lasts": 600_000,
                "by_link": true,
                "asks_account": false,
            },
        }),
    )
    .unwrap();
    assert_eq!(
        link_call["result"]["answer"],
        "done",
        "{}",
        shown(&link_call)
    );
    let link_raw = core_base::hex::decode_vec_any_case(text(&link_call["result"]["output_raw"]))
        .expect("hex output_raw");
    let handed: HandedValue = postcard::from_bytes(&link_raw).expect("HandedValue");
    let link_invited: Invited = postcard::from_bytes(&handed.answer).expect("Invited");
    let link_secret: [u8; 32] = handed.value.as_slice().try_into().expect("32-byte secret");
    let link_id = link_invited.invitation.0.to_hex();
    let commitment_hex = secret_commitment(&link_invited.invitation, &link_secret).to_hex();
    let secret_hex = core_base::hex::encode(&link_secret);

    let status = home.ask("status", json!({}))["result"].take();
    let machine_hex = text(&status["machine"]).to_string();
    let owner_hex = text(home.first_person()).to_string();

    // Call `people.read_invitations` through the door and inspect its JSON output.
    let answer = ask(
        &home.door,
        "call",
        &json!({"verb": READ_INVITATIONS.as_str(), "args": null}),
    )
    .unwrap();
    assert_eq!(answer["result"]["answer"], "done", "{}", shown(&answer));
    let output = &answer["result"]["output"];
    let parsed: WaitingInvitations =
        serde_json::from_value(output.clone()).expect("WaitingInvitations JSON");
    assert_eq!(parsed.invitations.len(), 2);

    let list = output["invitations"].as_array().expect("invitations array");
    assert_eq!(list.len(), 2);
    for item in list {
        let mut keys: Vec<&str> = item
            .as_object()
            .expect("invitation object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "by_link", "ends_at", "id", "inviter", "kind", "label", "machine"
            ]
        );
        assert_eq!(text(&item["inviter"]), owner_hex);
        assert_eq!(text(&item["machine"]), machine_hex);
        assert!(item["ends_at"].as_u64().is_some_and(|ms| ms > 0));
    }

    let plain_seen = list
        .iter()
        .find(|i| text(&i["id"]) == plain_id)
        .expect("plain invitation");
    assert_eq!(plain_seen["label"], "Scout");
    assert_eq!(plain_seen["kind"], "Agent");
    assert_eq!(plain_seen["by_link"], false);

    let link_seen = list
        .iter()
        .find(|i| text(&i["id"]) == link_id)
        .expect("link invitation");
    assert_eq!(link_seen["label"], "Nora");
    assert_eq!(link_seen["kind"], "Human");
    assert_eq!(link_seen["by_link"], true);

    let answer_text = output.to_string();
    let output_raw_text = text(&answer["result"]["output_raw"]);
    for sensitive in [commitment_hex.as_str(), secret_hex.as_str()] {
        for win in sensitive.as_bytes().windows(12) {
            let needle = std::str::from_utf8(win).unwrap();
            assert!(
                !answer_text.contains(needle),
                "JSON output leaked sensitive hex run"
            );
            assert!(
                !output_raw_text.contains(needle),
                "output_raw leaked sensitive hex run"
            );
        }
    }

    // Withdrawing with the id handed by the read closes it, and the next read omits it.
    home.owner(
        "people.withdraw_invitation",
        json!({"invitation": link_seen["id"]}),
    );
    let after = home.owner(READ_INVITATIONS.as_str(), Value::Null);
    let remaining = after["invitations"].as_array().expect("invitations array");
    assert_eq!(remaining.len(), 1);
    assert_eq!(text(&remaining[0]["id"]), plain_id);
}
