//! A resumed run reads the current rooms in its original view of ids.
use crate::code::{program, written};
use proofs_host::program::Home;
use proofs_host::shows;
use serde_json::{Value, json};

#[test]
fn a_resume_reads_live_rooms_in_the_requested_id_view() {
    let home = Home::with(&["codemode"]);
    home.never_ask();
    let programs = json!(core_pack_api::decls::grant::pack_holder(
        &pack_code_mode::PACK
    ));
    home.give(programs, &["scope.read_rooms"]);
    home.set("codemode.outside_code.review", json!({"Bool": false}));
    let rooms = home.owner("scope.read_rooms", Value::Null);
    let before = rooms.as_array().unwrap().len();
    let code = format!(
        "const rooms = await scope.read_rooms(null);
         if (rooms.length === {before}) throw Error('stopped after its call');
         finish(rooms);"
    );
    let runs = [Some(true), Some(false), None].map(|asks| {
        let mut request = program(&code, "javascript", &["scope.read_rooms"]);
        if let Some(view) = asks {
            request["model_ids"] = json!(view);
        }
        let stopped = home.owner("codemode.execute", request);
        assert!(
            stopped["state"]["Failed"].is_object() && stopped["calls"] == 1,
            "{stopped}"
        );
        (asks, stopped["run"].clone())
    });
    let room = home.room(&[]);
    let current = home.ask(
        "call",
        json!({
            "verb": "scope.read_rooms", "place": home.place, "args": null, "id_view": "model"
        }),
    );
    let whole = &current["result"]["output"];
    let model = &current["result"]["model_output"];
    let rooms = whole.as_array().unwrap();
    assert_eq!(rooms.len(), before + 1);
    let new = rooms.iter().position(|r| r["room"] == room).unwrap();
    assert!(model[new]["room"].as_str().unwrap().starts_with("rm"));
    for (asks, run) in runs {
        let resumed = home.owner("codemode.resume", json!({"run": run}));
        shows!(resumed, {"state": "Finished", "calls": 1});
        let live: Value = serde_json::from_str(&written(&resumed)).unwrap();
        assert_eq!(&live, if asks == Some(true) { model } else { whole });
        let calls = home.owner(
            "codemode.calls.read",
            json!({"run": run, "from": 0, "count": 1}),
        );
        assert_eq!(calls["entries"][0]["answer"], "AnswerWithheld");
    }
}
