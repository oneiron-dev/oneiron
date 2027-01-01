use crate::code::{isolated, program, written};
use core_pack_api::base::{Id, hex};
use core_pack_api::rows::memory::RecordBody;
use pack_code_mode::kinds::RUN;
use pack_code_mode::purposes::RUN_SEED;
use proofs_host::program::{Home, output, read, text, wait_for};
use proofs_host::shows;
use serde_json::{Value, json};

fn viewed(home: &Home, call: &str) -> [Value; 2] {
    let program = json!({"Code": {
        "handle": "dice", "language": "javascript", "input": [], "imports": [], "source": "Vault",
        "code": "finish({ at: Date.now(), drew: Array.from(oneiron.random.bytes(16)) });",
    }});
    let args = json!({"sources": [program, program]});
    let view = json!({"verb": "codemode.view", "args": args, "place": home.place, "call": call});
    let answer = output(home.ask("call", view));
    [0, 1].map(|nth| {
        let ran = &answer["sources"][nth]["state"]["Ran"];
        shows!(ran, {"state": "Finished"});
        serde_json::from_str(text(&ran["output"])).expect("JSON")
    })
}

#[test]
fn a_view_call_replayed_tells_each_program_what_its_first_run_was_told() {
    let name = "a_view_call_replayed_tells_each_program_what_its_first_run_was_told";
    isolated(module_path!(), name, "codemode notes", |home| {
        let first = viewed(home, "a view");
        assert_ne!(first[0]["drew"], first[1]["drew"]);
        assert_eq!(viewed(home, "a view"), first);
        let other = viewed(home, "another view");
        for n in 0..2 {
            assert_ne!(first[n]["drew"], other[n]["drew"]);
        }
        home.machine.later(86_400_000);
        let later = viewed(home, "a view");
        for n in 0..2 {
            assert_eq!(first[n]["drew"], later[n]["drew"]);
            assert_ne!(first[n]["at"], later[n]["at"]);
        }
    });
}

#[test]
fn a_run_kept_before_this_row_replays_with_the_seed_kept_with_it() {
    let name = "a_run_kept_before_this_row_replays_with_the_seed_kept_with_it";
    isolated(module_path!(), name, "codemode notes", |home| {
        // Only the live read on resume sees the note made between the two attempts.
        let code = "const drew = JSON.stringify(Array.from(oneiron.random.bytes(16))); \
            const call = globalThis.__callVerb('notes.list', { tag: 'seed-replay' }); \
            if ((await call).length === 0) throw new Error(drew); \
            finish(drew);";
        let program = program(code, "javascript", &["notes.list"]);
        let opened = home.owner_act(&home.place, "codemode.execute", program);
        let (run, act) = (&opened["output"], read::<Id>(&opened["receipt"]["call"]));

        let rows = wait_for("the rows", || home.machine.rows_so_far());
        let kept = rows.iter().find(|(_, row)| row.kind == RUN);
        let (_, kept) = kept.expect("the run is kept");
        let kept: RecordBody = kept.read().expect("a record");
        let of_the_act = Id::of(RUN_SEED, &[&act.to_stored()]);
        assert_eq!(kept.fields["seed"], hex::encode(of_the_act.as_bytes()));

        assert_eq!(run["calls"], 1);
        home.note("observation", "Seed replay", "Now finish", &["seed-replay"]);
        let resumed = home.owner("codemode.resume", json!({"run": run["run"]}));
        shows!(resumed, {"state": "Finished"});
        assert_eq!(
            written(run),
            format!("Error: {} (at line 1:183)", written(&resumed))
        );
    });
}
