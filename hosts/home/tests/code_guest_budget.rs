//! The fuel of a step of a JavaScript program is this machine's Setting `machine.code_guest.budget`,
//! as it is in force when the step begins: the Owner lowers it, raises it or takes it away, and the
//! host is not started again.
use proofs_host::program::Home;
use serde_json::{Value, json};

const BUDGET: &str = "machine.code_guest.budget";
const ENDLESS: &str = "while (true) {}";

/// How the Owner's JavaScript program ended.
fn end_of(home: &Home, code: &str) -> Value {
    let program = json!({
        "code": code, "language": "javascript", "input": [], "imports": [],
        "source": "Vault", "framed": []
    });
    home.owner("codemode.execute", program)["state"].take()
}

fn turns(count: u32) -> String {
    format!("for (let i = 0; i < {count}; i++) {{}} finish('done');")
}

fn recall_ask_with(home: &Home, process: Value) -> Value {
    home.owner(
        "recall.ask",
        json!({
            "question": "heron weir",
            "kinds": [],
            "seeds": [],
            "effort": "medium",
            "rows": 10,
            "reader_tokens": 0,
            "plan": {
                "Written": {
                    "name": "budget-check",
                    "rounds": [{
                        "gather": [{ "read": "recall.arm.words", "rows": 10 }],
                        "process": process
                    }]
                }
            }
        }),
    )
}

fn put_heron_record(home: &Home, n: u32) {
    home.owner(
        "memory.put_record",
        json!({
            "kind": "memory.record",
            "text": format!("Entry {n}: The heron stood by the mill weir before noon."),
            "fields": {},
            "source": "Observed",
            "level": 0,
            "written_from": [],
            "origin": format!("rec-{n}").into_bytes()
        }),
    );
}

#[test]
fn a_program_has_the_fuel_the_setting_in_force_gives_it() {
    let home = Home::with(&["codemode"]);
    home.never_ask();
    let (finished, out_of_fuel) = (json!("Finished"), json!({"Failed": {"word": BUDGET}}));
    assert_eq!(home.setting(BUDGET), 2_000_000_000);

    // The turns are doubled until the default does not carry them. So `long` costs more than
    // 2,000,000,000 units and at most 4,000,000,000, and `short`, half of it, more than 1,000,000,000.
    let long = (19..26)
        .map(|power| 1 << power)
        .find(|count| end_of(&home, &turns(*count)) != finished)
        .expect("the default ends a long loop");
    let (short, long) = (turns(long / 2), turns(long));
    for (set, code, end) in [
        (None, &*short, &finished),
        (None, &long, &out_of_fuel),
        (None, ENDLESS, &out_of_fuel),
        (Some(500_000_000i64), &short, &out_of_fuel),
        (Some(6_000_000_000i64), &long, &finished),
        (Some(2_000_000_000i64), &long, &out_of_fuel),
        (Some(0i64), &long, &finished),
    ] {
        if let Some(units) = set {
            home.set_machine(BUDGET, json!({"Int": units}));
        }
        assert_eq!(&end_of(&home, code), end, "{set:?}: {code}");
    }
}

/// End-to-end `recall.ask` with `ProgramShown(1200)`: a program burning > 200M and < 2B fuel
/// ends `Full` at default `machine.code_guest.budget`, degrades when lowered to 200M, and an
/// endless program still stops by fuel (`machine.code_guest.budget`).
#[test]
fn a_recall_program_step_above_old_cap_finishes_full_at_default_and_endless_ends_by_fuel() {
    let home = Home::with(&["codemode", "recall"]);
    home.never_ask();
    put_heron_record(&home, 1);
    assert_eq!(home.setting(BUDGET), 2_000_000_000);

    // 500,000 loop turns burns ~286M fuel units (> 200M old cap, < 2B new default).
    let medium_program = json!({
        "ProgramShown": {
            "characters": 1200,
            "program": {
                "code": "for (let i = 0; i < 500000; i++) {} finish(JSON.stringify({ operations: [], next: 'Return' }));"
            }
        }
    });
    let at_default = recall_ask_with(&home, medium_program.clone());
    assert_eq!(at_default["mark"], "Full", "{at_default}");
    assert_eq!(at_default["plan"]["not_run"], json!([]), "{at_default}");

    home.set_machine(BUDGET, json!({"Int": 200_000_000}));
    let at_old_cap = recall_ask_with(&home, medium_program);
    assert_eq!(at_old_cap["mark"], "Degraded", "{at_old_cap}");
    assert!(
        at_old_cap["plan"]["not_run"]
            .as_array()
            .is_some_and(|nr| nr.iter().any(|e| e["word"] == BUDGET)),
        "expected {BUDGET} in not_run: {at_old_cap}"
    );

    home.set_machine(BUDGET, json!({"Int": 2_000_000_000}));
    let endless = json!({
        "ProgramShown": {
            "characters": 1200,
            "program": { "code": ENDLESS }
        }
    });
    let stopped = recall_ask_with(&home, endless);
    assert_eq!(stopped["mark"], "Degraded", "{stopped}");
    assert!(
        stopped["plan"]["not_run"]
            .as_array()
            .is_some_and(|nr| nr.iter().any(|e| e["word"] == BUDGET)),
        "expected endless program to hit {BUDGET}: {stopped}"
    );
}

/// With `ONEIRON_STEP_PROFILE=1`, a `recall.ask` with a `ProgramShown` step emits the unchanged
/// 12-field `host.steps:` line plus a `host.guest:` companion breakdown line; a `Fixed` plan emits
/// no `host.guest:` line, and with profiling off neither line is emitted.
#[test]
fn step_profile_emits_guest_companion_line_when_on_and_omits_when_off() {
    let fixed = json!({ "Fixed": { "operations": [], "next": "Return" } });
    let prog = json!({
        "ProgramShown": {
            "characters": 1200,
            "program": { "code": "finish(JSON.stringify({ operations: [], next: 'Return' }));" }
        }
    });

    let mut home_on = Home::with_env(&["codemode", "recall"], &[("ONEIRON_STEP_PROFILE", "1")]);
    home_on.never_ask();
    put_heron_record(&home_on, 1);
    assert_eq!(recall_ask_with(&home_on, fixed.clone())["mark"], "Full");
    assert_eq!(recall_ask_with(&home_on, prog.clone())["mark"], "Full");
    home_on.stop();
    let log_on = std::fs::read_to_string(home_on.file("host.log")).expect("host.log");
    let step_lines: Vec<&str> = log_on
        .lines()
        .filter(|l| l.starts_with("host.steps: recall.ask "))
        .collect();
    assert_eq!(step_lines.len(), 2, "{log_on}");
    for line in &step_lines {
        let fields: Vec<&str> = line.split_whitespace().skip(2).collect();
        // whole + 12 steps + reads = 14 key=value fields
        assert_eq!(fields.len(), 14, "{line}");
    }
    let guest_lines: Vec<&str> = log_on
        .lines()
        .filter(|l| l.starts_with("host.guest: recall.ask "))
        .collect();
    assert_eq!(
        guest_lines.len(),
        1,
        "only ProgramShown emits host.guest: {log_on}"
    );
    let g = guest_lines[0];
    for key in [
        "runs=1",
        "view_call=",
        "pack_input=",
        "prepare=",
        "list_verbs=",
        "surface=",
        "runner=",
        "wasm_start=",
        "wasm_run=",
        "wasm_drop=",
    ] {
        assert!(g.contains(key), "missing {key} in {g}");
    }

    let mut home_off = Home::with(&["codemode", "recall"]);
    home_off.never_ask();
    put_heron_record(&home_off, 1);
    assert_eq!(recall_ask_with(&home_off, prog)["mark"], "Full");
    home_off.stop();
    let log_off = std::fs::read_to_string(home_off.file("host.log")).expect("host.log");
    assert!(!log_off.contains("host.steps:"), "{log_off}");
    assert!(!log_off.contains("host.guest:"), "{log_off}");
}

#[test]
fn a_program_with_no_fuel_cap_ends_at_the_deadline_of_its_run() {
    let home = Home::with(&["codemode"]);
    home.never_ask();
    home.set_machine(BUDGET, json!({"Int": 0}));
    // A host makes its fence at the first program: this one, before there is a deadline.
    assert_eq!(end_of(&home, "finish('made')"), "Finished");
    home.set("codemode.run_deadline_ms", json!({"Int": 1_000}));
    assert_eq!(end_of(&home, ENDLESS), "Expired");
}
