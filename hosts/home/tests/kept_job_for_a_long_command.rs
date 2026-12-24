//! A resident's long command as a kept job (row a-residents-long-command-runs-as-a-kept-job-its-end-wakes-it): it is
//! answered at once, read while it runs, stopped whole, served when its step is unchanged, and its end wakes the one
//! who started it, once.
use proofs_host::program::{Home, Seat, output, shown, text, wait_for};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;

/// What a job waits for in its worktree before it goes on.
const WAITS: &str = "while [ ! -e go ]; do sleep 0.02; done";

/// A resident in its room, and a worktree of its place.
struct Desk {
    home: Home,
    resident: Seat,
    room: Value,
    tree: PathBuf,
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["program", "talk", "buildcache"]);
        home.never_ask();
        let resident = home.seat("resident");
        home.member(&resident);
        let room = home.room(&[&resident]);
        let tree = home.file("tree");
        fs::create_dir_all(tree.join("src")).expect("a worktree");
        fs::write(tree.join("src/word"), "walnut\n").expect("an input");
        Desk {
            home,
            resident,
            room,
            tree,
        }
    }

    /// The start of a job: its work id, its command and the inputs of its step.
    fn job(&self, work: &str, command: &str, inputs: &[&str]) -> Value {
        json!({"work": work, "worktree": self.tree, "command": command, "expect": "", "env": [], "job": {"inputs": inputs}})
    }

    fn start(&self, work: &str, command: &str, inputs: &[&str]) -> Value {
        let job = self.job(work, command, inputs);
        self.home.by(&self.resident, "program.run", job)
    }

    /// The newest run under a work id, with this stretch of its output.
    fn read(&self, work: &str, from: u64, len: u64) -> Value {
        let asked = json!({"work": work, "output": {"from": from, "len": len}});
        self.home.by(&self.resident, "program.read", asked)
    }

    /// The run once it runs no more; a plain work id reads it as before.
    fn ended(&self, work: &str) -> Value {
        wait_for("the job's end", || {
            let seen = self.home.by(&self.resident, "program.read", json!(work));
            (seen["state"] != "Running").then_some(seen)
        })
    }

    /// The job ends told in the room, each with whom it wakes and its words, the first first.
    fn wakes(&self) -> Vec<(Value, String)> {
        let turns = self.home.turns(&self.room, 50)["turns"].take();
        let turns = turns.as_array().expect("the turns");
        let ends = turns.iter().filter(|turn| turn["row"]["mark"] == "JobEnd");
        ends.map(|turn| {
            let words = text(&turn["messages"][0]["text"]).to_owned();
            (turn["row"]["addressed_to"].clone(), words)
        })
        .collect()
    }

    fn write(&self, name: &str, words: &str) {
        fs::write(self.tree.join(name), words).expect("a file of the worktree");
    }

    /// How many lines a job's own file in the worktree has.
    fn lines(&self, name: &str) -> usize {
        let file = fs::read_to_string(self.tree.join(name)).unwrap_or_default();
        file.lines().count()
    }
}

/// How many processes of this machine have `word` in their command line.
fn processes(word: &str) -> usize {
    let all = fs::read_dir("/proc").expect("the processes").flatten();
    all.filter(|process| {
        let line = fs::read(process.path().join("cmdline")).unwrap_or_default();
        String::from_utf8_lossy(&line).contains(word)
    })
    .count()
}

#[test]
fn a_job_is_answered_before_its_command_ends_read_in_the_middle_and_its_end_wakes_the_starter_once()
{
    let mut desk = Desk::new();
    let command = format!("echo first; {WAITS}; echo second; exit 0");
    let started = desk.start("long", &command, &[]);
    let job = text(&started["job"]["job"]).to_owned();
    assert_eq!(
        (&started["state"], &started["job"]["wakes_in"]),
        (&json!("Running"), &desk.room),
        "{started}"
    );

    // While it runs: its state, no exit code, and its output by stretches.
    let middle = wait_for("its first line", || {
        let seen = desk.read("long", 0, 100);
        (seen["job"]["output"]["text"] == "first\n").then_some(seen)
    });
    assert_eq!(
        (&middle["state"], &middle["exit"], &middle["receipt"]),
        (&json!("Running"), &Value::Null, &json!(job)),
        "{middle}"
    );
    assert_eq!(
        desk.read("long", 2, 3)["job"]["output"],
        json!({"from": 2, "next": 5, "total": 6, "text": "rst"})
    );
    assert_eq!(desk.wakes(), vec![], "a job that runs wakes nobody");

    desk.write("go", "");
    let end = desk.ended("long");
    assert_eq!(
        (&end["state"], &end["exit"], &end["last"]),
        (&json!("Ended"), &json!(0), &json!("second")),
        "{end}"
    );
    assert_eq!(end["job"]["undone"], json!([]), "{end}");
    let wakes = desk.wakes();
    assert_eq!(wakes.len(), 1, "{wakes:?}");
    assert_eq!(wakes[0].0, json!([desk.resident.id]));
    assert!(
        wakes[0].1.contains(&job) && wakes[0].1.contains("second"),
        "{wakes:?}"
    );
    let due = json!({"room": desk.room, "lead": desk.resident.id});
    let due = desk.home.owner("talk.wake.read", due)["line"].take();
    assert!(text(&due).starts_with("due now: a job's end"), "{due}");

    // The vault opened again tells no end twice.
    desk.home.restart();
    assert_eq!(desk.ended("long")["receipt"], json!(job));
    assert_eq!(desk.wakes().len(), 1);
}

#[test]
fn the_same_step_on_an_unchanged_tree_is_served_from_the_cache_and_one_changed_byte_runs_it() {
    let desk = Desk::new();
    // Each run of the command leaves a line in a file that is none of its inputs.
    let command = "echo ran >> runs; cat src/word";
    let first = desk.start("first", command, &["src"]);
    assert_eq!(first["job"]["served"], Value::Null, "{first}");
    let end = desk.ended("first");
    assert_eq!(
        (&end["exit"], &end["job"]["undone"]),
        (&json!(0), &json!([])),
        "{end}"
    );

    let again = desk.start("again", command, &["src"]);
    let served = json!({"run": first["job"]["job"], "exit": 0, "last_lines": ["walnut"]});
    assert_eq!(
        again,
        json!({"work": "again", "state": "Ended", "job": {"job": null, "wakes_in": null, "served": served}})
    );
    // No process was started: no run is kept, and the command left no second line.
    let no_run = desk
        .home
        .refused(&desk.resident, "program.read", json!("again"));
    assert_eq!(
        (no_run.as_str(), desk.lines("runs")),
        ("program.no_such_run", 1)
    );

    desk.write("src/word", "walnuT\n");
    let changed = desk.start("changed", command, &["src"]);
    assert_eq!(
        (&changed["state"], &changed["job"]["served"]),
        (&json!("Running"), &Value::Null)
    );
    assert_eq!(desk.ended("changed")["last"], "walnuT");
    assert_eq!(desk.lines("runs"), 2);
}

#[test]
fn a_job_stopped_in_the_middle_leaves_no_process_and_its_end_says_stopped() {
    let desk = Desk::new();
    let [other, holder] = ["other", "holder"].map(|label| desk.home.seat(label));
    for seat in [&other, &holder] {
        desk.home.member(seat);
    }
    desk.home.give(holder.holder(), &["program.power.stop"]);
    // It ends well at the signal that asks it to end, and its child does not end at that signal at all.
    let word = desk.tree.display().to_string();
    let command = format!(
        "trap 'exit 0' TERM; sh -c 'trap \"\" TERM; while :; do echo beat >> beats; sleep 0.02; done' '{word}' & echo started; wait"
    );
    for (work, stops) in [("own", &desk.resident), ("held", &holder)] {
        let job = desk.start(work, &command, &["src"])["job"]["job"].take();
        let beats = desk.lines("beats");
        wait_for("its beats", || {
            (desk.lines("beats") > beats + 2).then_some(())
        });
        assert!(processes(&word) > 0);

        let stopping = desk.home.by(stops, "program.stop", job.clone());
        assert_eq!(stopping["job"]["stopped_by"], stops.id, "{stopping}");
        let end = desk.ended(work);
        assert_eq!(
            (&end["state"], &end["reads"], &end["exit"], &end["last"]),
            (
                &json!("Stopped"),
                &json!("stopped"),
                &Value::Null,
                &json!("started")
            ),
            "{end}"
        );
        assert_eq!(end["job"]["stopped_by"], stops.id, "{end}");
        assert_eq!(processes(&word), 0, "a process outlived its job");
        let told = desk.wakes().pop().expect("its end").1;
        assert!(
            told.contains(text(&job)) && told.contains("stopped"),
            "{told}"
        );
        // A stop of what has ended changes nothing.
        assert_eq!(desk.home.by(stops, "program.stop", job)["state"], "Stopped");
    }
    // Neither was stored. Anyone else's stop waits for the Owner's yes, and stops nothing meanwhile.
    let mut again = desk.start("again", &command, &["src"]);
    assert_eq!(again["state"], "Running", "{again}");
    let job = again["job"]["job"].take();
    let asked = desk
        .home
        .call_as(&other, &desk.home.place, "program.stop", job.clone());
    assert_eq!(asked["result"]["answer"], "held", "{}", shown(&asked));
    let runs = desk.read("again", 0, 0);
    assert_eq!(
        (&runs["reads"], &runs["job"]["stopped_by"]),
        (&json!("running"), &Value::Null)
    );
    desk.home.by(&desk.resident, "program.stop", job);
    desk.ended("again");
}

#[test]
fn a_failed_command_shows_its_exit_code_and_tail_and_nothing_is_stored() {
    let desk = Desk::new();
    let command = "echo ran >> runs; echo one; echo two; exit 7";
    for (runs, work) in [(1, "first"), (2, "again")] {
        let started = desk.start(work, command, &["src"]);
        assert_eq!(
            started["state"], "Running",
            "a failed run is served to nobody: {started}"
        );
        let end = desk.ended(work);
        assert_eq!(
            (
                &end["state"],
                &end["exit"],
                &end["reads"],
                &end["last_lines"]
            ),
            (
                &json!("Ended"),
                &json!(7),
                &json!("exited 7"),
                &json!(["one", "two"])
            ),
            "{end}"
        );
        let told = desk.wakes().pop().expect("its end").1;
        assert!(told.contains("exited 7") && told.contains("two"), "{told}");
        assert_eq!(desk.lines("runs"), runs);
    }
}

#[test]
fn a_forks_job_end_wakes_the_resident() {
    let desk = Desk::new();
    // Two sessions of one key: the resident's own, and its fork's, which is over before its job ends.
    let session = || desk.home.mcp_in(&desk.resident, &desk.room, &[]);
    let (mut resident, mut fork) = (session(), session());
    let command = format!("{WAITS}; echo done");
    let job = desk.job("forked", &command, &[]);
    let started = fork.output("program_run", json!({ "args": job }));
    drop(fork);
    desk.write("go", "");
    desk.ended("forked");

    let read = json!({"args": {"room": desk.room, "after": null, "rows": 10}});
    let seen = resident.output("talk_read_room", read)["turns"].take();
    let mut turns = seen.as_array().expect("the turns").iter();
    assert!(
        turns.any(|turn| turn["row"]["mark"] == "JobEnd"),
        "the resident sees the end: {seen}"
    );
    let told = desk.wakes();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].0, json!([desk.resident.id]));
    assert!(told[0].1.contains(text(&started["job"]["job"])), "{told:?}");
}

/// What the Setting at the job's own place admits, its fence admits there alone, and the receipt says so; with none set it
/// is the fence of any `program.run`.
#[test]
fn a_job_runs_behind_the_fence_its_places_setting_names() {
    let desk = Desk::new();
    let beyond = desk.home.file("beyond");
    fs::create_dir(&beyond).expect("a folder beside the worktree");
    fs::write(beyond.join("word"), "hazel\n").expect("a file beside the worktree");
    let admits = format!("read:{}", beyond.display());
    let there = desk.home.start_project("orchard");
    desk.home.member_at(&desk.resident, &there);
    let set = json!({
        "key": "program.run.admit", "place": {"Project": there["project"]["One"]}, "value": {"Text": admits},
    });
    desk.home.owner_at(&there, "setting.set", set);

    let command = format!("cat '{}'", beyond.join("word").display());
    let job = desk.job("reads beyond", &command, &["src"]);
    let run_at = |place: &Value| {
        let call =
            |verb: &str, args: Value| output(desk.home.call_as(&desk.resident, place, verb, args));
        call("program.run", job.clone());
        wait_for("the job's end", || {
            let seen = call("program.read", json!("reads beyond"));
            (seen["state"] != "Running").then_some(seen)
        })
    };
    let admitted = run_at(&there);
    assert_eq!(
        (&admitted["exit"], &admitted["last"], &admitted["admitted"]),
        (&json!(0), &json!("hazel"), &json!(admits)),
        "{admitted}"
    );
    let fenced = run_at(&desk.home.place);
    assert!(
        fenced["fence"].is_string() && fenced["exit"] != 0,
        "{fenced}"
    );
    assert_eq!(fenced["admitted"], Value::Null);
}
