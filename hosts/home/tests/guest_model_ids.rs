//! A program may ask for the model's view of ids: a resumed run is handed no answer it had before, in either view, and
//! an input that does not ask is what it always was.
use proofs_host::program::{Home, read};
use proofs_host::shows;
use serde_json::{Value, json};

fn execute(home: &Home, code: &str, asks: Option<bool>) -> Value {
    let mut input = json!({"code": code, "input": [], "source": "Vault", "framed": [], "imports": ["scope.read_rooms"], "language": "javascript"});
    if let Some(asks) = asks {
        input["model_ids"] = json!(asks);
    }
    home.owner("codemode.execute", input)
}

#[test]
fn a_resume_withholds_a_journalled_answer_in_either_view() {
    let home = Home::with(&["codemode"]);
    home.never_ask();
    let programs = json!(core_pack_api::decls::grant::pack_holder(
        &pack_code_mode::PACK
    ));
    home.give(programs, &["scope.read_rooms"]);
    home.set("codemode.outside_code.review", json!({"Bool": false}));
    let code = "let word;
        try { await scope.read_rooms(null); } catch (e) { word = e.word; }
        if (word === undefined) throw Error('stopped after its call');
        finish(word);";
    for asks in [Some(true), Some(false), None] {
        let stopped = execute(&home, code, asks);
        assert!(
            stopped["state"]["Failed"].is_object() && stopped["calls"] == 1,
            "{stopped}"
        );
        let resumed = home.owner("codemode.resume", json!({"run": stopped["run"]}));
        shows!(resumed, {"state": "Finished"});
        assert_eq!(
            read::<Vec<u8>>(&resumed["output"]),
            core_pack_api::runner::ANSWER_WITHHELD.as_str().as_bytes()
        );
    }
}
