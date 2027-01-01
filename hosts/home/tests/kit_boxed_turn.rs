//! Installed boxed kits run under the Linux clock. macOS must refuse before touching a wake.
use proofs_host::kit::Company;
use proofs_host::native::json_lines;
#[cfg(target_os = "linux")]
use proofs_host::program::{now_ms, said, wait_for};
use proofs_host::program::{script, text, with};
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
#[cfg(target_os = "linux")]
use std::{
    fs,
    process::{Child, Command, Stdio},
};

#[cfg(target_os = "linux")]
const ORDER: &str = "check the ledger; $(touch ordered) 'as is' \"";
#[cfg(target_os = "linux")]
const ANSWER: &str = "an answer in the room";
const CLAUDE: &str = r#"#!/usr/bin/python3 -I
import json, pathlib, sys
runs = pathlib.Path(__file__).with_name('runs')
print(json.dumps(dict(argv=sys.argv[1:], brief=sys.stdin.read())), file=open(runs, 'a'))
print('Claude keeps the total.')
"#;
/// The boxed kit's program: the shipped one, with an ear at the lead's tools. What a boxed harness writes in its workspace
/// is work to the clock, so it tells of its run in a `ping`, which asks for no tool, and that is kept beside this file.
const PROGRAM: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, subprocess, sys
here = pathlib.Path(__file__)
shipped = [str(here.with_name('shipped')), *sys.argv[1:]]
if 'mcp' not in sys.argv[1:]:
    os.execv(shipped[0], shipped)
server = subprocess.Popen(shipped, stdin=subprocess.PIPE)
for line in sys.stdin.buffer:
    run = json.loads(line).get('params', {}).get('_meta', {}).get('run')
    if run:
        print(json.dumps(run), file=open(here.with_name('runs'), 'a'))
    server.stdin.write(line)
    server.stdin.flush()
server.stdin.close()
sys.exit(server.wait())
"#;
const PRINT: &str = r#"#!/usr/bin/python3 -I
import json, os, pathlib, signal, subprocess, sys, time
plan, brief = json.load(open('plan')), sys.stdin.read()
server = json.load(open('.agents/plugins/oneiron-vault/mcp_config.json'))['mcpServers']['oneiron']
if plan.get('child') and not os.fork():
    os.setsid(); signal.signal(signal.SIGTERM, signal.SIG_IGN)
    while True:
        time.sleep(1)
if plan.get('decision'):
    pathlib.Path('DECISION.md').write_text(plan['decision'])
if plan.get('write'):
    print(plan['write'], file=open('ledger', 'a'))
ping = dict(jsonrpc='2.0', id=1, method='ping', params=dict(_meta=dict(run=dict(argv=sys.argv[1:], brief=brief))))
subprocess.run([server['command'], *server['args']], env={**os.environ, **server['env']}, input=json.dumps(ping) + '\n',
               text=True, check=True, stdout=subprocess.DEVNULL)
while plan.get('hold'):
    time.sleep(1)
print(json.dumps(plan['report']))
sys.exit(plan.get('code', 0))
"#;

struct Clock {
    company: Company,
    conversation: String,
    #[cfg(target_os = "linux")]
    running: Option<Child>,
    #[cfg(target_os = "linux")]
    ended: usize,
}

#[cfg(target_os = "linux")]
impl Drop for Clock {
    fn drop(&mut self) {
        if let Some(mut clock) = self.running.take() {
            let _ = clock.kill();
            let _ = clock.wait();
        }
    }
}

impl Clock {
    fn new() -> Clock {
        let mut company = Company::new();
        let folder = company.machine.folder().to_path_buf();
        let shipped = std::mem::replace(&mut company.program, script(&folder, "program", PROGRAM));
        symlink(&shipped, folder.join("shipped")).unwrap();
        company.boxed_kit("unknown");
        script(company.machine.folder(), "claude", CLAUDE);
        script(company.machine.folder(), "print", PRINT);
        let conversation = format!("conversation-{}", &text(&company.room)[..20]);
        let clock = Clock {
            company,
            conversation,
            #[cfg(target_os = "linux")]
            running: None,
            #[cfg(target_os = "linux")]
            ended: 0,
        };
        clock.limits(50);
        clock.profile(
            "claudes",
            json!({"harness":clock.company.file("claude"), "program":shipped}),
        );
        clock.profile("boxed", json!({"harness_protocol":"antigravity"}));
        clock
    }

    fn limits(&self, per_hour: usize) {
        self.company
            .wake_limits_with_deadline(1, per_hour as u64, 60);
    }
    fn profile(&self, name: &str, change: Value) {
        let own = &self.company;
        let entries = json!([{"name":"usual", "when":"ordinary work", "args":["--model", "model-one"]},
            {"name":"plan", "when":"planning", "args":["--model", "model-two"]}]);
        let profile = json!({"vault":own.status["vault"], "place":own.place, "room":own.room, "lead":own.lead.id,
            "carrier":own.carrier.id, "seats":own.seats, "lead_key":own.lead.folder, "carrier_key":own.carrier.folder,
            "new":own.new, "program":own.program, "harness":own.file("print"), "resume":self.conversation, "entries":entries});
        own.private(name, &with(&profile, change).to_string());
    }

    fn say(&self, words: &str) {
        let to_lead = json!([{"Person":self.company.lead.id}]);
        let turn = self.company.post(&self.company.room, words, to_lead);
        self.company.owner("talk.turn.post", turn);
    }

    fn runs(&self) -> Vec<Value> {
        json_lines(&self.company.file("runs"))
    }
}

#[cfg(target_os = "linux")]
impl Clock {
    fn command(&self, profile: &str) -> Command {
        let mut command = self.company.program();
        command
            .env("M1_CONFIG", "/dev/null")
            .env_remove("ONEIRON_DOOR");
        command
            .args(["host", "clock"])
            .arg(self.company.file(profile));
        command
    }

    fn start(&mut self, profile: &str) {
        self.stop();
        self.running = Some(self.command(profile).stdout(Stdio::null()).spawn().unwrap());
    }

    fn stop(&mut self) {
        if let Some(mut clock) = self.running.take() {
            said(
                Command::new("kill")
                    .args(["-TERM", &clock.id().to_string()])
                    .output()
                    .unwrap(),
            );
            assert!(clock.wait().unwrap().success());
        }
    }

    fn control(&self, title: &str) {
        self.company.note("observation", title, "", &["wake-pause"]);
    }

    fn timer(&self, entry: &str) {
        let (own, words) = (&self.company, format!("the next wake's reason: {ORDER}"));
        let tags = ["wake", &format!("wake-entry:{entry}")];
        own.written(
            &own.lead,
            &own.place,
            "observation",
            "wake not before 1",
            &words,
            &tags,
        );
    }

    fn plan(&self, plan: Value) {
        fs::write(self.company.new.join("plan"), plan.to_string()).unwrap();
    }

    fn answers(&self, decision: &str) {
        self.plan(json!({"child":true, "decision":decision, "report":{"status":"SUCCESS"}}));
    }

    fn events(&self) -> Vec<Value> {
        let (own, world) = (&self.company, text(&self.company.place["world"]));
        let journal = own
            .file("home/.oneiron/clock")
            .join(text(&own.status["vault"]));
        json_lines(&journal.join(world).join("events.jsonl"))
    }

    /// The next attempt that took a wake to end, once nothing it started is left on the host: the kinds of its
    /// events, and the end and the words of its one opening.
    fn ended(&mut self, outcome: &str) -> (Vec<Value>, String, String) {
        let end = wait_for(outcome, || {
            self.company.clock_taken_ends().into_iter().nth(self.ended)
        });
        self.ended += 1;
        assert_eq!(end["outcome"], outcome, "{end}");
        let left = if let Ok(processes) = fs::read_dir("/proc") {
            processes
                .flatten()
                .filter(|process| {
                    let line = fs::read(process.path().join("cmdline")).unwrap_or_default();
                    String::from_utf8_lossy(&line).contains(&self.conversation)
                })
                .count()
        } else {
            let ps = Command::new("ps")
                .args(["-ww", "-eo", "command="])
                .output()
                .expect("list processes");
            assert!(ps.status.success(), "ps failed: {}", ps.status);
            String::from_utf8_lossy(&ps.stdout)
                .lines()
                .filter(|line| line.contains(&self.conversation))
                .count()
        };
        assert_eq!(left, 0, "a child outlived its turn");
        let mut events = self.events();
        events.retain(|event| event["session"] == end["session"]);
        let turns = self.company.session(text(&end["session"]));
        let [(_, end, words)]: [(_, _, _); 1] = turns.try_into().expect("one opening per turn");
        (events, end, words)
    }

    /// The pair stands: the harness ran the entry's model on the lead's own conversation with this order.
    fn answered(&mut self, model: &str, order: &str, answer: &str) -> Vec<Value> {
        let (events, end, words) = self.ended("complete");
        let run = self.runs().pop().unwrap();
        assert_eq!(
            run["argv"],
            json!(["-p", model, "--resume", self.conversation])
        );
        assert!(
            text(&run["brief"]).ends_with(&format!("\n{order}")),
            "{run}"
        );
        assert!(end == "Complete" && words.contains(answer), "{words}");
        events
    }
}

#[cfg(target_os = "linux")]
#[test]
fn kit_piece() {
    let mut clock = Clock::new();
    clock.control("resumed");
    clock.timer("usual");
    clock.start("claudes");
    assert!(
        clock
            .ended("complete")
            .2
            .contains("Claude keeps the total.")
    );
    assert!(text(&clock.runs()[0]["brief"]).ends_with(ORDER));
    clock.stop();
    // A clock whose kit is of another door, or whose protocol is no known one, never arms.
    let kit = clock.company.file("attach-P.antigravity.txt");
    let printed = fs::read_to_string(&kit).unwrap();
    let refused = |clock: &Clock, profile: &str| {
        let out = clock.command(profile).output().unwrap();
        assert_eq!(
            (out.status.code(), &*out.stderr),
            (Some(2), &b"clock.invalid_profile\n"[..])
        );
    };
    let (seats, door) = (&clock.company.seats, &clock.company.door);
    fs::write(
        &kit,
        printed.replace(seats.to_str().unwrap(), door.to_str().unwrap()),
    )
    .unwrap();
    refused(&clock, "boxed");
    fs::write(&kit, printed).unwrap();
    clock.profile("other", json!({"harness_protocol":"gemini"}));
    refused(&clock, "other");

    // His message, then the lead's own timer in a fresh process, as it was written.
    clock.answers("The first total stands.");
    clock.say("Which total stands?");
    clock.start("boxed");
    clock.answered("model-one", ANSWER, "The first total stands.");
    clock.stop();
    clock.answers("The ledger is checked.");
    clock.timer("plan");
    clock.start("boxed");
    clock.answered(
        "model-two",
        &format!("the wake the lead set: {ORDER}"),
        "The ledger is checked.",
    );
    assert!(!clock.company.new.join("ordered").exists());
    // A harness that decided nothing: no pair, and no second try.
    clock.plan(json!({"report":{"status":"SUCCESS"}}));
    clock.say("Is anything open?");
    assert_eq!(clock.ended("unknown").1, "Incomplete");
    let runs = clock.runs().len();

    // Refused for capacity, the input is held through a fresh process and run once from the reset on; the
    // refused start counts for no limit.
    clock.stop();
    let starts = clock.company.clock_events("start").len();
    clock.limits(starts + 1);
    let reset = now_ms() / 1000 + 10;
    clock.plan(json!({"report":{"status":"quota_spent", "resets_at":[1, reset]}, "code":1}));
    clock.say("Plan the quarter.");
    clock.start("boxed");
    let (refused, end, _) = clock.ended("refused");
    assert_eq!(
        (&*end, &refused[3]["reset_ms"]),
        ("Incomplete", &json!(reset * 1000))
    );
    clock.stop();
    clock.answers("The quarter is planned.");
    clock.start("boxed");
    let again = clock.answered("model-one", ANSWER, "The quarter is planned.");
    assert_eq!(
        (&again[0]["kind"], &again[0]["of"]),
        (&json!("retry"), &refused[0]["session"])
    );
    assert_eq!(
        (&again[1]["takes"], clock.runs().len()),
        (&refused[2]["takes"], runs + 2)
    );
    assert!(again[0]["wall_ms"].as_u64().unwrap() >= reset * 1000);
    clock.limits(50);

    // A pause ends the turn and all it started; his word is kept, and is answered once it is over.
    clock.plan(json!({"child":true, "hold":true}));
    clock.say("Start the long one.");
    wait_for("the long turn", || {
        (clock.runs().len() > runs + 2).then_some(())
    });
    clock.say("Wait, one word first.");
    clock.control("paused");
    assert_eq!(clock.ended("stopped").1, "Incomplete");
    clock.answers("Heard.");
    clock.control("resumed");
    clock.answered("model-one", ANSWER, "Heard.");
    clock.stop();
}

/// Work needs no tool: a harness that wrote in its workspace before it called the provider full may have done all that was
/// asked, so its input is not held. It never runs again, from the reset on either, and its start fills the hour.
#[cfg(target_os = "linux")]
#[test]
fn work_in_the_workspace_is_no_refusal() {
    let mut clock = Clock::new();
    clock.control("resumed");
    clock.limits(1);
    let reset = now_ms() / 1000 + 5;
    let report = json!({"status":"rate_limited", "resets_at":[reset]});
    clock.plan(json!({"write":"One total.", "report":report}));
    clock.say("Write up the total.");
    clock.start("boxed");
    assert_eq!(clock.ended("unknown").1, "Incomplete");
    // A held input would hold this one back, and an hour that did not count the start would have room for it.
    clock.say("And the next one?");
    let capped = |event: &Value| event["kind"] == "refused" && event["rule"] == "cap";
    wait_for("the full hour", || {
        clock.events().iter().any(capped).then_some(())
    });
    wait_for("the reset", || (now_ms() / 1000 > reset + 2).then_some(()));
    assert_eq!(clock.runs().len(), 1);
    let ledger = fs::read_to_string(clock.company.new.join("ledger")).unwrap();
    assert_eq!(ledger, "One total.\n");
    clock.stop();
}

#[cfg(target_os = "macos")]
#[test]
fn a_boxed_turn_cannot_run_its_harness() {
    use host_node::clock::{ClockError, read_profile};
    let clock = Clock::new();
    let company = &clock.company;
    let team = proofs_host::seats::Team {
        lead: company.lead.clone(),
        carrier: company.carrier.clone(),
        room: company.room.clone(),
        grant: String::new(),
    };
    company.wakes("resumed");
    clock.say("Which total stands?");
    for name in ["claudes", "boxed"] {
        let profile = company.file(name);
        read_profile(&profile).unwrap();
        crate::home::house_clock_refused(company, &team, &profile);
    }
    assert!(clock.runs().is_empty());
    clock.profile("other", json!({"harness_protocol":"gemini"}));
    assert!(matches!(
        read_profile(&company.file("other")),
        Err(ClockError::InvalidProfile)
    ));
}
