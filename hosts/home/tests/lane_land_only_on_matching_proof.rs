//! A landing joins the shared branch only on a matching proof: the real host, the real `program.land` and the
//! installed client over a local bare remote. The walls, gitleaks, the compiler and the outside checks are stand-ins.
//! A landing names every step that is not met, so one landing shows many faults.

use pack_program::forms::{LandState, LandingSeen};
use pack_program::{REQUIRED_UNMET, SCAN_HIT};
use proofs_host::Machine;
use proofs_host::between::Between;
use proofs_host::program::{Home, Seat, read, said, script, wait_for};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const REQUIRED: &str = "program.land.required";
const SCAN: &str = "program.land.scan";
const GUARD: &str = "program.land.guard";
const REVIEW: &str = "program.review";
/// Every outside check the whole list declares, a member as a check of its own.
const OUTSIDE: [&str; 6] = [
    "build",
    "done",
    "hidden",
    "hidden/seams",
    "hidden/unit",
    "verifier",
];
const GREEN_GUARD: &str = "guard/layout green\nguard/links green\nguard green\n";

/// What the walls do: each says what its file in say/ holds, as a verdict on the candidate, a line or an exit. The
/// scan also does what say/during holds, in the landing's turn and between the client's two judgements.
const WALL: &str = r#"wall=$1; candidate=$4
[ "$wall" != guard ] || [ -z "${BUILDER_SAYS:-}" ] || exit 9
if [ "$wall" = scan ] && [ -e "$root/say/during" ]; then
  mv "$root/say/during" "$root/say/doing"
  sh -e "$root/say/doing" > "$root/say/did" || exit 7
fi
while read -r word rest; do
  case $word in
    exit) exit "$rest" ;;
    print) echo "$rest" ;;
    *) echo "verdict: $word $rest $candidate" ;;
  esac
done < "$root/say/$wall"
"#;
const GITLEAKS: &str = r#"for word in "$@"; do
  [ "${last:-}" != --report-path ] || report=$word
  last=$word
done
[ "$(cat "$root/say/gitleaks")" != silent ] || exit 0
echo '[]' > "$report"
"#;

/// One row of work, the builder's try of it, and the branch that try handed in.
struct Work {
    task: Value,
    attempt: Value,
    branch: String,
    head: String,
}

struct Lane {
    home: Home,
    builder: Seat,
    issuer: Seat,
    referee: Seat,
    reader: Seat,
    /// A question asked outside, and the last filing on it.
    asked: RefCell<BTreeMap<String, (Value, Value)>>,
    /// The machine's own names list a landing is given, beside the one the place declares.
    given: RefCell<String>,
    /// The host's PATH: the stand-ins, and this machine's tools without a gitleaks or a compiler.
    tools: String,
    folder: Machine,
    count: Cell<u32>,
}

fn sh(line: &str) -> String {
    said(Command::new("sh").arg("-ec").arg(line).output().unwrap())
        .trim()
        .into()
}

/// `told` names the steps of `steps` and no other ("step: cause; step: cause"), each for a cause that begins so.
#[track_caller]
fn named(told: &str, steps: &str) {
    let (told, steps): (Vec<_>, Vec<_>) = (told.split("; ").collect(), steps.split("; ").collect());
    let same = told.len() == steps.len()
        && told
            .iter()
            .zip(&steps)
            .all(|(told, step)| told.starts_with(step));
    assert!(same, "{steps:#?}: {told:#?}");
}

impl Lane {
    /// A machine with the walls' stand-ins and no other gitleaks or compiler, a builder's repository with its shared
    /// remote, and four seats. No list is declared yet.
    fn with(more: &[(&str, &str)]) -> Lane {
        // The machine's tools stand in a folder of their own, before the home they are given to.
        let machine = Machine::new();
        let tools = machine.folder();
        let root = tools.display().to_string();
        // land.sh uses GNU find -perm /222 and realpath -m. Isolate its tools
        // so removing a stand-in cannot reveal a developer's Cargo or gitleaks.
        let sys = tools.join("sys");
        fs::create_dir(&sys).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let find = |name: &str| {
            std::env::split_paths(&path)
                .map(|p| p.join(name))
                .find(|p| p.is_file())
        };
        let commands = "awk bash cat cut date env find flock git grep head ls mkdir mktemp mv od \
            paste python3 realpath rm rmdir sed sh sha256sum sleep sort tail timeout touch tr";
        for name in commands.split_ascii_whitespace() {
            let gnu = cfg!(target_os = "macos") && matches!(name, "find" | "realpath" | "timeout");
            let tool = if gnu { find(&format!("g{name}")) } else { None };
            let tool = tool
                .or_else(|| find(name))
                .unwrap_or_else(|| panic!("land.sh requires {name}"));
            symlink(tool, sys.join(name)).unwrap();
        }
        let path = format!("{root}/bin:{root}/sys");
        let cargo = format!("{root}/bin/cargo");
        let door = format!("{root}/door");
        let env = [
            ("PATH", path.as_str()),
            ("CARGO", &cargo),
            ("ONEIRON_DOOR", &door),
            ("LAND_RESUME_SECS", "1"),
            ("GIT_ALLOW_PROTOCOL", "file"),
        ];
        let home = Home::with_env(&["tasks", "program"], &[&env[..], more].concat());
        home.never_ask();
        let seat = |label: &str, powers: &[&str]| {
            let seat = home.seat(label);
            home.member(&seat);
            home.give(seat.holder(), &[&["memory.read"], powers].concat());
            seat
        };
        let hand_in = ["program.hand_in", "program.hand_in_cut", REVIEW];
        let tasks = ["tasks.take", "tasks.finish", "tasks.get"];
        let lane = Lane {
            builder: seat("builder", &[&tasks[..], &hand_in].concat()),
            issuer: seat("issuer", &[REVIEW]),
            referee: seat("referee", &[REVIEW]),
            reader: seat("reader", &["program.review_read", "program.landing"]),
            asked: RefCell::default(),
            given: RefCell::default(),
            tools: path.clone(),
            folder: machine,
            count: Cell::new(0),
            home,
        };
        lane.door(&lane.home.door);
        lane.stand_ins();
        lane
    }

    /// The programs the host starts find this door from now on: the Owner's, unless a test puts another in its place.
    fn door(&self, at: &Path) {
        let door = self.folder.folder().join("door");
        let _ = fs::remove_file(&door);
        symlink(at, door).unwrap();
    }

    fn stand_ins(&self) {
        let root = self.path("");
        let bin = self.folder.folder().join("bin");
        fs::create_dir_all(&bin).unwrap();
        symlink(bin, self.at("bin")).unwrap();
        let run = |name: &str, body: &str| {
            script(
                &self.at("bin"),
                name,
                &format!("#!/bin/sh\nroot='{root}'\n{body}"),
            );
        };
        run("cargo", "echo \"$*\" >> \"$root/cargo.log\"\n");
        run("gitleaks", GITLEAKS);
        run("wall", WALL);
        for (path, text) in [
            ("say/scan", "scan green\n"),
            ("say/guard", GREEN_GUARD),
            ("say/gitleaks", "clean\n"),
            ("place/names", "# one a line\nsecret-host\n"),
            ("place/second list", "second-host\n"),
            ("place/filenames", "# whatever the text\n*.pem\nPRIVATE*\n"),
            ("place/gitleaks", "the place's own rules\n"),
            ("place/verifier", "the verifier, revision 1\n"),
            ("place/hidden/unit", "a hidden test\n"),
            ("place/hidden/seams", "another hidden test\n"),
        ] {
            self.write(path, text);
        }
        let client = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_check.py");
        self.write("kit/day_check.py", &fs::read_to_string(client).unwrap());
        self.mode("kit/day_check.py", 0o444);
        self.mode("kit", 0o755);
        fs::create_dir(self.at("stamps")).unwrap();
        self.write("repo/README", "the base\n");
        self.write("repo/Cargo.toml", "[workspace]\nmembers = []\n");
        sh(&format!(
            "cd '{root}'; git init -q --bare -b main shared.git; git init -q -b main repo
            git -C repo config user.name lane; git -C repo config user.email lane@example.invalid
            git -C repo add .; git -C repo commit -q -m base; git -C repo push -q '{root}/shared.git' main
            git clone -q shared.git elsewhere"
        ));
        let hook = format!("#!/bin/sh\necho push >> '{root}/pushes'\n");
        script(&self.at("shared.git/hooks"), "post-receive", &hook);
    }

    fn at(&self, path: &str) -> PathBuf {
        self.home.file(path)
    }

    fn path(&self, path: &str) -> String {
        self.at(path).to_str().unwrap().trim_end_matches('/').into()
    }

    fn write(&self, path: &str, text: &str) {
        fs::create_dir_all(self.at(path).parent().unwrap()).unwrap();
        fs::write(self.at(path), text).unwrap();
    }

    fn mode(&self, path: &str, mode: u32) {
        fs::set_permissions(self.at(path), Permissions::from_mode(mode)).unwrap();
    }

    fn lines(&self, path: &str) -> usize {
        fs::read_to_string(self.at(path)).map_or(0, |text| text.lines().count())
    }

    fn git(&self, folder: &str, args: &str) -> String {
        sh(&format!("git -C '{}' {args}", self.path(folder)))
    }

    /// What the shared branch holds, and how often it was pushed to.
    fn shared(&self) -> (String, usize) {
        (
            self.git("shared.git", "rev-parse main"),
            self.lines("pushes"),
        )
    }

    fn set(&self, key: &str, text: &str) {
        self.home.set(key, json!({"Text": text}));
    }

    fn setting(&self, key: &str) -> String {
        self.home.setting(key).as_str().unwrap_or_default().into()
    }

    /// The place's list: each step by its name, the files it reads, and its members.
    fn declare(&self, steps: &[(&str, &[&str], &[&str])]) {
        let steps = steps.iter().map(|(name, inputs, members)| {
            let inputs: Vec<_> = inputs.iter().map(|path| self.at(path)).collect();
            json!({"name": name, "inputs": inputs, "members": members})
        });
        let sum = sh(&format!("sha256sum '{}'", self.path("kit/day_check.py")));
        let client = json!({"path": self.at("kit/day_check.py"), "sha256": sum[..64],
            "door": self.home.seats, "reader": self.reader.folder});
        let steps: Vec<_> = steps.collect();
        let rule = json!({"place": self.home.place, "client": client, "steps": steps});
        self.set(REQUIRED, &json!([rule]).to_string());
    }

    /// The Owner's command for a wall; a guard no list declares is run as the builder's environment stands.
    fn wall(&self, key: &str, wall: &str) {
        let wall = format!("'{}' {wall} \"$1\" \"$2\" \"$3\"", self.path("bin/wall"));
        self.set(key, &wall);
    }

    fn next(&self) -> u32 {
        self.count.set(self.count.get() + 1);
        self.count.get()
    }

    fn fresh(&self) -> Value {
        json!(format!("01{:064x}", self.next()))
    }

    /// The done command: it leaves a line each time it is run.
    fn done(&self) -> String {
        format!(
            "echo ran >> '{}'; test -f README && echo ready",
            self.path("done.log")
        )
    }

    /// A row the builder took: a branch off the shared branch that adds one file, passed at its head, handed in.
    fn work(&self, file: &str, text: &str) -> Work {
        let task = self.task();
        let taken = self
            .home
            .by(&self.builder, "tasks.take", json!({ "task": task }));
        self.branch(task, taken["attempt"].clone(), file, text)
    }

    fn task(&self) -> Value {
        let line = format!("row {}", self.next());
        let brief = json!({"objective": line, "intent": "", "limits": [], "read_first": [],
            "done_means": [self.done(), "ready"], "ask_when": []});
        let task = json!({"line": line, "role": "Task", "brief": brief, "parent": null, "waits_on": [],
            "due": null, "type_ref": null, "assignee": null, "open_to_take": true, "watch": false,
            "origin": null, "written_from": [], "caller_key": null});
        self.home.owner("tasks.create", task)["task"].take()
    }

    fn branch(&self, task: Value, attempt: Value, file: &str, text: &str) -> Work {
        let branch = format!("row/{}", self.next());
        let (tree, shared) = (self.path(&branch), self.path("shared.git"));
        self.git("repo", &format!("fetch -q '{shared}' main"));
        self.git(
            "repo",
            &format!("worktree add -q -b {branch} '{tree}' FETCH_HEAD"),
        );
        let head = String::new();
        let mut work = Work {
            task,
            attempt,
            branch,
            head,
        };
        self.changes(&mut work, file, text);
        work
    }

    fn changes(&self, work: &mut Work, file: &str, text: &str) {
        self.write(&format!("{}/{file}", work.branch), text);
        self.git(&work.branch, "add .");
        self.git(&work.branch, "commit -q -m 'a harmless line'");
        work.head = self.git(&work.branch, "rev-parse HEAD");
        self.stamp(work, "");
        self.run(work, json!([["BUILDER_SAYS", "green"]]));
        self.home
            .by(&self.builder, "program.hand_in", self.hand_in(work));
    }

    fn run(&self, work: &Work, env: Value) {
        let run = json!({"work": work.task, "worktree": self.at(&work.branch), "command": self.done(),
            "expect": "ready", "env": env});
        self.home.owner("program.run", run);
        wait_for("the builder's run", || {
            let run = self.home.owner("program.read", work.task.clone());
            (run["state"] == "Ended").then(|| assert_eq!(run["passed"], true, "{run}"))
        });
    }

    fn hand_in(&self, work: &Work) -> Value {
        json!({"work": work.task, "repo": self.at("repo"), "branch": work.branch, "head": work.head})
    }

    /// The stamp kept outside for a hand-in: a patch on its squash, or an empty one.
    fn stamp(&self, work: &Work, patch: &str) {
        self.write(&format!("stamps/{}.diff", work.head), patch);
    }

    /// What the landing will ask the client, on the shared branch as it stands.
    fn question(&self, work: &Work) -> Value {
        let settings = [("policy", REQUIRED), ("scan", SCAN), ("guard", GUARD)];
        let settings = settings.map(|(step, key)| (step, json!([key, self.setting(key).trim()])));
        let rules: Value = serde_json::from_str(&self.setting(REQUIRED)).unwrap();
        json!({"work": work.task, "branch": work.branch, "head": work.head, "target": "main",
            "remote": self.at("shared.git"), "place": self.home.place, "task": work.task,
            "attempt": work.attempt, "kept": work.attempt, "builders": [self.builder.id],
            "private": self.given.borrow().clone(), "done": [self.done(), "ready"],
            "env": [["BUILDER_SAYS", "green"]], "fence": null, "admitted": null,
            "build": "build --workspace --all-targets --manifest-path",
            "settings": BTreeMap::from(settings), "rule": rules[0]})
    }

    /// The outside preflight: what the client says is to be judged of this work now.
    fn day(&self, question: &Value) -> Value {
        self.git(
            "repo",
            &format!("fetch -q '{}' main", self.path("shared.git")),
        );
        self.write("question", &question.to_string());
        let mut client = Command::new("python3");
        client
            .args(["-I", "-B"])
            .arg(self.at("kit/day_check.py"))
            .arg("subjects");
        client.arg(self.at("repo/.git")).arg(self.shared().0);
        client.env("PATH", &self.tools);
        client
            .stdin(fs::File::open(self.at("question")).unwrap())
            .stderr(Stdio::inherit());
        serde_json::from_str(&said(client.output().unwrap())).unwrap()
    }

    /// The Owner names who judges ahead of a landing, for one policy: the declared list as it reads now.
    fn empower(&self, day: &Value, referees: &[&Seat]) {
        let rule = |who: &&Seat| json!({"place": self.home.place, "phase": "Ahead", "policy": day["policy"], "referee": who.id});
        let rules: Value = referees.iter().map(rule).collect();
        self.set("program.review.policy", &rules.to_string());
    }

    fn ask(&self, subject: &Value) -> (Value, Value) {
        if let Some(known) = self.asked.borrow().get(&subject.to_string()) {
            return known.clone();
        }
        let request = json!({"Request": {"key": self.fresh(), "subject": subject}});
        let request = self.home.by(&self.issuer, REVIEW, request)["id"].take();
        let asked = (request, Value::Null);
        self.asked
            .borrow_mut()
            .insert(subject.to_string(), asked.clone());
        asked
    }

    fn filing(&self, subject: &Value, decision: &str) -> Value {
        let (request, last) = self.ask(subject);
        json!({"File": {"key": self.fresh(), "request": request, "issuer": self.issuer.id,
            "subject": subject, "decision": decision, "supersedes": last}})
    }

    fn filed(&self, subject: &Value, filing: &Value) {
        let request = self.ask(subject).0;
        let filed = (request, filing["id"].clone());
        self.asked.borrow_mut().insert(subject.to_string(), filed);
    }

    fn judged(&self, who: &Seat, subject: &Value, decision: &str) {
        let filing = self.home.by(who, REVIEW, self.filing(subject, decision));
        self.filed(subject, &filing);
    }

    /// Every outside check approved for exactly what would land now.
    fn prove(&self, work: &Work) -> Value {
        let day = self.day(&self.question(work));
        self.empower(&day, &[&self.referee]);
        for subject in day["subjects"].as_object().unwrap().values() {
            self.judged(&self.referee, subject, "Approve");
        }
        day
    }

    /// What a seat types to call a verb here, as a line of a shell.
    fn typed(&self, who: &Seat, verb: &str, args: &Value) -> String {
        let program = proofs_host::program::program();
        let (door, key) = (self.home.seats.display(), who.folder.display());
        let (program, place) = (program.display(), &self.home.place);
        format!(
            "ONEIRON_DOOR='{door}' '{program}' --as '{key}' call {verb} --place '{place}' '{args}'\n"
        )
    }

    /// Another lane pushes to the shared branch.
    fn elsewhere(&self) -> String {
        format!(
            "cd '{}'; git fetch -q origin; git reset -q --hard origin/main; echo more >> other.txt
            git add other.txt; git -c user.name=other -c user.email=o@example.invalid commit -q -m other
            git push -q origin HEAD:main\n",
            self.path("elsewhere")
        )
    }

    /// What happens in the landing's turn: the scan does it, and keeps the answer.
    fn during(&self, line: &str) {
        let _ = fs::remove_file(self.at("say/did"));
        self.write("say/during", line);
    }

    fn start(&self, work: &Work) {
        let onto = json!({"work": work.task, "target": "main", "remote": self.at("shared.git"),
            "private": self.given.borrow().clone()});
        self.home.owner("program.land", onto);
    }

    fn ended(&self, work: &Work) -> LandingSeen {
        wait_for("the landing", || {
            let seen = self.home.owner("program.landing", work.task.clone());
            Some(read::<LandingSeen>(&seen)).filter(|seen| seen.state != LandState::Landing)
        })
    }

    fn land(&self, work: &Work) -> LandingSeen {
        self.start(work);
        self.ended(work)
    }

    /// The landing that was started on `stood` joined the shared branch: one commit on it, pushed once.
    #[track_caller]
    fn landed(&self, work: &Work, commit: &Value, stood: &(String, usize)) -> LandingSeen {
        let seen = self.ended(work);
        assert_eq!(seen.state, LandState::Landed, "{seen:?}");
        let joined = self.git("shared.git", &format!("rev-list {}..main", stood.0));
        assert_eq!(
            (seen.commit.as_deref(), commit),
            (Some(&joined[..]), &json!(joined))
        );
        assert_eq!(self.lines("pushes"), stood.1 + 1);
        seen
    }

    #[track_caller]
    fn lands(&self, work: &Work, commit: &Value) -> LandingSeen {
        let stood = self.shared();
        self.start(work);
        self.landed(work, commit, &stood)
    }

    /// The steps the landing names as not met, whatever else moved the shared branch.
    #[track_caller]
    fn faults(&self, work: &Work) -> String {
        self.start(work);
        self.unmet(work)
    }

    /// The same of the landing that is in flight.
    #[track_caller]
    fn unmet(&self, work: &Work) -> String {
        let seen = self.ended(work);
        assert_eq!(
            (&seen.state, &seen.commit),
            (&LandState::HandedIn, &None),
            "{seen:?}"
        );
        let why = seen.why.unwrap_or_default();
        let told = why.strip_prefix(&format!("{REQUIRED_UNMET}: "));
        let told = told.and_then(|told| told.strip_suffix("; nothing was pushed"));
        told.unwrap_or_else(|| panic!("{why}")).into()
    }

    /// The same, and nothing was pushed.
    #[track_caller]
    fn held(&self, work: &Work, steps: &str) {
        let stood = self.shared();
        named(&self.faults(work), steps);
        assert_eq!(self.shared(), stood);
    }

    /// The landing ended so on a wall's hit, and nothing was pushed.
    #[track_caller]
    fn stopped(&self, work: &Work, state: LandState, hit: &str) {
        let stood = self.shared();
        let seen = self.land(work);
        let told = format!(
            "{} {}",
            seen.why.clone().unwrap_or_default(),
            seen.hits.join(", ")
        );
        assert!(seen.state == state && told.contains(hit), "{hit}: {seen:?}");
        assert_eq!(self.shared(), stood);
    }
}

/// The place's whole list: every public wall, and four outside checks, two of the steps compound.
fn whole_list(lane: &Lane) {
    lane.declare(&[
        ("scan", &["bin/wall"], &[]),
        ("guard", &["bin/wall"], &["layout", "links"]),
        ("gitleaks", &["place/gitleaks"], &[]),
        ("names", &["place/names"], &[]),
        ("filenames", &["place/filenames"], &[]),
        ("stamp", &["stamps"], &[]),
        ("done", &[], &[]),
        ("build", &[], &[]),
        ("verifier", &["place/verifier"], &[]),
        ("hidden", &["place/hidden"], &["unit", "seams"]),
    ]);
    lane.wall(SCAN, "scan");
    lane.wall(GUARD, "guard");
}

/// Every outside check is asked, answered and approved for this very candidate, or the landing names it; then it
/// lands once as the commit that was judged, stamp and all, and nothing is compiled or run a second time.
#[test]
fn lane_piece() {
    let lane = Lane::with(&[]);
    whole_list(&lane);
    let work = lane.work("one.txt", "PRIVATE is only a word here\n");
    let stamp = "diff --git a/STAMP b/STAMP\nnew file mode 100644\n--- /dev/null\n+++ b/STAMP\n@@ -0,0 +1 @@\n+stamped\n";
    lane.stamp(&work, stamp);
    let checks = [
        "done",
        "build",
        "verifier",
        "hidden",
        "hidden/unit",
        "hidden/seams",
    ];
    let every = checks.map(|check| format!("{check}: missing: no outside review of it is asked"));
    lane.held(&work, &every.join("; "));
    let day = lane.day(&lane.question(&work));
    let subjects = day["subjects"].as_object().unwrap();
    assert_eq!(subjects.keys().collect::<Vec<_>>(), OUTSIDE);
    lane.empower(&day, &[&lane.referee]);
    lane.ask(&subjects["done"]);
    for (check, decision) in [
        ("build", "Reject"),
        ("verifier", "Approve"),
        ("hidden", "Approve"),
        ("hidden/unit", "Reject"),
    ] {
        lane.judged(&lane.referee, &subjects[check], decision);
    }
    lane.held(
        &work,
        "done: unanswered; build: rejecting; hidden/unit: rejecting; hidden/seams: missing",
    );
    // The hand-in stands while it waits for evidence, and lands at no other place.
    let cut = lane.home.by(
        &lane.builder,
        "program.hand_in_cut",
        json!({"work": work.task}),
    );
    assert_eq!(cut["current"]["head"], json!(work.head), "{cut}");
    let onto = json!({"work": work.task, "target": "main", "remote": lane.at("shared.git"), "private": ""});
    let away = json!({"verb": "program.land", "args": onto, "place": proofs_host::program::world(), "call": "away"});
    let away = lane.home.ask("call", away);
    assert_eq!(proofs_host::program::word(&away), "program.claim_unread");

    // A filing that takes the place of the first clears a check. After the push the builder's own step closes the try.
    lane.prove(&work);
    let finish = json!({"task": work.task, "attempt": "@attempt", "result": "landed at @commit", "behind": null, "judged": null});
    let finish = lane.typed(&lane.builder, "tasks.finish", &finish);
    let finish = finish
        .replace("@attempt", "'$LAND_ATTEMPT'")
        .replace("@commit", "'$LAND_COMMIT'");
    let name: String = work
        .task
        .as_str()
        .unwrap()
        .bytes()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let answer = lane.path("finished");
    lane.write(
        &format!("repo/.git/oneiron-land/after/{name}"),
        &format!("exec > '{answer}'\n{finish}"),
    );
    let runs = lane.lines("done.log");
    let seen = lane.lands(&work, &day["commit"]);
    assert_eq!((lane.lines("done.log"), lane.lines("cargo.log")), (runs, 0));
    assert_eq!(lane.git("shared.git", "show main:STAMP"), "stamped");
    let record = seen.scan.unwrap();
    for told in [
        "the done command, judged outside",
        "build: judged outside",
        day["candidate"].as_str().unwrap(),
    ] {
        assert!(record.contains(told), "{told}: {record}");
    }
    let moved: Value = serde_json::from_slice(&fs::read(answer).unwrap()).unwrap();
    assert_eq!(
        (&moved["output"]["state"], &moved["output"]["attempt"]),
        (&json!("Done"), &work.attempt)
    );
    let stood = lane.shared();
    assert_eq!(
        (lane.land(&work).commit, lane.shared()),
        (seen.commit, stood)
    );
}

/// Every public wall declared and none set.
fn public_walls(lane: &Lane) {
    lane.declare(&[
        ("scan", &["bin/wall"], &[]),
        ("guard", &["bin/wall"], &["layout", "links"]),
        ("gitleaks", &["place/gitleaks"], &[]),
        ("names", &["place/names"], &[]),
        ("filenames", &["place/filenames"], &[]),
        ("stamp", &["stamps"], &[]),
    ]);
}

/// The public walls where the place lacks a file, a command or a tool, and where one meets a name; and the client
/// itself, which nobody may write.
#[test]
fn walls_that_are_not_there_or_meet_a_name() {
    let lane = Lane::with(&[]);
    public_walls(&lane);
    let work = lane.work("two.txt", "PRIVATE is only a word here\n");
    let names = fs::read_to_string(lane.at("place/names")).unwrap();
    let filenames = fs::read_to_string(lane.at("place/filenames")).unwrap();
    fs::rename(lane.at("bin/gitleaks"), lane.at("bin/away")).unwrap();
    lane.held(
        &work,
        "scan: not configured; guard: not configured; gitleaks: not installed",
    );
    fs::rename(lane.at("bin/away"), lane.at("bin/gitleaks")).unwrap();
    lane.wall(SCAN, "scan");
    lane.wall(GUARD, "guard");
    fs::remove_file(lane.at("place/names")).unwrap();
    lane.write("place/filenames", "# no line\n\n");
    lane.held(&work, "names: not configured; filenames: not configured");
    lane.write("place/names", &names);
    lane.write("place/filenames", &filenames);
    lane.given.replace(lane.path("place/none"));
    lane.held(&work, "names: not configured");
    lane.given.replace(String::new());
    fs::remove_file(lane.at(&format!("stamps/{}.diff", work.head))).unwrap();
    lane.held(&work, "stamp: missing");
    lane.stamp(
        &work,
        "--- a/README\n+++ b/README\n@@ -1 +1 @@\n-not the base\n+stamped\n",
    );
    lane.held(&work, "stamp: rejecting");
    lane.stamp(&work, "");

    lane.write("place/names", "only a word\n");
    lane.stopped(&work, LandState::Stopped, "two.txt (names: ");
    lane.write("place/names", &names);
    lane.write("place/filenames", "two.*\n");
    lane.held(
        &work,
        "filenames: rejecting: a forbidden name in the range: two.txt",
    );
    lane.write("place/filenames", &filenames);
    lane.mode("kit/day_check.py", 0o644);
    lane.held(&work, "day_check: not installed");
    let client = fs::read_to_string(lane.at("kit/day_check.py")).unwrap();
    lane.write("kit/day_check.py", &format!("{client}\n"));
    lane.mode("kit/day_check.py", 0o444);
    lane.held(&work, "day_check: not installed");
}

/// A wall that says nothing of this candidate, or less than all of it, or refuses it, or hits.
#[test]
fn a_wall_is_heard_on_this_candidate_alone() {
    let lane = Lane::with(&[]);
    public_walls(&lane);
    lane.wall(SCAN, "scan");
    lane.wall(GUARD, "guard");
    let work = lane.work("two.txt", "PRIVATE is only a word here\n");
    lane.write("say/gitleaks", "silent\n");
    lane.held(&work, "gitleaks: unanswered");
    lane.write("say/gitleaks", "clean\n");
    let other = format!("print verdict: scan green {}\n", "0".repeat(64));
    let red = "guard green\nguard/layout green\nguard/links red\n";
    let all = "guard: unanswered; guard/layout: missing; guard/links: missing";
    for (wall, said, steps) in [
        ("scan", "print all is well\n", "scan: unanswered"),
        ("scan", &other, "scan: unanswered"),
        ("scan", "scan red\n", "scan: rejecting"),
        ("guard", "", all),
        (
            "guard",
            "guard green\nguard/layout green\n",
            "guard/links: missing",
        ),
        ("guard", red, "guard/links: rejecting"),
    ] {
        lane.write(&format!("say/{wall}"), said);
        lane.held(&work, steps);
        lane.write("say/scan", "scan green\n");
    }
    lane.write("say/guard", "print a broken link\nexit 3\n");
    lane.stopped(
        &work,
        LandState::HandedBack,
        "land.guard_red: the guard the Owner set exited 3",
    );
    lane.write("say/guard", GREEN_GUARD);
}

/// A verdict is about one base, one hand-in, one policy, and is read again right before the push: what moves, before
/// the landing or in its turn, is judged again. No builder's own verdict clears a hand-in.
#[test]
fn what_moves_is_judged_again() {
    let lane = Lane::with(&[]);
    lane.declare(&[
        ("verifier", &["place/verifier"], &[]),
        ("names", &["place/names"], &[]),
        ("stamp", &["stamps"], &[]),
    ]);
    lane.wall(SCAN, "scan");
    let mut work = lane.work("three.txt", "a third harmless line\n");
    let day = lane.prove(&work);
    let drifted =
        |what: &str| format!("verifier: drifted: what was judged outside had another {what}");
    lane.empower(&day, &[]);
    lane.held(&work, "verifier: drifted: its referee is no longer named");
    lane.empower(&day, &[&lane.referee]);
    sh(&lane.elsewhere());
    lane.held(&work, &drifted("base, tree, commit, range"));
    lane.prove(&work);
    lane.write("place/names", "secret-host\nanother-host\n");
    lane.held(&work, &drifted("inputs:names"));

    // In the turn, once the client judged it green: the base moves on, or is set back under itself.
    for back in [false, true] {
        // Two commits on, so that the base before it was never judged.
        sh(&lane.elsewhere().repeat(2));
        lane.prove(&work);
        let (base, pushes) = lane.shared();
        let update = format!(
            "git --git-dir='{}' update-ref refs/heads/main {base}",
            lane.path("shared.git")
        );
        lane.during(&if back {
            format!("{update}^\n")
        } else {
            lane.elsewhere()
        });
        named(&lane.faults(&work), &drifted("base"));
        assert_eq!(lane.lines("pushes"), pushes + usize::from(!back));
        if back {
            sh(&update);
        }
    }
    let day = lane.prove(&work);
    let declared = lane.setting(REQUIRED);
    let revised = declared.replace("place/verifier", "place/hidden/unit");
    let revise = json!({"key": REQUIRED, "place": "Vault", "value": {"Text": revised}});
    let program = proofs_host::program::program();
    let owner = format!(
        "ONEIRON_DOOR='{}' '{}' call",
        lane.home.door.display(),
        program.display()
    );
    lane.during(&format!("{owner} setting.set '{revise}'\n"));
    lane.held(&work, "policy: drifted");
    lane.set(REQUIRED, &declared);
    let subject = &day["subjects"]["verifier"];
    let reject = lane.filing(subject, "Reject");
    lane.during(&lane.typed(&lane.referee, REVIEW, &reject));
    lane.held(&work, "verifier: rejecting");
    let filed: Value = serde_json::from_slice(&fs::read(lane.at("say/did")).unwrap()).unwrap();
    lane.filed(subject, &filed["output"]);
    lane.judged(&lane.referee, subject, "Approve");
    let stood = lane.shared();
    let again = lane.typed(&lane.builder, "program.hand_in", &lane.hand_in(&work));
    lane.during(&again);
    lane.start(&work);
    wait_for("the hand-in in the turn", || {
        lane.at("say/did").exists().then_some(())
    });
    assert_eq!(lane.ended(&work).state, LandState::HandedIn);
    let turn = lane.at("repo/.git/oneiron-land/6d61696e");
    let numbered = |name: String| name.bytes().all(|byte| byte.is_ascii_digit());
    wait_for("the end of the turn", || {
        let mut held = fs::read_dir(&turn).unwrap().flatten();
        (!held.any(|file| numbered(file.file_name().into_string().unwrap()))).then_some(())
    });
    assert_eq!(lane.shared(), stood);

    lane.changes(&mut work, "three.txt", "a harmless line in its place\n");
    lane.held(&work, &drifted("hand_in, tree, commit, range, stack"));
    let day = lane.day(&lane.question(&work));
    let subject = &day["subjects"]["verifier"];
    lane.empower(&day, &[&lane.referee, &lane.builder]);
    lane.judged(&lane.builder, subject, "Approve");
    lane.held(
        &work,
        "verifier: unanswered: only a builder of the hand-in cleared it",
    );
    lane.judged(&lane.referee, subject, "Approve");
    lane.lands(&work, &day["commit"]);
}

/// The Owner's scan that hits leaves the record it leaves where nothing is declared; a landing its host's stop cuts,
/// in its checks or after its push, ends landed once.
#[test]
fn a_landing_cut_by_its_hosts_stop_ends_landed_once() {
    let mut lane = Lane::with(&[]);
    lane.declare(&[("scan", &["bin/wall"], &[])]);
    lane.wall(SCAN, "scan");
    let work = lane.work("four.txt", "a fourth harmless line\n");
    let day = lane.day(&lane.question(&work));
    lane.write("say/scan", "print four.txt:1: what it matched\nexit 3\n");
    lane.stopped(&work, LandState::HandedIn, "four.txt:1");
    let hit = lane.land(&work);
    assert!(hit.why.as_deref().unwrap().starts_with(SCAN_HIT), "{hit:?}");
    let declared = lane.setting(REQUIRED);
    lane.set(REQUIRED, "");
    assert_eq!(lane.land(&work), hit);
    lane.set(REQUIRED, &declared);
    lane.write("say/scan", "scan green\n");

    lane.during(&format!("touch '{}'; exec sleep 300\n", lane.path("held")));
    let stood = lane.shared();
    lane.start(&work);
    wait_for("the landing in its scan", || {
        lane.at("held").exists().then_some(())
    });
    lane.home.restart();
    let seen = lane.landed(&work, &day["commit"], &stood);
    assert!(
        seen.scan
            .unwrap()
            .contains("sent again after its host's stop")
    );

    let work = lane.work("five.txt", "a fifth harmless line\n");
    let day = lane.day(&lane.question(&work));
    let first = lane.path("published");
    let after =
        format!("if [ ! -e '{first}' ]; then : > '{first}'; exec sleep 300; fi; echo \"after $1\"");
    lane.set("program.land.after", &after);
    let stood = lane.shared();
    lane.start(&work);
    wait_for("the landing after its push", || {
        lane.at("published").exists().then_some(())
    });
    lane.home.restart();
    let seen = lane.landed(&work, &day["commit"], &stood);
    assert!(
        seen.scan
            .unwrap()
            .contains("nothing was merged or pushed again")
    );
    assert_eq!(
        seen.after,
        Some(format!("after: after {}", lane.shared().0))
    );
}

/// Where nothing is declared a landing asks for no evidence, says what was not set, and compiles as before. A list
/// declared while a landing waits for its turn holds that landing.
#[test]
fn rule_introduced_before_the_turn() {
    let lane = Lane::with(&[]);
    fs::remove_file(lane.at("bin/gitleaks")).unwrap();
    let work = lane.work("PRIVATE.pem", "a harmless line under any name\n");
    let runs = lane.lines("done.log");
    let stood = lane.shared();
    let seen = lane.land(&work);
    let record = lane
        .landed(&work, &json!(seen.commit), &stood)
        .scan
        .unwrap();
    for told in [
        "the done command, passed on the merged tree",
        "scan: not set",
        "guard: not set",
        "no names list given",
        "no gitleaks on this machine",
        "of Cargo.toml, passed",
    ] {
        assert!(record.contains(told), "{told}: {record}");
    }
    assert_eq!(
        (lane.lines("done.log"), lane.lines("cargo.log")),
        (runs + 1, 1)
    );

    let work = lane.work("queued", "plain\n");
    let draw = lane.at("repo/.git/oneiron-land/6d61696e/draw");
    let lock = fs::File::options()
        .create(true)
        .append(true)
        .open(draw)
        .unwrap();
    lock.lock().unwrap();
    lane.start(&work);
    lane.declare(&[("verifier", &[], &[])]);
    drop(lock);
    let seen = lane.ended(&work);
    assert!(seen.state == LandState::HandedIn && seen.why.unwrap().contains("policy: drifted"));
    lane.held(&work, "verifier: missing");
}

/// A landing in its scan where no list is declared, its host given these variables too.
fn in_its_scan(env: &[(&str, &str)]) -> (Lane, Work) {
    let lane = Lane::with(env);
    lane.wall(SCAN, "scan");
    let work = lane.work("early", "plain\n");
    lane.during(&format!("touch '{}'; exec sleep 300\n", lane.path("held")));
    lane.start(&work);
    wait_for("the landing in its scan", || {
        lane.at("held").exists().then_some(())
    });
    (lane, work)
}

/// The host stops and starts again, and the landing is sent again before its door is there: it has asked three times,
/// heard no answer, and is still in flight.
fn restart_before_the_door(lane: &mut Lane) {
    lane.home.stop();
    let early = Between::new(&lane.at("nowhere"), |_| None);
    lane.door(&early.door);
    lane.home.open();
    wait_for("the landing at its door", || {
        (early.asked().len() > 2).then_some(())
    });
}

/// Sent again before the door is there, a landing waits for it, and lands once.
#[test]
fn restarted_with_no_rule_waits_for_the_door_and_lands() {
    let (mut lane, work) = in_its_scan(&[]);
    let stood = lane.shared();
    restart_before_the_door(&mut lane);
    lane.door(&lane.home.door);
    let commit = json!(lane.ended(&work).commit);
    let record = lane.landed(&work, &commit, &stood).scan.unwrap();
    assert!(
        record.contains("sent again after its host's stop"),
        "{record}"
    );
}

/// The wait forgives no change: a list declared before the door is there holds the landing by its own cause.
#[test]
fn restarted_with_no_rule_is_held_by_a_rule_declared_since() {
    let (mut lane, work) = in_its_scan(&[]);
    let stood = lane.shared();
    restart_before_the_door(&mut lane);
    lane.declare(&[("verifier", &[], &[])]);
    lane.door(&lane.home.door);
    named(&lane.unmet(&work), "policy: drifted");
    assert_eq!(lane.shared(), stood);
}

/// The wait ends: no answer in all of it holds the landing, where no door is there and where one hears its call and
/// never answers.
#[test]
fn restarted_with_no_rule_is_held_when_no_door_answers() {
    let (mut lane, work) = in_its_scan(&[("LAND_POLICY_WAIT_SECS", "3")]);
    let stood = lane.shared();
    lane.home.stop();
    lane.door(&lane.at("nowhere"));
    lane.home.open();
    named(&lane.unmet(&work), "policy: unanswered");
    let mute = Between::new(&lane.home.door, |_| {
        loop {
            std::thread::park();
        }
    });
    lane.door(&mute.door);
    lane.start(&work);
    named(&lane.unmet(&work), "policy: unanswered");
    assert!(mute.asked().iter().any(|asked| asked["method"] == "call"));
    assert_eq!(lane.shared(), stood);
}

/// A second request on the same subject that is rejected in the turn holds the landing the first one cleared.
#[test]
fn second_request_rejected_during_scan() {
    let lane = Lane::with(&[]);
    lane.declare(&[("verifier", &[], &[])]);
    lane.wall(SCAN, "scan");
    let work = lane.work("two-requests", "plain\n");
    let day = lane.prove(&work);
    let subject = &day["subjects"]["verifier"];
    let request = json!({"Request": {"key": lane.fresh(), "subject": subject}});
    let reject = json!({"File": {"key": lane.fresh(), "request": "@second", "issuer": lane.issuer.id,
        "subject": subject, "decision": "Reject", "supersedes": null}});
    let ask = lane.typed(&lane.issuer, REVIEW, &request);
    let file = lane
        .typed(&lane.referee, REVIEW, &reject)
        .replace("@second", "'\"$second\"'");
    let id = "python3 -c 'import json,sys; print(json.load(sys.stdin)[\"output\"][\"id\"])'";
    let plain = lane.branch(json!("plain-work"), Value::Null, "plain.txt", "plain\n");
    lane.held(
        &plain,
        "verifier: missing: the hand-in names no task and no try",
    );
    lane.during(&format!("second=$({} | {id})\n{file}", ask.trim()));
    lane.held(&work, "verifier: rejecting");
}

/// The two names lists, the place's files and the machine's own, are read whole and again in the turn; so is the
/// scanner itself. A declared list leaves the walls their two arguments.
#[test]
fn private_list_revised_during_scan() {
    let lane = Lane::with(&[]);
    let lists: &[&str] = &["place/names", "place/second list"];
    lane.declare(&[
        ("names", lists, &[]),
        ("gitleaks", &["place/gitleaks"], &[]),
    ]);
    lane.wall(SCAN, "scan");
    for (file, text, hit) in [
        ("hosts", "SECOND-host\n", "hosts (names:"),
        (
            "Cargo.lock",
            "name = \"secret-host\"\n",
            "Cargo.lock (names:",
        ),
    ] {
        let work = lane.work(file, text);
        lane.stopped(&work, LandState::Stopped, hit);
    }
    let work = lane.work("machine", "new-host\n");
    let private = lane.path("place/private");
    lane.write("place/private", "old-host\n");
    lane.given.replace(private.clone());
    let tool = lane.path("bin/gitleaks");
    for (line, fault) in [
        (
            format!("echo '# next version' >> '{tool}'\n"),
            "day_check: drifted",
        ),
        (
            format!("mv '{tool}' '{tool}.away'\n"),
            "gitleaks: not installed",
        ),
    ] {
        lane.during(&line);
        lane.held(&work, fault);
    }
    fs::rename(format!("{tool}.away"), &tool).unwrap();
    lane.during(&format!("echo new-host >> '{private}'\n"));
    lane.held(&work, "day_check: drifted");
    lane.stopped(&work, LandState::Stopped, "machine (a name or path");
    lane.given.replace(String::new());
    for key in [SCAN, GUARD] {
        lane.set(key, r#"test "$#" = 2 && echo two"#);
    }
    let day = lane.day(&lane.question(&work));
    let told = lane.lands(&work, &day["commit"]).scan.unwrap();
    assert!(
        told.contains("scan: two") && told.contains("guard: two"),
        "{told}"
    );
}

/// A verdict on the done command and the build is about how they would run: another environment, fence, tool or
/// build line is another question.
#[test]
fn changed_execution_inputs_need_new_done_and_build_verdicts() {
    let lane = Lane::with(&[]);
    lane.declare(&[("done", &[], &[]), ("build", &[], &[])]);
    let work = lane.work("execution", "plain\n");
    let day = lane.prove(&work);
    let question = lane.question(&work);
    for (field, value) in [
        ("fence", "host.fence.linux_landlock_run"),
        ("admitted", "tool:/tools"),
        (
            "build",
            "build --release --workspace --all-targets --manifest-path",
        ),
    ] {
        let mut changed = question.clone();
        changed[field] = json!(value);
        let other = lane.day(&changed);
        for check in ["done", "build"] {
            assert_ne!(
                other["subjects"][check], day["subjects"][check],
                "{check}: {field}"
            );
        }
    }
    lane.run(
        &work,
        json!([["BUILDER_SAYS", "green"], ["RUSTFLAGS", "-Dwarnings"]]),
    );
    let runs = lane.lines("done.log");
    let drifted = "drifted: what was judged outside had another inputs:done, inputs:build";
    lane.held(&work, &format!("done: {drifted}; build: {drifted}"));
    assert_eq!((lane.lines("done.log"), lane.lines("cargo.log")), (runs, 0));
}
