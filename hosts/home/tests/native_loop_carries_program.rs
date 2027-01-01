//! Dispatch must feed the program's actual result back to the model before the seat rests.
use host_home::linked::linked;
use proofs_host::program::{Seat, output};
use proofs_host::seats::{Served, runs_programs};
use proofs_host::{Answer, Build, Route, Service};
use serde_json::{Value, json};

struct Script {
    agent: &'static str,
    request: &'static str,
    program: &'static str,
    console: &'static str,
    interruption: Option<(&'static str, &'static str)>,
    closing: &'static str,
}

fn run(script: Script) -> (Served, Seat) {
    let Script {
        agent,
        request,
        program,
        console,
        interruption,
        closing,
    } = script;
    let route = Route::new("POST", "/v1/chat/completions", move |request| {
        let prompt = String::from_utf8_lossy(&request.body);
        let content = if prompt.contains(console) {
            format!("rest()\n{closing}")
        } else {
            program.to_owned()
        };
        let response = json!({
            "id":"1","object":"chat.completion","model":"m",
            "choices":[{"index":0,"message":{"role":"assistant","content":content},"finish_reason":"stop"}]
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
    home.set("wire_chat.own_server", json!({"Text":"own.invalid"}));
    home.offers("own", "Free", false);
    home.owner(
        "model.season.put",
        json!({"name":"latest","roles":{"chat":["own"]},"replaced":null}),
    );
    home.owner("model.here.report", Value::Null);
    let seat = home.seat(agent);
    home.member(&seat);
    home.give(seat.holder(), &["dispatch.advance"]);
    let room = home.room(&[&seat]);
    let post = |text| home.owner("talk.turn.post", home.post(&room, text, json!([])));
    let wake = post(request)["turn"].take();
    let head = || home.turns(&room, 1)["head"].take();
    let check = |head: &Value, parent: &Value, speech: &str| {
        let read = home.owner("talk.read.turn", json!({"room":room,"turn":head}));
        let turn = &read["turn"];
        assert_eq!(turn["row"]["author"], seat.id);
        assert!(turn["row"]["thread"].is_null());
        assert_eq!(turn["row"]["follows"], *parent);
        assert_eq!(turn["messages"][0]["text"], speech);
    };
    let mut parent = None;
    let mut expected = 0;
    loop {
        assert!(expected < 8, "seat did not rest");
        // Retries after approval must reuse the same call id.
        let request = json!({
            "verb":"dispatch.advance","place":home.place,"call":format!("{agent}-{expected}"),
            "args":{"wake":{"Room":{"room":room,"turn":wake}},"expected":expected}
        });
        let advanced = home.until("the room advance", || {
            let result = home.tell_as(&seat, request.clone());
            if result["result"]["answer"] != "held" {
                return Some(output(result));
            }
            if home.owner("checkin.open_asks", Value::Null) != json!([]) {
                home.confirm_the_open_ask();
            }
            None
        });
        let end = &advanced["seat"]["end"];
        if end == "Ended" {
            break;
        }
        assert_eq!(end["Parked"]["after_ms"], 0, "{advanced}");
        if let Some((interim, follow_up)) = interruption
            && parent.is_none()
            && head() != wake
        {
            check(&head(), &wake, interim);
            let owner = post(follow_up);
            assert_eq!(owner["head_moved"], true);
            parent = Some(owner["turn"].clone());
        }
        expected += 1;
    }
    let sent = model.seen();
    assert_eq!(sent.len(), 2);
    let prompt = String::from_utf8_lossy(&sent[1].body);
    assert!(prompt.contains(console), "{prompt}");
    assert_eq!(parent.is_some(), interruption.is_some(), "interim speech");
    check(&head(), parent.as_ref().unwrap_or(&wake), closing);
    (home, seat)
}

#[test]
fn native_loop_executes_codemode_program_and_completes_turn_in_real_vault() {
    let (home, seat) = run(Script {
        agent: "gardener",
        request: "Record the blossom",
        program: r#"await notes.create({
    kind: 'observation', title: 'Medlar', text: 'First blossom', source: 'Generated'
});
const notesHere = await notes.list({kind: 'observation'});
finish('orchard:' + notesHere.filter(n => n.title === 'Medlar').length);"#,
        console: r"<console>\norchard:1\n</console>",
        interruption: None,
        closing: "I recorded the first blossom.",
    });
    let notes = home.by(&seat, "notes.list", json!({"kind":"observation"}));
    assert_eq!(notes.as_array().unwrap().len(), 1);
    assert_eq!(notes[0]["title"], "Medlar");
}

#[test]
fn native_loop_runs_typescript_program_and_advances_trunk_head_across_two_speeches_and_intervening_turn()
 {
    run(Script {
        agent: "calculator",
        request: "Multiply 19 by 23.",
        program: "```typescript\nconst product: number = 19 * 23;\nfinish(String(product));\n```\nI'm checking the product.",
        console: r"<console>\n437\n</console>",
        interruption: Some(("I'm checking the product.", "Please give the exact number.")),
        closing: "The product is 437.",
    });
}
