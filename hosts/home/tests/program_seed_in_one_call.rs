//! A program's random bytes come from the act that runs it and, where one call may run several, from its place in that
//! call: two programs of one `codemode.view` draw apart, and the same call told again draws the same. A run that is
//! kept goes on with the seed it was kept with. The test's own process serves the vault and sets its time, as in
//! `program_clock.rs`.

use core_pack_api::base::{Id, hex};
use core_pack_api::rows::memory::RecordBody;
use host_home::linked::linked;
use pack_code_mode::kinds::RUN;
use pack_code_mode::purposes::RUN_SEED;
use proofs_host::program::{Home, in_a_home_of_its_own, output, read, text, wait_for};
use proofs_host::seats::{Served, runs_programs};
use proofs_host::shows;
use serde_json::{Value, json};

/// The test `name` with a vault whose clock stands still until the test moves it, in a process of its own: the log that
/// its host writes stays off the test's line.
fn in_a_vault(name: &str, test: impl FnOnce(&Home)) {
    in_a_home_of_its_own(module_path!(), name, |_| {
        let home = Served::changed(linked, "codemode notes", runs_programs);
        home.never_ask();
        test(&home);
    });
}

/// What the two programs of one view say, in their order: the time each was told, and what it drew. They bear one
/// handle and one text, so their places alone tell them apart. A call's name makes its act: told again, it is the same.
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

/// The text a run ended by: what it finished with, or what its error said.
fn said(run: &Value) -> String {
    String::from_utf8(read(&run["output"])).expect("text")
}

#[test]
fn two_programs_in_one_view_call_draw_different_bytes() {
    let name = "two_programs_in_one_view_call_draw_different_bytes";
    in_a_vault(name, |home| {
        let [first, second] = viewed(home, "a view");
        assert_ne!(first["drew"], second["drew"]);
    });
}

/// Asked again at once, each program is told all that the one at its place was told. On another day a view shows that
/// day, its clock too; what its programs draw is still the act's.
#[test]
fn a_view_call_replayed_tells_each_program_what_its_first_run_was_told() {
    let name = "a_view_call_replayed_tells_each_program_what_its_first_run_was_told";
    in_a_vault(name, |home| {
        let first = viewed(home, "a view");
        assert_eq!(viewed(home, "a view"), first);
        home.machine.later(86_400_000);
        let drew = |view: [Value; 2]| view.map(|program| program["drew"].clone());
        assert_eq!(drew(viewed(home, "a view")), drew(first));
    });
}

/// A run was always kept with a seed of its act alone, and is so today. A resume is an act of its own; the run goes on
/// with the seed it was kept with.
#[test]
fn a_run_kept_before_this_row_replays_with_the_seed_kept_with_it() {
    let name = "a_run_kept_before_this_row_replays_with_the_seed_kept_with_it";
    in_a_vault(name, |home| {
        // Only the live read on resume sees the note made between the two attempts.
        let code = "const drew = JSON.stringify(Array.from(oneiron.random.bytes(16))); \
            const call = globalThis.__callVerb('notes.list', { tag: 'seed-replay' }); \
            if ((await call).length === 0) throw new Error(drew); \
            finish(drew);";
        let program = json!({
            "code": code, "language": "javascript", "input": [], "imports": ["notes.list"],
            "source": "Vault", "framed": [],
        });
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
            said(run),
            format!("Error: {} (at line 1:183)", said(&resumed))
        );
    });
}

#[test]
fn one_program_at_the_same_place_in_two_acts_draws_different_bytes() {
    let name = "one_program_at_the_same_place_in_two_acts_draws_different_bytes";
    in_a_vault(name, |home| {
        let [one, another] = ["a view", "another view"].map(|call| viewed(home, call));
        for nth in 0..2 {
            assert_ne!(one[nth]["drew"], another[nth]["drew"]);
        }
    });
}
