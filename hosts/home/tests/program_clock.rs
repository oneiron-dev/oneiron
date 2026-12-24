//! A program reads the time of the act that runs it, the same at every read of one run, and draws its random bytes from
//! that act as well. Each program here runs through Code Mode in a vault that the test's own process serves: so the test
//! sets the time of each act.

use host_home::linked::linked;
use proofs_host::program::{Home, in_a_home_of_its_own, read, text};
use proofs_host::seats::{Served, runs_programs};
use proofs_host::shows;
use serde_json::{Value, json};
use std::thread;

/// A moment, the same one of the next day, and what each is written as.
const MOMENT: u64 = 1_749_124_800_123;
const SAID: &str = "2025-06-05T12:00:00.123Z";
const NEXT_DAY: u64 = MOMENT + 86_400_000;
const NEXT_DAY_SAID: &str = "2025-06-06T12:00:00.123Z";

const BUDGET: &str = "machine.code_guest.budget";

/// The test `name` with a vault whose clock stands at [`MOMENT`] until the test moves it, in a process of its own: the
/// log that its host writes stays off the test's line.
fn at_the_moment(name: &str, test: impl FnOnce(&Home)) {
    in_a_home_of_its_own(module_path!(), name, |_| {
        let home = Served::changed(linked, "codemode notes recall", runs_programs);
        home.never_ask();
        home.machine.at(MOMENT);
        test(&home);
    });
}

/// The arguments of `codemode.execute` for a program of the Owner's that may keep notes.
fn program(code: &str) -> Value {
    json!({
        "code": code, "language": "javascript", "input": [], "imports": ["notes.create"],
        "source": "Vault", "framed": [],
    })
}

/// What a run finished with: the JSON that its program handed back.
#[track_caller]
fn finished(run: &Value) -> Value {
    shows!(run, {"state": "Finished"});
    let said: Vec<u8> = read(&run["output"]);
    serde_json::from_slice(&said).expect("JSON")
}

/// Runs a program in an act of its own: the time of that act, and what the program finished with.
fn ran(home: &Home, code: &str) -> (u64, Value) {
    let act = home.owner_act(&home.place, "codemode.execute", program(code));
    (read(&act["receipt"]["at"]), finished(&act["output"]))
}

/// Whichever way a program asks for the time, it is told that of its act.
#[test]
fn a_program_reads_the_time_of_the_act_that_runs_it() {
    let name = "a_program_reads_the_time_of_the_act_that_runs_it";
    at_the_moment(name, |home| {
        let code = "const said = [new Date().toISOString(), oneiron.clock.now_unix_ms()]; \
            finish([...said, Date.now()]);";
        for (moment, said) in [(MOMENT, SAID), (NEXT_DAY, NEXT_DAY_SAID)] {
            home.machine.at(moment);
            assert_eq!(ran(home, code), (moment, json!([said, moment, moment])));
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

/// A run that ran out of fuel and goes on by an act of the next day is the same run: its program is told the moment it
/// began at and draws what it drew. The call it made then is not made again: it is refused the answer.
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
        let run = home.owner("codemode.execute", program(code));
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

/// The clock stands still between the two acts: what they draw differs by the acts alone.
#[test]
fn two_acts_draw_different_bytes() {
    at_the_moment("two_acts_draw_different_bytes", |home| {
        let code = "finish([Array.from(oneiron.random.bytes(16)), Math.random()]);";
        let [(at, first), (then, second)] = [(); 2].map(|()| ran(home, code));
        assert_eq!(at, then);
        for drawn in 0..2 {
            assert_ne!(first[drawn], second[drawn]);
        }
    });
}

/// The program of a plan is told the time of the ask in its input, and its own clock says the same.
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
        let round = json!({
            "gather": [{"read": "recall.arm.words", "rows": 10}],
            "process": {"ProgramShown": {"characters": 1_200, "program": {"code": code}}},
        });
        let asked = json!({
            "question": "heron weir", "kinds": [], "seeds": [], "effort": "medium", "rows": 10,
            "reader_tokens": 0, "plan": {"Written": {"name": "clock", "rounds": [round]}},
        });
        shows!(home.owner("recall.ask", asked), {"mark": "Full", "plan": {"not_run": []}});
    });
}
