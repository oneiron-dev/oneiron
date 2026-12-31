//! A guide that teaches a false thing is worse than none: what the Code Mode guide says is run here as it stands, by a
//! seat's harness at its own server.
use host_node::code_mode_guide;
use proofs_host::mcp::Mcp;
use proofs_host::program::{Home, Seat, text};
use serde_json::{Value, json};

/// The run of a program: its state and the text it gave.
fn run(mcp: &mut Mcp, code: &str) -> (Value, String) {
    let reply = mcp.call("execute", json!({ "code": code }));
    let run = &reply["structuredContent"]["output"];
    assert!(run.is_object(), "{code}: {reply}");
    (
        run["state"].clone(),
        run["output"].as_str().unwrap().to_string(),
    )
}

fn finished(mcp: &mut Mcp, code: &str) -> String {
    let (state, output) = run(mcp, code);
    assert_eq!(state, "Finished", "{code}: {output}");
    output
}

fn help(mcp: &mut Mcp, asked: Value) -> String {
    let reply = mcp.call("help", asked);
    mcp.whole(reply)
}

fn guide() -> String {
    let lines = code_mode_guide::lines().iter();
    lines.map(|line| format!("{line}\n")).collect()
}

/// A vault with a plan in it, and a seat that may run programs there.
fn desk() -> (Home, Seat) {
    let home = Home::with(&["notes", "talk", "board", "codemode"]);
    home.never_ask();
    home.plans();
    let seat = home.seat("seat");
    home.give(
        seat.holder(),
        &[
            "memory.read",
            "notes.find",
            "notes.list",
            "notes.create",
            "codemode.execute",
            "codemode.resume",
            "talk.read.room",
            "talk.turn.post",
        ],
    );
    let rule = "Ask before you cut a tree.";
    home.note_by(&seat, "plan", "Orchard plan", rule, &[]);
    (home, seat)
}

#[test]
fn what_the_guide_says_is_so() {
    let (home, seat) = desk();
    let plan = home.by(&seat, "notes.list", json!({}))[0]["note"].take();
    let room = home.room(&[&seat]);
    let mut mcp = home.mcp(&seat, &[]);
    let guide = help(&mut mcp, json!({}));

    // A seat that may run programs is shown the guide at its start, and `help` gives it whole.
    let start = home.hooked(
        &seat,
        &room,
        &["start"],
        json!({"session_id": "s", "prompt": "orchard"}),
    );
    for line in code_mode_guide::lines() {
        assert!(guide.contains(line) && start.contains(line), "{line}");
    }

    // Its own example picks the fields of a plan, which a program of the seat's is shown by its short number; without
    // `finish` nothing is given, and `return` is no way to.
    let (_, rest) = guide.split_once("\n```js\n").unwrap();
    let (example, _) = rest.split_once("\n```\n").unwrap();
    let picked: Value = serde_json::from_str(&finished(&mut mcp, example)).unwrap();
    let number = home.number(&seat, &plan, "notes.list", json!({}));
    assert_eq!(picked, json!([{"id": number, "title": "Orchard plan"}]));
    let (unfinished, _) = example.rsplit_once('\n').unwrap();
    assert_eq!(finished(&mut mcp, unfinished), "");
    let returned = json!({"code": format!("{unfinished}\nreturn picked;")});
    assert_eq!(mcp.word("execute", returned), "codemode.script_refused");
    let verb = "const called = notes.find({ words: 'plan' }); finish(`${typeof called.then} ${(await called).length}`);";
    assert_eq!(finished(&mut mcp, verb), "function 1");

    // Its list is of the branches. The calls of `help` it names, as it writes them.
    assert!(
        guide.contains("\nnotes (") && !guide.contains("\nnotes."),
        "{guide}"
    );
    let named = guide
        .lines()
        .find(|line| line.starts_with("`help` lists"))
        .unwrap();
    let mut asked = named
        .split("`help ")
        .skip(1)
        .map(|call| serde_json::from_str(call.split_once('`').unwrap().0).unwrap());
    let mut one: Value = asked.next().unwrap();
    let types = help(&mut mcp, one.clone());
    assert!(
        types.contains("\n  words: string;") && !types.contains("\"words\""),
        "{types}"
    );
    one["schema"] = json!(true);
    assert!(help(&mut mcp, one).contains("\"words\""));
    let branch = help(&mut mcp, json!({"path": "notes"}));
    let mut verbs = branch.lines().skip(1);
    assert!(verbs.all(|line| line.starts_with("notes.")), "{branch}");
    assert!(
        branch.contains("\nnotes.find ") && branch.contains("\nnotes.create "),
        "{branch}"
    );
    let found = help(&mut mcp, asked.next().unwrap());
    assert!(
        found.contains("\nnotes.find") && found.contains("\nnotes.create"),
        "{found}"
    );
    assert!(asked.next().is_none());

    // A refused call throws `Denied`, a held one `Held`; not caught, the run ends there.
    let caught = |call: &str| {
        format!(
            "try {{ await {call}; }} catch (e) {{ finish(`${{e.constructor.name}} ${{e.word}}`); }}"
        )
    };
    let archive = format!("globalThis.__callVerb('notes.archive', {{ note: {plan} }})");
    assert_eq!(
        finished(&mut mcp, &caught(&archive)),
        "Denied grant.missing_power"
    );
    let (state, output) = run(
        &mut mcp,
        &format!("await {archive}; finish('not reached');"),
    );
    assert!(
        state["Failed"].is_object() && output.starts_with("Denied: grant.missing_power"),
        "{state} {output}"
    );
    let create = "notes.create({ kind: 'observation', title: 'Medlar', text: 'The medlar is late this year.', tags: [], about: [], source: 'Generated',
        written_from: [], origin: null, overrides: { extraction: null, level: null, retention: null, archive_after_days: null } })";
    let several = format!("const known = await notes.find({{ words: 'medlar' }}); if (known.length === 0) await {create};
        const now = await notes.list({{}}); finish(`${{known.length}} ${{now.filter((note) => note.title === 'Medlar').length}}`);");
    assert_eq!(finished(&mut mcp, &several), "0 1");
    home.always_ask_about("notes.rows");
    let another = create
        .replace("Medlar", "Quince")
        .replace("medlar", "quince");
    assert!(finished(&mut mcp, &caught(&another)).starts_with("Held "));
    let (state, output) = run(
        &mut mcp,
        &format!("await {another}; finish('not reached');"),
    );
    assert!(
        state["EndedOnHeld"].is_object() && output.is_empty(),
        "{state} {output}"
    );
}

/// The setup of a seat's server: its own words, and the start it gives at the door.
fn setup(mcp: &mut Mcp) -> (String, String) {
    let told = mcp.result("initialize", json!({}))["instructions"].take();
    let told = text(&told);
    match told.split_once(host_mcp::DOOR_START) {
        Some((own, start)) => (own.into(), start.into()),
        None => (told.into(), String::new()),
    }
}

/// The setup holds the first 2,000 characters of a longer start, and the first reply the same once more: whether that cut
/// falls inside the guide or before it, no line of the guide is lost.
#[test]
fn a_long_charter_costs_the_start_at_the_door_no_line_of_the_guide() {
    let (home, seat) = desk();
    home.set("notes.start.charter", json!({"Text": "first"}));
    // With conduct before the personal note, 1,200 already puts the guide
    // beyond the cut. Keep a cut *inside* the guide as well.
    for (chars, before_guide) in [(600, false), (1_200, true), (2_100, true)] {
        let line = "Prune the quince before the medlar, and both before the frost.\n";
        let charter = line.repeat(chars / line.len() + 1);
        home.note_by(&seat, "plan", "Charter", &charter, &["charter"]);
        let mut mcp = home.mcp(&seat, &["--start-at-door"]);
        let (_, start) = setup(&mut mcp);
        assert_eq!(
            start
                .matches("Rules of conduct in force here: none.")
                .count(),
            1
        );
        assert!(
            start.contains(&format!(" ({} lines):\n", charter.lines().count())),
            "{start}"
        );
        assert_eq!(
            start.contains("its first 2000 of "),
            before_guide,
            "{start}"
        );
        assert_eq!(start.matches(&guide()).count(), 1, "{start}");
        let reply = mcp.call("notes.list", json!({}));
        let again = text(&reply["content"][1]["text"]);
        assert_eq!(again.matches(&guide()).count(), 1, "{again}");
        assert_eq!(reply["structuredContent"][host_mcp::START_FIELD], again);
    }
}

/// A Board budget with no room for the guide: the start of a short server names its read; a full one has no `help` to read
/// it by, so its own words hold the guide and its start names no such read.
#[test]
fn a_full_door_gives_the_guide_in_its_setup_and_no_help_read_in_its_start() {
    let (home, seat) = desk();
    home.set("board.start.bytes", json!({"Int": 900}));
    let mut given = |flags: &[&str]| {
        let (own, start) = setup(&mut home.mcp(&seat, flags));
        assert!(
            start.contains("Orchard plan") && !start.contains(&guide()),
            "{start}"
        );
        (own, start)
    };
    let (_, start) = given(&["--start-at-door"]);
    assert!(
        start.lines().any(|line| line == code_mode_guide::READ),
        "{start}"
    );
    let (own, start) = given(&["--tools", "notes", "--start-at-door"]);
    assert!(
        own.contains(&guide()) && !start.contains(code_mode_guide::READ),
        "{start}"
    );

    // No program may run there, so no guide is given.
    let idle = home.seat("idle");
    home.give(idle.holder(), &["memory.read"]);
    let (own, _) = setup(&mut home.mcp(&idle, &["--tools", "memory.read"]));
    assert!(!own.contains(&guide()), "{own}");
}
