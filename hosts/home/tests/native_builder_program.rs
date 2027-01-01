//! A resident that builds by programs on Oneiron's own native seat: each reply of its model is one program, and each act
//! of the builder's in it is one call through the Gate. The model here takes text alone. What runs is what is installed,
//! as in `native_web_tools.rs`, and the same work done by a menu of one action a step stands beside it.
#![cfg(target_os = "linux")]

use crate::{inference, native};

use core_gate::Ports;
use host_home::linked;
use host_node::program::{Linked, Units, serve_with_units};
use proofs_host::models::text_server::{self, TextServer};
use proofs_host::program::text;
use proofs_host::seats::native_seat::{AFTER, BEFORE, Ended, NativeSeat, Turn, menu};
use serde_json::{Value, json};
use std::process::ExitCode;
use std::sync::{Arc, LazyLock};

static HERE: LazyLock<TextServer> = LazyLock::new(TextServer::default);

pub(super) fn ports(ports: &mut Ports) {
    inference::configure_ports(ports);
    native::ports::configure_ports(ports);
}

pub(super) fn serves(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    let quote = native::ports::quote;
    serve_with_units("oneiron", linked::linked, ports, quote, units, vault, flags)
}

fn serves_a_model(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    fn linked() -> Linked {
        let mut linked = linked::linked();
        linked.compiled.push(text_server::declaration());
        linked.bodies.push(Arc::new(HERE.clone()));
        linked
    }
    let quote = native::ports::quote;
    serve_with_units("oneiron", linked, ports, quote, units, vault, flags)
}

fn begun() -> Turn {
    NativeSeat::by_programs(serves, &[]).begins()
}

fn builds() -> String {
    let edit = json!({"before": BEFORE, "after": AFTER});
    format!(
        "await program.builder.claim(null);
        await program.builder.plan({{ text: 'Change the one word the check looks for.' }});
        const {{ commit }} = await program.builder.edit({edit});
        const checks = await program.builder.check(null);
        finish(JSON.stringify({{ edits: commit, checks: checks.commit }}) + ' is on its way');"
    )
}

pub(super) const CLOSES: &str = "\
    await program.builder.hand_in({ text: 'The pears are green and the check says so.' });
    await program.builder.end({ text: 'Done: the pears are green.' });";

const WORD: &str = "\
    const word = async (act) => {
        try {
            await act;
            return 'served';
        } catch (refused) {
            if (!(refused instanceof Denied)) throw refused;
            return refused.word;
        }
    };
";

fn observed(told: &str) -> Vec<&str> {
    told.split("\nOBSERVED: ").skip(1).collect()
}

fn receipts(turn: &Turn) -> Vec<(String, Value)> {
    let all = turn.seat.home.receipts();
    let runs: Vec<&Value> = all
        .iter()
        .filter(|receipt| receipt["verb"] == "codemode.execute")
        .map(|receipt| &receipt["call"])
        .collect();
    all.iter()
        .filter(|r| runs.contains(&&r["outer"]))
        .filter_map(|r| {
            let verb = text(&r["verb"]).strip_prefix("program.builder.")?;
            Some((verb.to_owned(), r["end"].clone()))
        })
        .collect()
}

fn done(turn: &Turn, verb: &str) -> usize {
    let done = (verb.to_owned(), json!("Applied"));
    receipts(turn).iter().filter(|act| **act == done).count()
}

fn ended_on(ended: &Ended) -> [String; 3] {
    let product = ended.product.to_string();
    [&ended.said, &product, &ended.change].map(|text| {
        text.replace(&ended.commit, "<commit>")
            .replace(&ended.task, "<task>")
            .replace(&ended.turn, "<turn>")
    })
}

#[test]
fn one_reply_builds_and_the_next_one_closes_as_a_menu_does() {
    let mut turn = begun();
    let ask = turn.asked();
    assert!(observed(&ask.told).is_empty(), "{}", ask.told);
    turn.says(&builds());

    let ask = turn.asked();
    let [ran, checked] = observed(&ask.told)[..] else {
        panic!("the program and its check: {}", ask.told)
    };
    assert!(ran.starts_with("the program finished (calls: 4)"), "{ran}");
    assert!(checked.starts_with("check is done: ok"), "{checked}");
    for act in ["claim", "plan", "edit", "check"] {
        assert_eq!(done(&turn, act), 1, "{act}: {:?}", receipts(&turn));
    }
    turn.says(CLOSES);
    let by_programs = turn.ends();

    let mut turn = NativeSeat::open(serves, "", "", &[]).begins();
    for action in menu(&[]) {
        turn.asked();
        turn.says(&action.to_string());
    }
    let by_a_menu = turn.ends();

    println!(
        "asks of one turn: {} by programs, {} by a menu of one action a step",
        by_programs.asks, by_a_menu.asks
    );
    assert_eq!((by_programs.asks, by_a_menu.asks), (2, 6));
    let ended = ended_on(&by_programs);
    assert_eq!(ended, ended_on(&by_a_menu));
    let [said, ..] = ended;
    let proof = "check: pears ok at <commit>\nhand-in: task <task> attempt 1";
    assert_eq!(said, format!("Done: the pears are green.\n{proof}"));
}

#[test]
fn a_call_out_of_order_is_refused_and_its_program_goes_on() {
    let mut turn = begun();
    turn.asked();
    let edit = json!({"before": BEFORE, "after": AFTER});
    turn.says(&format!(
        "{WORD}
        const early = await word(program.builder.edit({edit}));
        await program.builder.claim(null);
        await program.builder.edit({edit});
        const unchecked = await word(program.builder.hand_in({{ text: 'It is green.' }}));
        const open = await word(program.builder.end({{ text: 'Done.' }}));
        await say(`not handed in: ${{unchecked}}`);
        finish([early, unchecked, open].join(' '));"
    ));

    let ask = turn.asked();
    let [ran, unclaimed, unchecked] = observed(&ask.told)[..] else {
        panic!("the program, and the two reasons: {}", ask.told)
    };
    let words = "program.not_the_holder native_tools.refused native_tools.refused";
    assert!(ran.ends_with(&format!("{words:?}")), "{ran}");
    let why = "refused: program.not_the_holder: No matching open try for this builder";
    assert_eq!(unclaimed, why);
    let why = "refused: native_tools.refused: No passing check";
    assert!(unchecked.starts_with(why), "{unchecked}");
    assert_eq!(
        turn.shown("program.landing"),
        Err("program.not_handed_in".into())
    );
    assert_eq!((done(&turn, "edit"), done(&turn, "hand_in")), (1, 0));
    assert_eq!(turn.said(), "not handed in: native_tools.refused");

    turn.says("await program.builder.check(null);");
    turn.asked();
    turn.says(CLOSES);
    assert_eq!(turn.ends().asks, 3);
}

#[test]
fn a_red_check_is_mended_by_the_next_program() {
    let mut turn = begun();
    turn.asked();
    turn.says(&builds().replace(AFTER, "pears are red"));
    let ask = turn.asked();
    let last = *observed(&ask.told).last().expect("an observation");
    assert!(
        last.starts_with("check did not pass: check_failed"),
        "{last}"
    );

    let mend = json!({"before": "pears are red", "after": AFTER});
    turn.says(&format!(
        "await program.builder.edit({mend});
        await program.builder.check(null);"
    ));
    let ask = turn.asked();
    let last = *observed(&ask.told).last().expect("an observation");
    assert!(last.starts_with("check is done: ok"), "{last}");
    turn.says(CLOSES);
    let change = turn.ends().change;
    assert!(
        change.ends_with(&format!("\n-{BEFORE}\n+{AFTER}")),
        "{change}"
    );
}

#[test]
fn a_check_outlasts_the_program_that_started_it() {
    const PROGRAM_MS: u64 = 6_000;
    let mut seat = NativeSeat::by_programs(serves, &[]);
    seat.check = seat.check.replacen('\n', "\nsleep 8\n", 1);
    let mut turn = seat.begins();
    turn.asked();
    // All but the check.
    turn.says(&builds().replace("await program.builder.check(null)", "{}"));
    turn.asked();
    let limit = json!({ "Int": PROGRAM_MS });
    turn.seat.home.set("codemode.run_deadline_ms", limit);
    turn.says("const { said } = await program.builder.check(null); finish(said);");

    let ask = turn.asked();
    let [.., ran, checked] = observed(&ask.told)[..] else {
        panic!("the program and its check: {}", ask.told)
    };
    assert!(ran.starts_with("the program finished (calls: 1)"), "{ran}");
    assert!(checked.starts_with("check is done: ok"), "{checked}");
    let run = turn.shown("program.read").expect("the run");
    assert!(run["millis"].as_u64() > Some(PROGRAM_MS), "{run}");
    turn.says(CLOSES);
    assert_eq!(turn.ends().asks, 3);
}

#[test]
fn thoughts_and_acts_handed_back_start_nothing() {
    let mut turn = begun();
    let ask = turn.asked();
    let has_not = "The runtime has no TextDecoder, no Node, no DOM.";
    assert_eq!(
        ask.system.lines().filter(|line| *line == has_not).count(),
        1
    );
    assert!(!ask.system.contains("program.builder."), "{}", ask.system);
    for example in [
        r#"{before:"", after:JSON.stringify(change)}"#,
        "delete_file",
        "edit_batch",
        "create_file",
    ] {
        assert!(
            ask.system.contains(example),
            "missing {example}: {}",
            ask.system
        );
    }
    assert_eq!(ask.beside.get("tools"), None);
    assert_eq!(ask.beside.get("chat_template_kwargs"), None);
    turn.says(&format!(
        "<think>First I take the task.</think>\n{}",
        builds()
    ));

    let ask = turn.asked();
    let [why] = observed(&ask.told)[..] else {
        panic!("why nothing was run: {}", ask.told)
    };
    assert!(
        why.starts_with("the reply begins with a thinking block"),
        "{why}"
    );
    assert!(why.contains("nothing was run"), "{why}");
    let acts = json!([{"op": "claim"}, {"op": "plan", "text": "Change one word."}]);
    turn.says(&format!("finish(JSON.stringify({acts}));"));

    let ask = turn.asked();
    let [_, handed_back, why] = observed(&ask.told)[..] else {
        panic!("what became of the program: {}", ask.told)
    };
    assert!(handed_back.contains("hands back 2 to do"), "{handed_back}");
    assert!(
        why.contains("a builder's acts are calls inside its program"),
        "{why}"
    );
    assert_eq!(receipts(&turn), []);

    turn.says(&builds());
    turn.asked();
    turn.says(CLOSES);
    assert_eq!(turn.ends().asks, 4);
}

#[test]
fn a_model_of_this_machine_thinks_only_where_the_definition_says_so() {
    let thinks = |dials: &[(&str, &str)]| {
        let mut turn = NativeSeat::on_this_machine(serves_a_model, &HERE, dials).begins();
        let asks = [builds(), CLOSES.to_owned()].map(|program| {
            let ask = turn.asked();
            turn.says(&program);
            ask.beside.get("chat_template_kwargs").cloned()
        });
        turn.ends();
        asks
    };
    let off = json!(r#"{"enable_thinking":false}"#);
    assert_eq!(thinks(&[]), [Some(off.clone()), Some(off)]);
    assert_eq!(thinks(&[("loop.act.thinking", "on")]), [None, None]);
}
