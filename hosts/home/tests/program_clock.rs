use crate::code::{BUDGET, isolated, program, recall, shown, written};
use proofs_host::program::{Home, read, text};
use proofs_host::shows;
use serde_json::{Value, json};
use std::thread;

const MOMENT: u64 = 1_749_124_800_123;
const SAID: &str = "2025-06-05T12:00:00.123Z";
const NEXT_DAY: u64 = MOMENT + 86_400_000;
const NEXT_DAY_SAID: &str = "2025-06-06T12:00:00.123Z";

fn at_the_moment(name: &str, test: impl FnOnce(&Home)) {
    isolated(module_path!(), name, "codemode notes recall", |home| {
        home.machine.at(MOMENT);
        test(home);
    });
}

#[track_caller]
fn finished(run: &Value) -> Value {
    shows!(run, {"state": "Finished"});
    serde_json::from_str(&written(run)).expect("JSON")
}

fn ran(home: &Home, code: &str) -> (u64, Value) {
    let act = home.owner_act(
        &home.place,
        "codemode.execute",
        program(code, "javascript", &["notes.create"]),
    );
    (read(&act["receipt"]["at"]), finished(&act["output"]))
}

/// Two acts at one moment share a clock but draw independently.
#[test]
fn a_program_reads_the_time_of_the_act_that_runs_it() {
    let name = "a_program_reads_the_time_of_the_act_that_runs_it";
    at_the_moment(name, |home| {
        let code = "finish({clock: [new Date().toISOString(), oneiron.clock.now_unix_ms(), Date.now()], \
            bytes: Array.from(oneiron.random.bytes(16)), number: Math.random()});";
        for (moment, said) in [(MOMENT, SAID), (NEXT_DAY, NEXT_DAY_SAID)] {
            home.machine.at(moment);
            let [first, second] = [(); 2].map(|()| {
                let (at, run) = ran(home, code);
                assert_eq!(at, moment);
                assert_eq!(run["clock"], json!([said, at, at]));
                assert_eq!(read::<Vec<u8>>(&run["bytes"]).len(), 16);
                run
            });
            assert_ne!(first["bytes"], second["bytes"]);
            assert_ne!(first["number"], second["number"]);
        }
    });
}

/// The vault's clock goes on while a program waits for its calls. The program has one moment for all of its run.
#[test]
fn two_reads_in_one_run_are_equal_across_a_host_call() {
    let name = "two_reads_in_one_run_are_equal_across_a_host_call";
    at_the_moment(name, |home| {
        let code = "const words = { title: 'Tide', text: 'High.', source: 'UserStated' }; \
            const first = Date.now(); \
            await globalThis.__callVerb('notes.create', { kind: 'observation', ...words }); \
            finish([first, Date.now()]);";
        let (at, told) = thread::scope(|scope| {
            let run = scope.spawn(|| ran(home, code));
            while !run.is_finished() {
                home.machine.later(1);
                thread::yield_now();
            }
            run.join().expect("the program ran")
        });
        assert_eq!(told, json!([at, at]));
    });
}

// A retry preserves the original clock and draws while the prior effect stays unique.
#[test]
fn a_run_resumed_on_another_day_keeps_its_clock_and_its_bytes() {
    let name = "a_run_resumed_on_another_day_keeps_its_clock_and_its_bytes";
    at_the_moment(name, |home| {
        let code = "const began = [Date.now(), Math.random()]; \
            const title = JSON.stringify(began); \
            const words = { title, text: 'It began.', source: 'UserStated' }; \
            const note = { kind: 'observation', ...words }; \
            await globalThis.__callVerb('notes.create', note).catch(() => null); \
            let left = 1_500_000; \
            while (left) left -= 1; \
            finish([...began, Date.now()]);";
        home.set_machine(BUDGET, json!({"Int": 400_000_000}));
        let run = home.owner(
            "codemode.execute",
            program(code, "javascript", &["notes.create"]),
        );
        shows!(run, {"state": {"Failed": {"word": BUDGET}}, "calls": 1});

        home.machine.at(NEXT_DAY);
        home.set_machine(BUDGET, json!({"Int": 2_000_000_000}));
        let resumed = home.owner("codemode.resume", json!({"run": run["run"]}));
        let notes = home.owner("notes.list", json!({"kind": "observation"}));
        let [note] = &notes.as_array().expect("notes")[..] else {
            panic!("one note: {notes}")
        };
        let began: Value = serde_json::from_str(text(&note["title"])).expect("how it began");
        assert_eq!(began[0], MOMENT);
        assert_eq!(finished(&resumed), json!([MOMENT, began[1], MOMENT]));
    });
}

#[test]
fn a_plans_program_is_told_the_now_ms_its_own_clock_reads() {
    let name = "a_plans_program_is_told_the_now_ms_its_own_clock_reads";
    at_the_moment(name, |home| {
        let record = json!({
            "kind": "memory.record", "text": "The heron stood by the mill weir before noon.",
            "fields": {}, "source": "Observed", "level": 0, "written_from": [], "origin": [1],
        });
        home.owner("memory.put_record", record);
        let code = format!(
            "const {{ now_ms }} = JSON.parse(input); \
            const read = [now_ms, Date.now(), oneiron.clock.now_unix_ms()]; \
            if (read.some((ms) => ms !== {MOMENT})) throw new Error(read.join()); \
            finish(JSON.stringify({{ operations: [], next: 'Return' }}));"
        );
        shows!(recall(home,shown(&code)), {"mark":"Full","plan":{"not_run":[]}});
    });
}
