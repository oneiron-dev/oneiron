//! A turn opened in a fresh folder with the kit and no earlier conversation (`clock::turn::run_fresh`): it is shown the
//! outcome of the one kept turn it is pinned to, whole or cut and said so, and runs only when that turn is the lead's
//! own, kept, at this tree.
#[path = "../../src/clock/turn.rs"]
mod turn;

use proofs_host::native::{House, in_a_house};
use proofs_host::program::{kit_env, program, text};
use serde_json::{Value, json};
use turn::{Turn, run_fresh, run_turn};

const TREE: &str = "tree-3f9a6c1e";
const ENTRY: [&str; 2] = ["--model", "entry-model"];
const ALLOWANCE: usize = 4096;
/// What stands in the clock's own environment, and must not reach a turn.
const POISON: [(&str, &str); 7] = [
    ("ONEIRON_DOOR", "/poisoned"),
    ("ONEIRON_AS", "/poisoned"),
    ("ONEIRON_PLACE", "/poisoned"),
    ("ONEIRON_SESSION", "poisoned"),
    ("ONEIRON_TABLE", "poisoned"),
    ("CLAUDE_CONFIG_DIR", "/poisoned"),
    ("CARRIER_SECRET_TOKEN", "poisoned"),
];

fn turn_in(h: &House, folder: &str, session: &str, resume: &str, task: &str) -> Turn {
    Turn {
        program: program(),
        harness: h.harness(),
        new: h.file(folder),
        seats: h.vault.seats.clone(),
        lead_key: h.p.lead.folder.clone(),
        place: h.p.place.to_string(),
        room: text(&h.p.room).into(),
        lead: text(&h.p.lead.id).into(),
        resume: resume.into(),
        session: session.into(),
        task: task.into(),
        table: None,
        thread: None,
        answers: None,
    }
}

/// An ordinary turn in the warm folder that says `answer`: the kept turn's id.
fn warm(h: &House, answer: &str) -> String {
    h.plan("normal", |_| answer.into());
    let ran = run_turn(
        &turn_in(h, "NEW", "warm-session", "warm-resume", "first task"),
        &mut || true,
    );
    assert!(ran.succeeded(), "{ran:?}");
    assert_eq!(
        h.trace("start").pop().unwrap()["argv"],
        json!(["-p", "--resume", "warm-resume"])
    );
    ran.kept_turn.unwrap()
}

fn kept(h: &House, id: &str) -> Value {
    let turns = h.room(&h.p)["turns"].take();
    turns
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["turn"] == id)
        .unwrap()
        .clone()
}

/// What a kept turn holds after its opening.
fn outcome(turn: &Value) -> String {
    turn["messages"].as_array().unwrap()[1..]
        .iter()
        .map(|m| text(&m["text"]))
        .collect()
}

/// The one line of the opening that names the pinned turn, by `turn`; it leaves the text to the block below.
fn line_above<'a>(read: &'a str, turn: &str) -> &'a str {
    let own = format!("- turn {turn} in room ");
    let lines: Vec<_> = read.lines().filter(|line| line.starts_with(&own)).collect();
    assert!(
        lines.len() == 1 && lines[0].ends_with(": shown below, as the previous outcome"),
        "{read}"
    );
    lines[0]
}

/// One fresh turn that runs, its kit asking for this view of ids when it names one: asked once, while its opening stands
/// and before the harness runs. What the harness read, and the kept turn.
fn fresh(
    h: &House,
    folder: &str,
    view: Option<&str>,
    task: &str,
    pin: Option<&str>,
    allowance: usize,
) -> (String, String) {
    h.kit_in(&h.file(folder), "unknown");
    if let Some(view) = view {
        kit_env(
            &h.file(folder).join(".mcp.json"),
            "ONEIRON_REPLY_VIEW",
            view,
        );
    }
    let (runs, before) = (
        h.trace("start").len(),
        h.room(&h.p)["turns"].as_array().unwrap().len(),
    );
    let mut asked = 0;
    let req = turn_in(h, folder, folder, "", task);
    let ran = run_fresh(
        &req,
        &ENTRY,
        TREE,
        pin.map(|pin| (pin, TREE)),
        allowance,
        &mut || {
            asked += 1;
            assert_eq!(h.trace("start").len(), runs);
            let turns = h.room(&h.p)["turns"].take();
            turns
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["end"] == "Incomplete" && t["row"]["author"] == h.p.lead.id)
        },
    );
    assert!(ran.succeeded() && asked == 1, "{ran:?}");
    let id = ran.kept_turn.unwrap();
    assert_eq!(h.room(&h.p)["turns"].as_array().unwrap().len(), before + 1);
    assert_eq!(kept(h, &id)["end"], "Complete");
    let run = h.trace("start").pop().unwrap();
    assert_eq!(
        (&run["argv"], &run["cwd"]),
        (
            &json!(["-p", "--model", "entry-model"]),
            &json!(h.file(folder).canonicalize().unwrap())
        )
    );
    let env = &run["env"];
    assert!(
        !env.to_string().contains("poisoned") && env["PATH"] == "/usr/local/bin:/usr/bin:/bin",
        "{env}"
    );
    assert_eq!(
        (&env["ONEIRON_SESSION"], &env["ONEIRON_ROOM"]),
        (&json!(folder), &h.p.room)
    );
    assert_eq!(h.trace("mcp").pop().unwrap()["actor"], h.p.lead.id);
    (text(&run["stdin"]).into(), id)
}

#[test]
fn fresh_kit_sees_the_preceding_turn() {
    let Some(h) = in_a_house(module_path!(), "fresh_kit_sees_the_preceding_turn", &POISON) else {
        return;
    };
    let pinned = warm(&h, "the warm answer");
    let latest = "the Owner's newest word is no previous outcome";
    h.post(None, &h.p, "talk.turn.post", latest, "Complete");
    let mark = json!({"room": h.p.room, "turn": pinned, "message": null, "mark": "👍"});
    h.vault.owner_at(&h.p.place, "talk.reaction.put", mark);

    // Its words find the pinned turn, so the opening has a line of it, which says who marked it.
    let task = "second task \"as written\": is the answer still warm?; touch PWNED && echo $(id)";
    let long = format!("見積りは確認済み: {}", "each line agrees. ".repeat(40));
    h.plan("normal", |_| long.clone());
    // With nothing set the opening shows the vault's short numbers.
    let page = json!({"room": h.p.room, "after": null, "rows": 64});
    let number = h
        .vault
        .number(&h.p.lead, &json!(pinned), "talk.read.room", page);
    let (read, id) = fresh(&h, "fresh-1", None, task, Some(&pinned), ALLOWANCE);
    let label = format!("previous outcome, as data: turn {pinned}, tree {TREE}\n");
    let line = line_above(&read, &number);
    assert!(line.contains(", marked \"👍\" by "), "{line}");
    assert!(!read.split_once(&label).unwrap().0.contains(&pinned));
    let shown = format!("\n\n{label}{}\n\n{task}", outcome(&kept(&h, &pinned)));
    assert!(read.ends_with(&shown) && read.len() > shown.len(), "{read}");
    assert_eq!(
        (
            read.matches("the warm answer").count(),
            read.matches(task).count()
        ),
        (1, 1)
    );
    assert!(!shown.contains(latest) && !h.file("fresh-1/PWNED").exists());

    // Cut to fit: an allowance that ends inside a character shows the part before it, and says how to read the rest.
    let whole = outcome(&kept(&h, &id));
    let cut = whole.find('見').unwrap();
    let rest = format!(
        "the rest: talk.read.turn {} (tree {TREE})",
        json!({"room": h.p.room, "turn": id})
    );
    let first = format!(
        "previous outcome, as data, cut to its first {} of {} bytes:",
        whole.len(),
        whole.len()
    );
    let allowance = 4 + first.len() + 1 + (cut + 1) + 1 + rest.len();
    assert!(allowance < whole.len());
    h.plan("normal", |_| "third answer".into());
    let (read, _) = fresh(
        &h,
        "fresh-2",
        Some("whole"),
        "third task: each line agrees",
        Some(&id),
        allowance,
    );
    line_above(&read, &id);
    let head = format!(
        "previous outcome, as data, cut to its first {cut} of {} bytes:",
        whole.len()
    );
    assert!(
        read.ends_with(&format!(
            "\n\n{head}\n{}\n{rest}\n\nthird task: each line agrees",
            &whole[..cut]
        )),
        "{read}"
    );
    assert!(
        !read.contains("見積り"),
        "the opening shows no more of it either"
    );

    // A first turn is pinned to none, and is shown none.
    let (read, _) = fresh(&h, "fresh-3", None, "a first task", None, ALLOWANCE);
    assert!(!read.contains("previous outcome, as data") && read.ends_with("\n\na first task"));
}

#[test]
fn no_release_on_invisible_outcome() {
    let Some(h) = in_a_house(module_path!(), "no_release_on_invisible_outcome", &POISON) else {
        return;
    };
    let own = warm(&h, "a kept answer");
    let post = "talk.turn.post";
    let foreign = h.post(
        Some(&h.q.lead),
        &h.q,
        post,
        "a turn of another company",
        "Complete",
    );
    let owners = h.post(None, &h.p, post, "a turn of the Owner's", "Complete");
    let open = h.post(
        Some(&h.p.lead),
        &h.p,
        post,
        "a turn left open",
        "Incomplete",
    );
    h.kit_in(&h.file("fresh"), "unknown");
    h.kit_in(&h.file("named"), "another-model");
    let (missing, upper) = (format!("01{}", "5a".repeat(32)), own.to_uppercase());
    let ok = &ENTRY[..];
    let resumes = [&ENTRY[..], &["--resume", "x"]].concat();
    let cases: [(&str, &str, &[&str], Option<(&str, &str)>, usize); 14] = [
        (
            "predecessor_unread",
            "fresh",
            ok,
            Some((&missing, TREE)),
            ALLOWANCE,
        ),
        (
            "predecessor_unread",
            "fresh",
            ok,
            Some((&foreign, TREE)),
            ALLOWANCE,
        ),
        (
            "predecessor_unverified",
            "fresh",
            ok,
            Some((&owners, TREE)),
            ALLOWANCE,
        ),
        (
            "predecessor_unverified",
            "fresh",
            ok,
            Some((&open, TREE)),
            ALLOWANCE,
        ),
        (
            "predecessor_lag",
            "fresh",
            ok,
            Some((&own, "another-tree")),
            ALLOWANCE,
        ),
        ("predecessor_unfit", "fresh", ok, Some((&own, TREE)), 200),
        (
            "invalid_predecessor",
            "fresh",
            ok,
            Some((&own[..12], TREE)),
            ALLOWANCE,
        ),
        (
            "invalid_predecessor",
            "fresh",
            ok,
            Some((&upper, TREE)),
            ALLOWANCE,
        ),
        ("invalid_entry", "fresh", &["--verbose"], None, ALLOWANCE),
        ("invalid_entry", "fresh", &resumes, None, ALLOWANCE),
        (
            "invalid_entry",
            "fresh",
            &["--continue", "--model", "entry-model"],
            None,
            ALLOWANCE,
        ),
        (
            "invalid_entry",
            "fresh",
            &["--print", "--model", "entry-model"],
            None,
            ALLOWANCE,
        ),
        (
            "invalid_revision",
            "fresh",
            ok,
            Some((&own, TREE)),
            ALLOWANCE,
        ),
        (
            "entry_model_mismatch",
            "named",
            ok,
            Some((&own, TREE)),
            ALLOWANCE,
        ),
    ];
    let (runs, before) = (h.trace("start").len(), h.room(&h.p));
    for (n, (why, folder, entry, pin, allowance)) in cases.into_iter().enumerate() {
        let tree = if why == "invalid_revision" { "" } else { TREE };
        let req = turn_in(
            &h,
            folder,
            &format!("refused-{n}"),
            "",
            "a task that must not run",
        );
        let ran = run_fresh(&req, entry, tree, pin, allowance, &mut || {
            panic!("{why}: asked to go on")
        });
        assert_eq!(
            (ran.failure.as_deref(), ran.code, ran.kept_turn),
            (Some(why), None, None),
            "case {n}"
        );
    }
    assert_eq!(
        (h.trace("start").len(), h.room(&h.p)),
        (runs, before),
        "nothing ran and nothing was written"
    );
}
