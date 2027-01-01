//! Dispatch must feed the program's actual result back to the model before the seat rests.
use crate::held_task_reaches_loop_seat::chat_home;
use proofs_host::program::{Seat, output};
use proofs_host::seats::{Served, runs_programs};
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
    let says = move |prompt: &str| {
        if prompt.contains(console) {
            format!("rest()\n{closing}")
        } else {
            program.to_owned()
        }
    };
    let packs =
        "notes talk tasks codemode model wire_chat agentdef board recall loop dispatch fold";
    let (home, model) = chat_home(packs, says, runs_programs);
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
