use crate::code::{BUDGET, program, recall, shown};
use proofs_host::program::Home;
use serde_json::{Value, json};

const ENDLESS: &str = "while (true) {}";
const RETURN: &str = "finish(JSON.stringify({ operations: [], next: 'Return' }));";

fn end_of(home: &Home, code: &str) -> Value {
    home.owner("codemode.execute", program(code, "javascript", &[]))["state"].take()
}

fn turns(count: u32) -> String {
    format!("for (let i = 0; i < {count}; i++) {{}} finish('done');")
}

fn seed(home: &Home) {
    home.never_ask();
    home.owner(
        "memory.put_record",
        json!({
            "kind":"memory.record","text":"Entry 1: The heron stood by the mill weir before noon.",
            "fields":{},"source":"Observed","level":0,"written_from":[],"origin":b"rec-1"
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

#[test]
fn a_recall_program_step_above_old_cap_finishes_full_at_default_and_endless_ends_by_fuel() {
    let home = Home::with(&["codemode", "recall"]);
    seed(&home);
    assert_eq!(home.setting(BUDGET), 2_000_000_000);

    // 500,000 turns cost ~286M fuel, between the old ceiling and the current default.
    let medium = format!("for (let i=0;i<500000;i++) {{}} {RETURN}");
    let ran = recall(&home, shown(&medium));
    assert_eq!(ran["mark"], "Full", "{ran}");
    assert_eq!(ran["plan"]["not_run"], json!([]), "{ran}");
    for (limit, code) in [(200_000_000, medium.as_str()), (2_000_000_000, ENDLESS)] {
        home.set_machine(BUDGET, json!({"Int":limit}));
        let stopped = recall(&home, shown(code));
        assert_eq!(stopped["mark"], "Degraded", "{stopped}");
        let faults = stopped["plan"]["not_run"].as_array().unwrap();
        assert!(faults.iter().any(|e| e["word"] == BUDGET), "{stopped}");
    }
}

#[test]
fn step_profile_emits_guest_companion_line_when_on_and_omits_when_off() {
    let mut home = Home::with_env(&["codemode", "recall"], &[("ONEIRON_STEP_PROFILE", "1")]);
    seed(&home);
    let fixed = json!({"Fixed":{"operations":[],"next":"Return"}});
    for process in [fixed, shown(RETURN)] {
        assert_eq!(recall(&home, process)["mark"], "Full");
    }
    home.stop();
    let log = std::fs::read_to_string(home.file("host.log")).unwrap();
    let lines = |prefix: &'static str| log.lines().filter(move |line| line.starts_with(prefix));
    let steps = lines("host.steps: recall.ask ");
    assert_eq!(steps.clone().count(), 2, "{log}");
    for line in steps {
        // Label, verb, total, twelve phases and reads.
        assert_eq!(line.split_whitespace().count(), 16, "{line}");
    }
    let mut guests = lines("host.guest: recall.ask ");
    let g = guests.next().expect("one guest");
    assert_eq!(guests.next(), None, "{log}");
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

    let mut off = Home::with(&["codemode", "recall"]);
    seed(&off);
    assert_eq!(recall(&off, shown(RETURN))["mark"], "Full");
    off.stop();
    let log = std::fs::read_to_string(off.file("host.log")).unwrap();
    for prefix in ["host.steps:", "host.guest:"] {
        assert!(!log.contains(prefix), "{log}");
    }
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
