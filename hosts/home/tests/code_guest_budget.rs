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

#[test]
fn a_program_has_the_fuel_the_setting_in_force_gives_it() {
    let home = Home::with(&["codemode"]);
    home.never_ask();
    let (finished, out_of_fuel) = (json!("Finished"), json!({"Failed": {"word": BUDGET}}));
    assert_eq!(home.setting(BUDGET), 200_000_000);

    // The turns are doubled until the default does not carry them. So `long` costs more than
    // 200,000,000 units and at most 400,000,000, and `short`, half of it, more than 100,000,000.
    let long = (16..25)
        .map(|power| 1 << power)
        .find(|count| end_of(&home, &turns(*count)) != finished)
        .expect("the default ends a long loop");
    let (short, long) = (turns(long / 2), turns(long));
    for (set, code, end) in [
        (None, &*short, &finished),
        (None, &long, &out_of_fuel),
        (None, ENDLESS, &out_of_fuel),
        (Some(50_000_000), &short, &out_of_fuel),
        (Some(600_000_000), &long, &finished),
        (Some(200_000_000), &long, &out_of_fuel),
        (Some(0), &long, &finished),
    ] {
        if let Some(units) = set {
            home.set_machine(BUDGET, json!({"Int": units}));
        }
        assert_eq!(&end_of(&home, code), end, "{set:?}: {code}");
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
