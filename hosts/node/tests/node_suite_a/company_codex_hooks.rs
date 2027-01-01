//! Codex's hooks of a company's seat: the emitted commands name one protected binding and nothing of the
//! environment or of the event moves them to another seat. A session's turn is opened by its prompt and
//! completed only from that session's own transcript; without one it stays, and says so.
use proofs_host::kit::{Company, cases, list};
use proofs_host::program::{fed, said, text, with};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

struct Codex {
    company: Company,
    hooks: Value,
}

fn emits(binding: &Path) -> bool {
    let mut command = Command::new(env!("CARGO_BIN_EXE_company_codex"));
    command
        .args(["emit", "--binding"])
        .arg(binding)
        .output()
        .unwrap()
        .status
        .success()
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

impl Codex {
    fn binding(&self, name: &str, env: Value, more: Value) -> PathBuf {
        let company = &self.company;
        let own = json!({"ONEIRON_DOOR":company.seats, "ONEIRON_AS":company.lead.folder,
            "ONEIRON_PLACE":company.place.to_string(), "ONEIRON_ROOM":company.room});
        let binding = with(
            &json!({"program":company.program, "env":with(&own, env)}),
            more,
        );
        company.private(name, &binding.to_string())
    }

    /// One event by the command the emitted hooks have for it, among another seat's variables, which the
    /// event says too. What the hook printed.
    fn send(&self, event: &str, session: &str, more: Value) -> String {
        let groups = list(&self.hooks["hooks"][event]).iter();
        let commands = groups
            .flat_map(|group| list(&group["hooks"]))
            .map(|hook| text(&hook["command"]));
        let own: Vec<_> = commands
            .filter(|command| command.contains("company_codex"))
            .collect();
        assert_eq!(own.len(), 1);
        let (exe, args) = own[0].split_once(" hook ").unwrap();
        let (name, binding) = args.split_once(" --binding ").unwrap();
        assert_eq!(name, event);
        let exe = fs::canonicalize(exe.trim_matches('\'')).unwrap();
        assert_eq!(
            exe,
            fs::canonicalize(env!("CARGO_BIN_EXE_company_codex")).unwrap()
        );
        let binding = fs::canonicalize(binding.trim_matches('\'')).unwrap();
        assert_eq!(
            binding,
            self.company
                .new
                .join(".oneiron/kit.txt")
                .canonicalize()
                .unwrap()
        );
        let mut command = Command::new(exe);
        command
            .args(["hook", name, "--binding"])
            .arg(binding)
            .env_clear();
        let wrong = json!({"ONEIRON_DOOR":self.company.door, "ONEIRON_AS":self.company.carrier.folder, "ONEIRON_PLACE":"{}",
            "ONEIRON_ROOM":"other", "ONEIRON_TABLE":"not json", "ONEIRON_SESSION":"other", "ONEIRON_PROGRAM":"/bin/false"});
        for (name, value) in wrong.as_object().unwrap() {
            command.env(name, text(value));
        }
        let own = json!({"session_id":session, "hook_event_name":event, "binding":"/other"});
        let event = with(&with(&wrong, own), more);
        said(fed(&mut command, event.to_string().as_bytes()))
    }

    /// The transcript of a session as Codex writes it.
    fn transcript(&self, name: &str, session: &str, exchanges: &[(&str, &str)]) -> PathBuf {
        let mut lines =
            vec![json!({"type":"session_meta", "payload":{"id":session, "cwd":"/tmp"}})];
        for (asked, answered) in exchanges {
            lines.push(
                json!({"type":"event_msg", "payload":{"type":"user_message", "message":asked}}),
            );
            lines.push(
                json!({"type":"event_msg", "payload":{"type":"agent_message", "message":answered}}),
            );
        }
        let path = self.company.file(name);
        let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
        fs::write(&path, lines).unwrap();
        path
    }

    fn newest(&self, session: &str) -> (String, String, usize) {
        let mut turns = self.company.session(session);
        let count = turns.len();
        let (_, end, words) = turns.pop().unwrap();
        (end, words, count)
    }
}

#[test]
fn company_codex_hooks() {
    let company = Company::new();
    let (folder, settings) = (company.new.join(".oneiron"), company.new.join(".codex"));
    for made in [&folder, &settings] {
        fs::create_dir(made).unwrap();
        mode(made, 0o700);
    }
    let mut seat = Codex {
        company,
        hooks: Value::Null,
    };
    let binding = seat.binding("new/.oneiron/kit.txt", json!({}), json!({}));
    let prior = json!([{"hooks":[{"type":"command", "command":"/usr/bin/other"}]}]);
    let original = json!({"other":true, "hooks":{"Stop":prior, "PreToolUse":prior}});
    let config = settings.join("hooks.json");
    fs::write(&config, original.to_string()).unwrap();
    assert!(emits(&binding));
    let once = fs::read_to_string(&config).unwrap();
    assert!(emits(&binding));
    assert_eq!(fs::read_to_string(&config).unwrap(), once);
    assert!(!once.contains("ONEIRON_") && !once.contains("sh -c"));
    seat.hooks = serde_json::from_str(&once).unwrap();
    assert_eq!(seat.hooks["other"], true);
    assert_eq!(seat.hooks["hooks"]["Stop"][0], prior[0]);
    assert_eq!(seat.hooks["hooks"]["PreToolUse"], prior);

    // No binding that names the Owner's door, his key, an unread place or a far host, or that others read.
    let link = seat.company.file("link.seat");
    symlink(&seat.company.door, &link).unwrap();
    for [env, more] in cases(
        json!([[{"ONEIRON_DOOR":seat.company.door}, {}], [{"ONEIRON_DOOR":link}, {}], [{"ONEIRON_PLACE":"{no}"}, {}],
        [{"ONEIRON_AS":seat.company.machine.keys()}, {}], [{}, {"host":"far"}], [{}, {"program":"/bin/sh"}]]),
    ) {
        assert!(
            !emits(&seat.binding("new/.oneiron/bad.json", env.clone(), more.clone())),
            "{env} {more}"
        );
    }
    mode(&binding, 0o644);
    assert!(!emits(&binding), "others may read it");
    mode(&binding, 0o600);
    mode(&folder, 0o755);
    assert!(!emits(&binding), "an open folder");
    mode(&folder, 0o700);

    // A session's start opens nothing; its prompt opens one turn with the vault's recall.
    let kit = &seat.company;
    let words = "The amber-quince plan needs all seven ledgers.";
    let plan = kit.written(
        &kit.lead,
        &kit.place,
        "observation",
        "amber-quince plan",
        words,
        &[],
    );
    let transcript = seat.transcript("one.jsonl", "one", &[]);
    seat.send(
        "SessionStart",
        "one",
        json!({"source":"startup", "transcript_path":transcript}),
    );
    assert!(kit.session("one").is_empty());
    let asked = "audit the amber-quince plan";
    let all = json!({"kind":null, "tag":null, "about":null, "count":64});
    let number = kit.number(&kit.lead, &plan["note"], "notes.list", all);
    let shown = seat.send("UserPromptSubmit", "one", json!({"prompt":asked}));
    let recall: Value = serde_json::from_str(&shown).unwrap();
    let recall = text(&recall["hookSpecificOutput"]["additionalContext"]);
    assert!(
        recall.contains(&format!("- note {number}: \"amber-quince plan\" ("))
            && !shown.contains(text(&plan["note"])),
        "{shown}"
    );
    let (end, _, turns) = seat.newest("one");
    assert_eq!((&*end, turns), ("Incomplete", 1));
    // Its stop completes that turn with the transcript's words, never with the event's own.
    seat.transcript("one.jsonl", "one", &[(asked, "All seven are in order.")]);
    seat.send(
        "Stop",
        "one",
        json!({"transcript_path":transcript, "last_assistant_message":"FALLBACK"}),
    );
    let (end, words, count) = seat.newest("one");
    assert_eq!((&*end, count), ("Complete", 1));
    assert!(words.contains("All seven are in order.") && !words.contains("FALLBACK"));

    // Another file that names this session, another session's, or one that does not read: the turn stays as
    // it was and says its end is not kept. So does one whose session ended with it open, once.
    let swapped = seat.transcript(
        "swapped.jsonl",
        "one",
        &[(asked, "All seven are in order."), ("again", "FOREIGN")],
    );
    let foreign = seat.transcript("foreign.jsonl", "another", &[("again", "FOREIGN")]);
    let broken = kit.private("broken.jsonl", "{\"broken\": \n");
    for (session, transcript, turns) in [
        ("one", swapped, 2),
        ("two", foreign, 1),
        ("three", broken, 1),
    ] {
        if session != "one" {
            seat.send("SessionStart", session, json!({}));
        }
        seat.send("UserPromptSubmit", session, json!({"prompt":"again"}));
        seat.send(
            "Stop",
            session,
            json!({"transcript_path":transcript, "last_assistant_message":"FALLBACK"}),
        );
        let (end, words, count) = seat.newest(session);
        assert_eq!((&*end, count), ("Incomplete", turns), "{session}");
        assert!(
            words.contains("the end of this turn is not kept:"),
            "{words}"
        );
        assert!(!words.contains("FOREIGN") && !words.contains("FALLBACK"));
    }
    seat.send("SessionStart", "left", json!({}));
    seat.send(
        "UserPromptSubmit",
        "left",
        json!({"prompt":"an abandoned turn"}),
    );
    for event in ["SessionEnd", "SessionEnd", "Stop"] {
        seat.send(event, "left", json!({}));
        let (end, words, count) = seat.newest("left");
        assert!(
            end == "Incomplete"
                && count == 1
                && words.contains("the end of this turn is not kept:")
        );
    }
}
