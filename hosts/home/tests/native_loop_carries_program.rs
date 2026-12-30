//! A real room wake, agent key, dispatch cursor and JavaScript fence. Only the model
//! endpoint is scripted; it finishes the turn only after seeing the read-back result.

use host_home::linked::linked;
use proofs_host::seats::{Served, runs_programs};
use proofs_host::{Answer, Build, Route, Service};
use serde_json::{Value, json};

const PROGRAM: &str = r#"await notes.create({
    kind: 'observation', title: 'Medlar', text: 'First blossom', source: 'Generated'
});
const notesHere = await notes.list({kind: 'observation'});
finish('orchard:' + notesHere.filter(n => n.title === 'Medlar').length);"#;
const SPEECH: &str = "I recorded the first blossom.";

#[test]
fn native_loop_executes_codemode_program_and_completes_turn_in_real_vault() {
    let route = Route::new("POST", "/v1/chat/completions", |request| {
        let prompt = String::from_utf8_lossy(&request.body);
        let content = if prompt.contains("orchard:1") {
            format!("rest()\n{SPEECH}")
        } else {
            PROGRAM.to_owned()
        };
        let response = json!({
            "id": "1", "object": "chat.completion", "model": "m",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": content}, "finish_reason": "stop"}]
        });
        Answer::new(200, response.to_string())
    });
    let model = Service::start(vec![route]);
    let network = Build::default().reaching("own.invalid", &model).network;
    let packs =
        "notes talk tasks codemode model wire_chat agentdef board recall loop dispatch fold";
    let home = Served::changed(linked, packs, move |opening| {
        opening.network = network.clone();
        runs_programs(opening);
    });
    home.never_ask();
    home.set("wire_chat.own_server", json!({"Text": "own.invalid"}));
    home.offers("own", "Free", false);
    home.owner(
        "model.season.put",
        json!({"name": "latest", "roles": {"chat": ["own"]}, "replaced": null}),
    );
    home.owner("model.here.report", Value::Null);
    let agent = home.seat("gardener");
    home.member(&agent);
    home.give(agent.holder(), &["dispatch.advance"]);
    let room = home.room(&[&agent]);
    let wake = home.owner(
        "talk.turn.post",
        home.post(&room, "Record the blossom", json!([])),
    );
    let mut expected = 0;
    loop {
        let args =
            json!({"wake": {"Room": {"room": room, "turn": wake["turn"]}}, "expected": expected});
        // A model request can need Check-In even when reversible work does not.
        // Keep the same call id across its approval, exactly as a seat would.
        let request = json!({
            "verb": "dispatch.advance", "place": home.place,
            "args": args, "call": format!("orchard-{expected}")
        });
        let advanced = home.until("the room advance", || {
            let mut result = home.tell_as(&agent, request.clone());
            if result["result"]["answer"] == "held" {
                if home.owner("checkin.open_asks", Value::Null) != json!([]) {
                    home.confirm_the_open_ask();
                }
                return None;
            }
            assert_eq!(result["result"]["answer"], "done", "{result}");
            Some(result["result"]["output"].take())
        });
        let end = &advanced["seat"]["end"];
        if end == "Ended" {
            break;
        }
        assert_eq!(end["Parked"]["after_ms"], 0, "{advanced}");
        expected += 1;
        assert!(expected < 8, "seat did not rest: {advanced}");
    }
    let sent = model.seen();
    assert_eq!(sent.len(), 2);
    let prompt = String::from_utf8_lossy(&sent[1].body);
    assert!(
        prompt.contains(r"<console>\norchard:1\n</console>"),
        "{prompt}"
    );
    let notes = home.by(&agent, "notes.list", json!({"kind":"observation"}));
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["title"], "Medlar");
    let head = home.turns(&room, 1)["head"].clone();
    let read = home.owner("talk.read.turn", json!({"room":room, "turn":head}));
    assert_eq!(read["turn"]["row"]["author"], agent.id);
    assert_eq!(read["turn"]["messages"][0]["text"], SPEECH);
}

#[test]
fn native_loop_runs_typescript_program_and_advances_trunk_head_across_two_speeches_and_intervening_turn()
 {
    const INTERIM: &str = "I'm checking the product.";
    const CLOSING: &str = "The product is 437.";
    let route = Route::new("POST", "/v1/chat/completions", |request| {
        let prompt = String::from_utf8_lossy(&request.body);
        let content = if prompt.contains(r"<console>\n437\n</console>") {
            format!("rest()\n{CLOSING}")
        } else {
            format!(
                "```typescript\nconst product: number = 19 * 23;\n\
                 finish(String(product));\n```\n{INTERIM}"
            )
        };
        let response = json!({
            "id": "1", "object": "chat.completion", "model": "m",
            "choices": [{"index": 0, "message": {"role": "assistant", "content": content},
                         "finish_reason": "stop"}]
        });
        Answer::new(200, response.to_string())
    });
    let model = Service::start(vec![route]);
    let network = Build::default().reaching("own.invalid", &model).network;
    let packs =
        "notes talk tasks codemode model wire_chat agentdef board recall loop dispatch fold";
    let home = Served::changed(linked, packs, move |opening| {
        opening.network = network.clone();
        runs_programs(opening);
    });
    home.never_ask();
    home.set("wire_chat.own_server", json!({"Text": "own.invalid"}));
    home.offers("own", "Free", false);
    home.owner(
        "model.season.put",
        json!({"name": "latest", "roles": {"chat": ["own"]}, "replaced": null}),
    );
    home.owner("model.here.report", Value::Null);
    let agent = home.seat("calculator");
    home.member(&agent);
    home.give(agent.holder(), &["dispatch.advance"]);
    let room = home.room(&[&agent]);
    let post = |text| home.owner("talk.turn.post", home.post(&room, text, json!([])));
    let wake = post("Multiply 19 by 23.");
    let check_head = |head: &Value, parent: &Value, speech: &str| {
        let read = home.owner("talk.read.turn", json!({"room": room, "turn": head}));
        let turn = &read["turn"];
        assert_eq!(turn["row"]["author"], agent.id);
        assert!(turn["row"]["thread"].is_null());
        assert_eq!(turn["row"]["follows"], *parent);
        assert_eq!(turn["messages"][0]["text"], speech);
    };
    let mut intervening = None;
    let mut expected = 0;
    loop {
        let request = json!({
            "verb": "dispatch.advance", "place": home.place, "call": format!("product-{expected}"),
            "args": {"wake": {"Room": {"room": room, "turn": wake["turn"]}}, "expected": expected}
        });
        let advanced = home.until("the room advance", || {
            let mut result = home.tell_as(&agent, request.clone());
            if result["result"]["answer"] == "held" {
                if home.owner("checkin.open_asks", Value::Null) != json!([]) {
                    home.confirm_the_open_ask();
                }
                return None;
            }
            assert_eq!(
                result["result"]["answer"], "done",
                "advance {expected}: {result}"
            );
            Some(result["result"]["output"].take())
        });
        let end = &advanced["seat"]["end"];
        if end == "Ended" {
            break;
        }
        assert_eq!(end["Parked"]["after_ms"], 0, "{advanced}");
        if intervening.is_none() {
            let head = &home.turns(&room, 1)["head"];
            if *head != wake["turn"] {
                check_head(head, &wake["turn"], INTERIM);
                let owner = post("Please give the exact number.");
                assert_eq!(owner["head_moved"], true);
                intervening = Some(owner["turn"].clone());
            }
        }
        expected += 1;
        assert!(expected < 8, "seat did not rest: {advanced}");
    }
    let sent = model.seen();
    assert_eq!(sent.len(), 2);
    let prompt = String::from_utf8_lossy(&sent[1].body);
    assert!(prompt.contains(r"<console>\n437\n</console>"), "{prompt}");
    let owner = intervening.expect("the interim speech advanced HEAD before the closing speech");
    check_head(&home.turns(&room, 1)["head"], &owner, CLOSING);
}
