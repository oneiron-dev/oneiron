use core_gate::call::HandedValue;
use core_gate::core_body::part_b::people::{Invited, READ, READ_INVITATIONS, WaitingInvitations};
use core_pack_api::decls::grant::powers;
use core_people::invitee::secret_commitment;
use host_node::door::ask;
use proofs_host::{
    decode,
    program::{Home, output, program_is, read, text},
};
use serde_json::{Value, json};

fn check_fields(object: &Value) {
    let mut keys: Vec<_> = object
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "by_link", "ends_at", "id", "inviter", "kind", "label", "machine"
        ]
    );
}

#[test]
fn the_door_answers_the_invitations_read_by_its_form_and_as_json() {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Home::with(&[]);
    let (input, reply) = ("people.nothing", "people.waiting_invitations");
    for door in [&home.door, &home.seats] {
        let schema = |form: &str| {
            let mut seen = ask(door, "form_schema", &json!({"form":form})).unwrap();
            assert_eq!(seen["result"]["form"], form);
            seen["result"]["schema"].take()
        };
        assert_eq!(schema(input), json!({"type":"null"}));
        let shape = schema(reply);
        assert_eq!(shape["type"], "object");
        let entries = &shape["properties"]["invitations"];
        assert_eq!(entries["type"], "array");
        let props = &entries["items"]["properties"];
        check_fields(props);
        assert_eq!(
            props["ends_at"]["description"],
            "milliseconds since the Unix epoch"
        );
    }

    let verbs = home.owner("pack.list_verbs", Value::Null);
    let verb = |name: &str| {
        verbs
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap()
    };
    let listed = verb(READ_INVITATIONS.as_str());
    assert_eq!(listed["input"], input);
    assert_eq!(listed["output"], reply);
    assert_eq!(listed["writes"], false);
    assert_eq!(listed["power"], powers::READ.as_str());
    assert_eq!(listed["power"], verb(READ.as_str())["power"]);

    let call = |verb: &str, args: Value| {
        ask(&home.door, "call", &json!({"verb":verb,"args":args})).unwrap()
    };
    let waiting = || call(READ_INVITATIONS.as_str(), Value::Null);
    assert_eq!(output(waiting()), json!({"invitations":[]}));
    let invite = |kind: &str, label: &str, by_link: bool| {
        json!({
            "kind":kind, "label":label, "lasts":600_000, "by_link":by_link, "asks_account":false
        })
    };
    let plain = home.owner("people.invite", invite("Agent", "Scout", false));
    let plain_id = text(&plain["invitation"]);
    let link = call("people.invite", invite("Human", "Nora", true));
    assert_eq!(link["result"]["answer"], "done");
    let bytes = core_base::hex::decode_vec_any_case(text(&link["result"]["output_raw"])).unwrap();
    let handed: HandedValue = decode(&bytes);
    let invited: Invited = decode(&handed.answer);
    let secret: [u8; 32] = handed.value.try_into().expect("32-byte secret");
    let link_id = invited.invitation.0.to_hex();
    let commitment = secret_commitment(&invited.invitation, &secret).to_hex();

    let answer = waiting();
    let raw = text(&answer["result"]["output_raw"]).to_owned();
    let out = output(answer);
    let parsed: WaitingInvitations = read(&out);
    let list = out["invitations"].as_array().unwrap();
    assert_eq!((parsed.invitations.len(), list.len()), (2, 2));
    let status = home.ask("status", json!({}));
    let machine = text(&status["result"]["machine"]);
    let owner = text(home.first_person());
    let seen = |id: &str| list.iter().find(|i| text(&i["id"]) == id).unwrap();
    for (id, label, kind, link) in [
        (plain_id, "Scout", "Agent", false),
        (link_id.as_str(), "Nora", "Human", true),
    ] {
        let item = seen(id);
        check_fields(item);
        assert_eq!(item["inviter"], owner);
        assert_eq!(item["machine"], machine);
        assert!(item["ends_at"].as_u64().is_some_and(|ms| ms > 0));
        assert_eq!(item["label"], label);
        assert_eq!(item["kind"], kind);
        assert_eq!(item["by_link"], link);
    }
    let json = out.to_string();
    for value in [commitment, core_base::hex::encode(&secret)] {
        for chunk in value.as_bytes().windows(12) {
            let needle = std::str::from_utf8(chunk).unwrap();
            assert!(!json.contains(needle), "sensitive hex in JSON");
            assert!(!raw.contains(needle), "sensitive hex in output_raw");
        }
    }

    home.owner(
        "people.withdraw_invitation",
        json!({"invitation":seen(&link_id)["id"]}),
    );
    let after = home.owner(READ_INVITATIONS.as_str(), Value::Null);
    let remaining = after["invitations"].as_array().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(text(&remaining[0]["id"]), plain_id);
}
