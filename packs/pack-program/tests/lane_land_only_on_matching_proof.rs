//! A landing joins the shared branch only on a matching proof (row lane-land-only-on-matching-proof): the real host,
//! the real `program.land` and the installed client over a local bare remote. The walls, gitleaks, the compiler and
//! the outside checks are stand-ins, so that one obligation can be varied while everything else stands.
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::scope::Place;
use pack_program::forms::*;
use pack_program::{REQUIRED_UNMET, SCAN_HIT, keys, verbs};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Every outside check the list declares, a member as a check of its own.
const OUTSIDE: [&str; 6] = [
    "done",
    "build",
    "verifier",
    "hidden",
    "hidden/unit",
    "hidden/seams",
];

// The pack has no Gate dependency. Build the linked host from this checkout, not a host on PATH.
fn program() -> PathBuf {
    let build = Command::new(env!("CARGO"))
        .args([
            "build",
            "--offline",
            "--locked",
            "-p",
            "host-home",
            "--bin",
            "oneiron",
        ])
        .arg("--message-format=json-render-diagnostics")
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    String::from_utf8(build.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|artifact| artifact["target"]["name"] == "oneiron")
        .and_then(|artifact| Some(artifact["executable"].as_str()?.into()))
        .expect("the home's executable")
}

fn text(cmd: &mut Command) -> String {
    let out = cmd.output().unwrap();
    let why = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{cmd:?}: {why}");
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

fn answer(cmd: &mut Command) -> Value {
    serde_json::from_str(&text(cmd)).unwrap()
}

fn output(mut reply: Value) -> Value {
    assert_eq!(reply["answer"], "done", "{reply}");
    reply["output"].take()
}

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let start = Instant::now();
    loop {
        if let Some(value) = ready() {
            return value;
        }
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "still waiting: {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One row of work: its id, the task and the builder's try it is of, and the branch that try handed in.
struct Work {
    id: String,
    task: Id,
    attempt: Id,
    branch: String,
    head: String,
}

/// A question asked outside, and the last filing on it.
type Asked = (Id, Option<(Id, ReviewDecision)>);

struct Lane {
    program: PathBuf,
    root: PathBuf,
    host: Option<Child>,
    place: Place,
    builder: Id,
    issuer: Id,
    referee: Id,
    reader: Id,
    settings: RefCell<BTreeMap<String, String>>,
    asked: RefCell<BTreeMap<String, Asked>>,
    /// The machine's own names list a landing is given, beside the one the place declares.
    given: RefCell<String>,
    count: Cell<u32>,
}

impl Drop for Lane {
    fn drop(&mut self) {
        if let Some(child) = self.host.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Lane {
    fn make() -> Self {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("matching-proof-{}-{n}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let nobody = Id::of(Purpose::new("test.lane"), &[b"nobody yet"]);
        let mut lane = Self {
            program: program(),
            root: root.canonicalize().unwrap(),
            host: None,
            place: Place::whole_world(Id::of(Purpose::new("test.lane"), &[b"world"])),
            builder: nobody,
            issuer: nobody,
            referee: nobody,
            reader: nobody,
            settings: RefCell::default(),
            asked: RefCell::default(),
            given: RefCell::default(),
            count: Cell::new(0),
        };
        lane.machine();
        lane.repository();
        let make = ["--first-person", "Ann"];
        let (data, key_folder) = (lane.at("data"), lane.at("keys"));
        text(
            lane.oneiron()
                .arg("make")
                .args([data, key_folder])
                .args(make),
        );
        lane.open();
        for pack in ["tasks", "program"] {
            output(answer(lane.oneiron().args(["install", pack])));
        }
        let review = "program.review";
        let builds = [
            "tasks.take",
            "tasks.finish",
            "tasks.get",
            "program.hand_in",
            "program.hand_in_cut",
            review,
        ];
        lane.builder = lane.seat("builder", &builds);
        lane.issuer = lane.seat("issuer", &[review]);
        lane.referee = lane.seat("referee", &[review]);
        lane.reader = lane.seat("reader", &["program.review_read", "program.landing"]);
        lane
    }

    fn at(&self, path: &str) -> PathBuf {
        self.root.join(path)
    }

    fn path(&self, path: &str) -> String {
        self.at(path).to_str().unwrap().to_string()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.at(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn lines(&self, path: &str) -> usize {
        fs::read_to_string(self.at(path)).map_or(0, |text| text.lines().count())
    }

    fn mode(&self, path: &str, mode: u32) {
        fs::set_permissions(self.at(path), Permissions::from_mode(mode)).unwrap();
    }

    fn script(&self, path: &str, body: &str) {
        self.write(
            path,
            &format!("#!/bin/sh\nroot='{}'\n{body}", self.root.display()),
        );
        self.mode(path, 0o755);
    }

    /// The host's machine: its PATH without a gitleaks or a compiler but the stand-ins, the place's own files, and the
    /// installed client.
    fn machine(&self) {
        fs::create_dir(self.at("sys")).unwrap();
        for folder in std::env::split_paths(&std::env::var_os("PATH").unwrap()) {
            for tool in fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = tool.file_name();
                if name != "gitleaks" && name != "cargo" {
                    let _ = symlink(tool.path(), self.at("sys").join(name));
                }
            }
        }
        self.script("bin/cargo", "echo \"$*\" >> \"$root/cargo.log\"\n");
        self.gitleaks();
        // Both walls say what their file in say/ holds: "<name> green", a line to print, or an exit. The scan also
        // does what say/during holds, in the landing's turn and between the client's two judgements.
        self.script(
            "walls/wall",
            r#"wall=$1
tree=$2
range=$3
candidate=$4
[ "$range" = "$(git rev-parse HEAD^)..$(git rev-parse HEAD)" ] || exit 8
[ "$tree" = "$PWD" ] || exit 8
# a declared guard is given none of the builder's pairs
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
"#,
        );
        self.write("say/scan", "scan green\n");
        self.write(
            "say/guard",
            "guard/layout green\nguard/links green\nguard green\n",
        );
        self.write("say/gitleaks", "clean\n");
        self.write("place/names", "# one a line\nsecret-host\n");
        self.write("place/filenames", "# whatever the text\n*.pem\nPRIVATE*\n");
        self.write("place/gitleaks", "the place's own rules\n");
        self.write("place/verifier", "the verifier, revision 1\n");
        self.write("place/hidden/unit", "a hidden test\n");
        self.write("place/hidden/seams", "another hidden test\n");
        let client = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane/day_check.py");
        self.write("kit/day_check.py", &fs::read_to_string(client).unwrap());
        self.mode("kit/day_check.py", 0o444);
        self.mode("kit", 0o755);
    }

    fn gitleaks(&self) {
        self.script(
            "bin/gitleaks",
            r#"for word in "$@"; do
  case ${last:-} in
    --report-path) report=$word ;;
    --config) config=$word ;;
  esac
  last=$word
done
# where a list is declared, it reads the configuration the place names
if [ -n "${LAND_STEPS:-}" ]; then
  [ "$(cat "${config:-/dev/null}")" = "the place's own rules" ] || exit 2
fi
case $(cat "$root/say/gitleaks") in
  clean) echo '[]' > "$report" ;;
  hit)
    echo '[{"File": "README"}]' > "$report"
    exit 3
    ;;
esac
"#,
        );
    }

    fn git(&self, folder: &str) -> Command {
        let mut git = Command::new("git");
        git.arg("-C").arg(self.at(folder));
        git
    }

    /// The builder's repository with a cargo workspace in it, and the shared remote, which counts what is pushed.
    fn repository(&self) {
        text(
            self.git(".")
                .args(["init", "-q", "--bare", "-b", "main", "shared.git"]),
        );
        text(self.git(".").args(["init", "-q", "-b", "main", "repo"]));
        for (key, value) in [
            ("user.name", "lane"),
            ("user.email", "lane@example.invalid"),
        ] {
            text(self.git("repo").args(["config", key, value]));
        }
        self.write("repo/README", "the base\n");
        self.write("repo/Cargo.toml", "[workspace]\nmembers = []\n");
        text(self.git("repo").args(["add", "."]));
        text(self.git("repo").args(["commit", "-q", "-m", "base"]));
        text(
            self.git("repo")
                .args(["push", "-q", &self.path("shared.git"), "main"]),
        );
        text(
            self.git(".")
                .args(["clone", "-q", "shared.git", "elsewhere"]),
        );
        self.script(
            "shared.git/hooks/post-receive",
            "echo push >> \"$root/pushes\"\n",
        );
    }

    fn shared(&self) -> String {
        text(self.git("shared.git").args(["rev-parse", "main"]))
    }

    fn oneiron(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.env("ONEIRON_DOOR", self.at("keys/door"))
            .env_remove("ONEIRON_AS")
            .env_remove("ONEIRON_SESSION");
        cmd
    }

    fn open(&mut self) {
        let seats = self.at("seats");
        let path = std::env::join_paths([self.at("bin"), self.at("sys")]).unwrap();
        let mut host = self.oneiron();
        host.arg("run").args([self.at("data"), self.at("keys")]);
        host.arg("--seats").arg(&seats);
        host.env("PATH", path)
            .env("CARGO", self.at("bin/cargo"))
            .env("LAND_RESUME_SECS", "1")
            .env("GIT_ALLOW_PROTOCOL", "file");
        host.stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = host.spawn().unwrap();
        until("the host's door", || {
            assert!(child.try_wait().unwrap().is_none(), "the host ended");
            UnixStream::connect(&seats).ok()
        });
        self.host = Some(child);
    }

    /// The host stops as its Owner stops it, with a landing in flight, and starts again on the same vault.
    fn restart(&mut self) {
        text(self.oneiron().arg("stop"));
        assert!(self.host.take().unwrap().wait().unwrap().success());
        self.open();
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        output(answer(self.oneiron().args([
            "call",
            verb,
            &args.to_string(),
        ])))
    }

    fn owner_here(&self, verb: &str, args: Value) -> Value {
        let place = json!(self.place).to_string();
        let args = args.to_string();
        output(answer(
            self.oneiron()
                .args(["call", verb, "--place", &place, &args]),
        ))
    }

    fn set(&self, key: &str, text: &str) {
        let value = json!({"Text": text});
        self.owner(
            "setting.set",
            json!({"key":key, "place":"Vault", "value":value}),
        );
        let mut settings = self.settings.borrow_mut();
        settings.insert(key.to_string(), text.trim().to_string());
    }

    fn setting(&self, key: &str) -> String {
        self.settings.borrow().get(key).cloned().unwrap_or_default()
    }

    /// A person of the vault with a key of its own at the seats' door.
    fn seat(&self, label: &str, can: &[&str]) -> Id {
        let invite = json!({
            "kind":"Agent", "label":label, "lasts":86400000, "by_link":false, "asks_account":false
        });
        let invite = self.owner("people.invite", invite);
        let person: Id = serde_json::from_value(invite["person"].clone()).unwrap();
        self.owner("people.accept", json!({"invitation":invite["invitation"]}));
        let mut held = vec![powers::READ.to_string()];
        held.extend(can.iter().map(|power| power.to_string()));
        let grant = json!({
            "holder":{"kind":"Person","id":person}, "role":"member", "powers":held,
            "reach":{"At":self.place}, "kind":"Ordinary", "line_maxima":{}, "widens":null
        });
        self.owner("grant.give", grant);
        let machine = answer(self.oneiron().arg("status"))["machine"].take();
        self.owner(
            "machine.name_agent",
            json!({"agent":person, "machine":machine, "moved_from":null}),
        );
        let mut key = self.oneiron();
        key.args(["key", "new"]).arg(self.at(&person.to_hex()));
        let key = answer(key.args(["--person", &person.to_hex()]));
        let enrol = || {
            let mut cmd = self.oneiron();
            let raw = key["args_raw"].as_str().unwrap();
            answer(cmd.args([
                "call",
                "people.enrol_key",
                "--call",
                label,
                "--args-raw",
                raw,
            ]))
        };
        if enrol()["answer"] == "held" {
            let ask = self.owner("checkin.open_asks", Value::Null)[0].take();
            let by_hand = json!({
                "ask":ask["ask"], "effect":ask["effect"], "reply":"ApproveOnce",
                "proof":"ConfirmByHand"
            });
            self.owner("checkin.answer", by_hand);
            until("the seat's key", || {
                (enrol()["answer"] == "done").then_some(())
            });
        }
        person
    }

    /// What a seat types to call a verb here, as a line of a shell.
    fn typed(&self, who: Id, verb: &str, args: &Value) -> String {
        let (door, key) = (self.path("seats"), self.path(&who.to_hex()));
        let (program, place) = (self.program.display(), json!(self.place));
        format!(
            "ONEIRON_DOOR='{door}' '{program}' --as '{key}' call {verb} --place '{place}' '{args}'\n"
        )
    }

    fn call(&self, who: Id, verb: &str, args: &Value) -> Value {
        output(answer(
            Command::new("sh")
                .arg("-ec")
                .arg(self.typed(who, verb, args)),
        ))
    }

    /// What the shared branch holds has moved since: another lane pushes to it.
    fn elsewhere(&self) -> String {
        let folder = format!("cd '{}'", self.path("elsewhere"));
        let push = [
            &folder,
            "git fetch -q origin",
            "git reset -q --hard origin/main",
            "echo more >> other.txt",
            "git add other.txt",
            "git -c user.name=other -c user.email=other@example.invalid commit -q -m other",
            "git push -q origin HEAD:main",
            "",
        ];
        push.join("\n")
    }

    /// The done command: it leaves a line each time it is run.
    fn done(&self) -> String {
        format!(
            "echo ran >> '{}'; test -f README && echo ready",
            self.path("done.log")
        )
    }

    fn next(&self) -> u32 {
        self.count.set(self.count.get() + 1);
        self.count.get()
    }

    fn create(&self) -> Id {
        let line = format!("row {}", self.next());
        let brief = json!({
            "objective":line, "intent":"", "limits":[], "read_first":[],
            "done_means":[self.done(), "ready"], "ask_when":[]
        });
        let task = json!({
            "line":line, "role":"Task", "brief":brief, "parent":null, "waits_on":[], "due":null,
            "type_ref":null, "assignee":null, "open_to_take":true, "watch":false, "origin":null,
            "written_from":[], "caller_key":null
        });
        serde_json::from_value(self.owner_here("tasks.create", task)["task"].take()).unwrap()
    }

    /// A row taken by the builder: a branch off the shared branch that adds one file, passed at its head, handed in.
    fn work(&self, file: &str, harmless: &str) -> Work {
        let task = self.create();
        let mut taken = self.call(self.builder, "tasks.take", &json!({"task":task}));
        let attempt = serde_json::from_value(taken["attempt"].take()).unwrap();
        self.branch(task.to_hex(), task, attempt, file, harmless)
    }

    fn branch(&self, id: String, task: Id, attempt: Id, file: &str, harmless: &str) -> Work {
        let branch = format!("row/{}", self.next());
        let mut work = Work {
            id,
            task,
            attempt,
            branch,
            head: String::new(),
        };
        text(
            self.git("repo")
                .args(["fetch", "-q", &self.path("shared.git"), "main"]),
        );
        let mut tree = self.git("repo");
        tree.args(["worktree", "add", "-q", "-b", &work.branch]);
        text(tree.arg(self.at(&work.branch)).arg("FETCH_HEAD"));
        self.changes(&mut work, file, harmless);
        work
    }

    fn changes(&self, work: &mut Work, file: &str, harmless: &str) {
        self.write(&format!("{}/{file}", work.branch), harmless);
        text(self.git(&work.branch).args(["add", "."]));
        text(
            self.git(&work.branch)
                .args(["commit", "-q", "-m", "a harmless line"]),
        );
        work.head = text(self.git(&work.branch).args(["rev-parse", "HEAD"]));
        self.stamp(work, "");
        self.run(work, json!([["BUILDER_SAYS", "green"]]));
        self.call(self.builder, verbs::HAND_IN.as_str(), &self.hand_in(work));
    }

    fn run(&self, work: &Work, env: Value) {
        let run = json!({
            "work":work.id, "worktree":self.at(&work.branch), "command":self.done(), "expect":"ready",
            "env":env
        });
        self.owner_here(verbs::RUN.as_str(), run);
        until("the builder's run", || {
            let run = self.owner_here(verbs::READ.as_str(), json!(work.id));
            (run["state"] == "Ended").then(|| assert_eq!(run["passed"], true, "{run}"))
        });
    }

    fn hand_in(&self, work: &Work) -> Value {
        json!({"work":work.id, "repo":self.at("repo"), "branch":work.branch, "head":work.head})
    }

    /// The stamp kept outside for a hand-in: a patch on its squash, or an empty one.
    fn stamp(&self, work: &Work, patch: &str) {
        self.write(&format!("stamps/{}.diff", work.head), patch);
    }

    /// The place's declared list: every public wall, and four outside checks, two of the steps compound.
    fn declare(&self) {
        let step = |name: &str, inputs: &[&str], members: &[&str]| {
            let inputs: Vec<_> = inputs.iter().map(|path| self.at(path)).collect();
            json!({"name":name, "inputs":inputs, "members":members})
        };
        self.steps(json!([
            step("scan", &["walls/wall"], &[]),
            step("guard", &["walls/wall"], &["layout", "links"]),
            step("gitleaks", &["place/gitleaks"], &[]),
            step("names", &["place/names"], &[]),
            step("filenames", &["place/filenames"], &[]),
            step("stamp", &["stamps"], &[]),
            step("done", &[], &[]),
            step("build", &[], &[]),
            step("verifier", &["place/verifier"], &[]),
            step("hidden", &["place/hidden"], &["unit", "seams"]),
        ]));
        for (key, wall) in [(keys::LAND_SCAN, "scan"), (keys::LAND_GUARD, "guard")] {
            self.set(key.as_str(), &self.wall(wall));
        }
    }

    fn steps(&self, steps: Value) {
        let sum = text(Command::new("sha256sum").arg(self.at("kit/day_check.py")));
        let rule = json!({
            "place":self.place,
            "client":{"path":self.at("kit/day_check.py"), "sha256":sum[..64], "door":self.at("seats"),
                "reader":self.at(&self.reader.to_hex())},
            "steps":steps
        });
        self.set(keys::LAND_REQUIRED.as_str(), &json!([rule]).to_string());
    }

    fn wall(&self, name: &str) -> String {
        format!(
            "sh '{}' {name} \"$1\" \"$2\" \"$3\"",
            self.path("walls/wall")
        )
    }
    /// The outside preflight: the client on the shared branch as it stands, asked what the landing will ask it.
    fn day(&self, work: &Work) -> Result<Value, String> {
        text(
            self.git("repo")
                .args(["fetch", "-q", &self.path("shared.git"), "main"]),
        );
        let set = [
            ("policy", keys::LAND_REQUIRED),
            ("scan", keys::LAND_SCAN),
            ("guard", keys::LAND_GUARD),
        ];
        let set = set.map(|(step, key)| (step, json!([key.as_str(), self.setting(key.as_str())])));
        let rules: Value =
            serde_json::from_str(&self.setting(keys::LAND_REQUIRED.as_str())).unwrap();
        let question = json!({
            "work":work.id, "branch":work.branch, "head":work.head, "target":"main", "remote":self.at("shared.git"),
            "place":self.place, "task":work.task, "attempt":work.attempt, "kept":work.attempt,
            "builders":[self.builder], "private":self.given.borrow().clone(),
            "done":[self.done(), "ready"], "env":[["BUILDER_SAYS", "green"]],
            "fence":null, "admitted":null, "build":"build --workspace --all-targets --manifest-path",
            "settings":BTreeMap::from(set), "rule":rules[0],
        });
        self.subjects(&question)
    }

    fn subjects(&self, question: &Value) -> Result<Value, String> {
        self.write("question", &question.to_string());
        let mut client = Command::new("python3");
        client
            .args(["-I", "-B"])
            .arg(self.at("kit/day_check.py"))
            .arg("subjects");
        client.env(
            "PATH",
            std::env::join_paths([self.at("bin"), self.at("sys")]).unwrap(),
        );
        client.arg(self.at("repo/.git")).arg(self.shared());
        let out = client
            .stdin(fs::File::open(self.at("question")).unwrap())
            .output()
            .unwrap();
        let told = String::from_utf8(out.stdout).unwrap();
        assert!(
            out.stderr.is_empty(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        if out.status.success() {
            Ok(serde_json::from_str(&told).unwrap())
        } else {
            Err(told)
        }
    }

    /// The Owner names who judges ahead of a landing, for one policy: the declared list as it reads now.
    fn empower(&self, policy: &Value, referees: &[Id]) {
        let place = self.place;
        let rule =
            |referee| json!({"place":place, "phase":"Ahead", "policy":policy, "referee":referee});
        let rules = referees.iter().map(rule).collect::<Value>().to_string();
        if self.setting(keys::REVIEW_POLICY.as_str()) != rules {
            self.set(keys::REVIEW_POLICY.as_str(), &rules);
        }
    }

    fn review(&self, who: Id, args: &Value) -> Id {
        serde_json::from_value(self.call(who, verbs::REVIEW.as_str(), args)["id"].take()).unwrap()
    }

    fn fresh(&self) -> Id {
        Id::of(Purpose::new("test.lane"), &[&self.next().to_be_bytes()])
    }

    fn ask(&self, subject: &Value) -> Asked {
        let known = self.asked.borrow().get(&subject.to_string()).copied();
        known.unwrap_or_else(|| {
            let request = json!({"Request":{"key":self.fresh(), "subject":subject}});
            let asked = (self.review(self.issuer, &request), None);
            self.asked.borrow_mut().insert(subject.to_string(), asked);
            asked
        })
    }

    fn filing(&self, subject: &Value, decision: ReviewDecision) -> Value {
        let (request, last) = self.ask(subject);
        json!({"File":{
            "key":self.fresh(), "request":request, "issuer":self.issuer, "subject":subject,
            "decision":decision, "supersedes":last.map(|(filed, _)| filed)
        }})
    }

    fn filed(&self, subject: &Value, filing: Id, decision: ReviewDecision) {
        let (request, _) = self.ask(subject);
        let mut asked = self.asked.borrow_mut();
        asked.insert(subject.to_string(), (request, Some((filing, decision))));
    }

    fn judged(&self, subject: &Value, decision: ReviewDecision) {
        if self
            .ask(subject)
            .1
            .is_none_or(|(_, stands)| stands != decision)
        {
            let filing = self.review(self.referee, &self.filing(subject, decision));
            self.filed(subject, filing, decision);
        }
    }

    /// Every outside check judged green for exactly what would land now, but the ones named.
    fn prove(&self, work: &Work, but: &[&str]) -> Value {
        let day = self.day(work).unwrap();
        self.empower(&day["policy"], &[self.referee]);
        let subjects = day["subjects"].as_object().unwrap();
        let checks: BTreeSet<&str> = subjects.keys().map(String::as_str).collect();
        assert_eq!(checks, BTreeSet::from(OUTSIDE));
        for (_, subject) in subjects
            .iter()
            .filter(|(check, _)| !but.contains(&check.as_str()))
        {
            self.judged(subject, ReviewDecision::Approve);
        }
        day
    }

    /// What happens in the landing's turn, between the client's two judgements: the scan does it, and keeps the answer.
    fn during(&self, script: &str) {
        let _ = fs::remove_file(self.at("say/did"));
        self.write("say/during", script);
    }

    fn start(&self, work: &Work) {
        let given = self.given.borrow().clone();
        let onto = json!({
            "work":work.id, "target":"main", "remote":self.at("shared.git"), "private":given
        });
        self.owner_here(verbs::LAND.as_str(), onto);
    }

    fn landing(&self, work: &Work) -> LandingSeen {
        let seen = self.owner_here(verbs::LANDING.as_str(), json!(work.id));
        serde_json::from_value(seen).unwrap()
    }

    fn ended(&self, work: &Work) -> LandingSeen {
        let ended = |seen: &LandingSeen| seen.state != LandState::Landing;
        until("the landing", || Some(self.landing(work)).filter(ended))
    }

    fn land(&self, work: &Work) -> LandingSeen {
        self.start(work);
        self.ended(work)
    }

    /// The landing joins the shared branch: one commit on what stood there, pushed once.
    fn lands(&self, work: &Work, commit: &Value) -> LandingSeen {
        let (base, pushes) = (self.shared(), self.lines("pushes"));
        self.start(work);
        self.landed(work, commit, &base, pushes)
    }

    fn landed(&self, work: &Work, commit: &Value, base: &str, pushes: usize) -> LandingSeen {
        let seen = self.ended(work);
        assert_eq!(seen.state, LandState::Landed, "{seen:?}");
        let range = format!("{base}..main");
        let joined = text(self.git("shared.git").args(["rev-list", &range]));
        assert_eq!(
            (seen.commit.as_deref(), commit.as_str()),
            (Some(joined.as_str()), Some(joined.as_str()))
        );
        assert_eq!(self.lines("pushes"), pushes + 1);
        seen
    }

    /// The landing's record names exactly these steps, each with its cause.
    fn names(&self, work: &Work, steps: &[(&str, &str)]) {
        let seen = self.land(work);
        let why = seen.why.clone().unwrap_or_default();
        let told = why.strip_prefix(&format!("{REQUIRED_UNMET}: "));
        let told = told.and_then(|told| told.strip_suffix("; nothing was pushed"));
        let told: Vec<_> = told
            .unwrap_or_else(|| panic!("{seen:?}"))
            .split("; ")
            .collect();
        assert_eq!(told.len(), steps.len(), "{steps:?}: {why}");
        for (told, (step, cause)) in told.iter().zip(steps) {
            let (named, because) = told.split_once(": ").unwrap();
            assert!(
                named == *step && because.contains(cause),
                "{step}, {cause}: {why}"
            );
        }
        assert_eq!((seen.state, seen.commit), (LandState::HandedIn, None));
    }

    /// The same, and the shared branch stands as it stood.
    fn held(&self, work: &Work, steps: &[(&str, &str)]) {
        let stood = (self.shared(), self.lines("pushes"));
        self.names(work, steps);
        assert_eq!((self.shared(), self.lines("pushes")), stood);
    }

    /// No outside check holds any more, each for the same cause.
    fn all_held(&self, work: &Work, cause: &str) {
        self.held(work, &OUTSIDE.map(|check| (check, cause)));
    }
}

fn new_file(name: &str) -> String {
    format!(
        "diff --git a/{name} b/{name}\nnew file mode 100644\n--- /dev/null\n+++ b/{name}\n@@ -0,0 +1 @@\n+stamped\n"
    )
}

/// 1. An exact green hit lands once: the commit judged outside, its stamp in it, the try it carries finished. Nothing is
/// compiled and the done command is not run again.
fn matching_hit(lane: &Lane) {
    let work = lane.work("one.txt", "a harmless line\n");
    lane.stamp(&work, &new_file("STAMP"));
    let day = lane.prove(&work, &[]);
    // the step its caller leaves for after the push closes the try, as the lane's does
    let finish = lane.typed(lane.builder, "tasks.finish", &json!({
        "task":work.task, "attempt":"@attempt", "result":"landed at @commit", "behind":null, "judged":null
    }));
    let finish = finish
        .replace("@attempt", "'$LAND_ATTEMPT'")
        .replace("@commit", "'$LAND_COMMIT'");
    let left: String = work.id.bytes().map(|byte| format!("{byte:02x}")).collect();
    let answer = lane.path("finished");
    lane.write(
        &format!("repo/.git/oneiron-land/after/{left}"),
        &format!("exec > '{answer}'\n{finish}"),
    );
    let runs = lane.lines("done.log");
    let seen = lane.lands(&work, &day["commit"]);
    assert_eq!(
        (lane.lines("done.log"), lane.at("cargo.log").exists()),
        (runs, false)
    );
    let stamped = text(lane.git("shared.git").args(["show", "main:STAMP"]));
    assert_eq!(stamped, "stamped");
    let record = seen.scan.unwrap();
    for said in [
        "the done command, judged outside",
        "build: judged outside",
        day["candidate"].as_str().unwrap(),
    ] {
        assert!(
            record.contains(said) && !record.contains("not set"),
            "{said}: {record}"
        );
    }
    let moved = output(serde_json::from_slice(&fs::read(answer).unwrap()).unwrap());
    assert_eq!(
        (&moved["state"], &moved["attempt"]),
        (&json!("Done"), &json!(work.attempt))
    );
    // asked again it is answered as it landed, and nothing is pushed a second time
    let pushes = lane.lines("pushes");
    assert_eq!(
        (lane.land(&work).commit, lane.lines("pushes")),
        (seen.commit, pushes)
    );
}

/// 4. One candidate and one list are held fixed, and one obligation after the other is not met: its step is named, no
/// other is, and nothing is pushed. With every one met again it lands, once.
fn each_obligation(lane: &Lane) {
    let work = lane.work("two.txt", "PRIVATE is only a word here\n");
    lane.all_held(&work, "missing: no outside review of it is asked");
    // work that is no task has no try, and no verdict is about it
    let plain = lane.branch(
        "plain-work".into(),
        lane.builder,
        lane.builder,
        "plain.txt",
        "plain\n",
    );
    lane.all_held(&plain, "missing: the hand-in names no task and no try");
    // nor does it leave the list behind by being landed from another place
    let away = json!(Place::whole_world(lane.fresh())).to_string();
    let onto =
        json!({"work":plain.id, "target":"main", "remote":lane.at("shared.git"), "private":""});
    let mut asked = lane.oneiron();
    asked.args(["call", "program.land", "--place", &away, &onto.to_string()]);
    let refused = asked.output().unwrap();
    assert!(!refused.status.success());
    let refused: Value = serde_json::from_slice(&refused.stdout).unwrap();
    assert_eq!(
        refused["data"]["word"], "program.not_handed_in",
        "{refused}"
    );
    let day = lane.prove(&work, &["verifier"]);
    lane.held(&work, &[("verifier", "missing")]);
    let verifier = &day["subjects"]["verifier"];
    lane.ask(verifier);
    lane.held(&work, &[("verifier", "unanswered")]);
    lane.prove(&work, &[]);
    // an outside check: rejected, then cleared by a filing that takes the place of the first
    for check in OUTSIDE {
        lane.judged(&day["subjects"][check], ReviewDecision::Reject);
        lane.held(&work, &[(check, "rejecting")]);
        lane.judged(&day["subjects"][check], ReviewDecision::Approve);
    }
    // the hand-in stands while it waits for evidence
    let cut = lane.call(
        lane.builder,
        verbs::HAND_IN_CUT.as_str(),
        &json!({"work":work.id}),
    );
    assert_eq!(cut["current"]["head"], json!(work.head), "{cut}");

    // a command the place set, or did not: what is judged outside changes with it, and is judged again
    let vary = |steps: &[(&str, &str)], change: &dyn Fn(), back: &dyn Fn()| {
        change();
        if lane.day(&work).is_ok() {
            lane.prove(&work, &[]);
        }
        lane.held(&work, steps);
        back();
    };
    for (key, wall) in [(keys::LAND_SCAN, "scan"), (keys::LAND_GUARD, "guard")] {
        let set = |text: &str| lane.set(key.as_str(), text);
        vary(&[(wall, "not configured")], &|| set(""), &|| {
            set(&lane.wall(wall))
        });
        let silent = [
            ("guard", "unanswered"),
            ("guard/layout", "missing"),
            ("guard/links", "missing"),
        ];
        let silent = if wall == "scan" {
            &[("scan", "unanswered")][..]
        } else {
            &silent[..]
        };
        vary(silent, &|| set(":"), &|| set(&lane.wall(wall)));
    }
    // a file of the place: a list that is not there, is empty or is not read; and a deterministic name wall that meets
    // a harmless text
    for (step, path) in [
        ("names", "place/names"),
        ("filenames", "place/filenames"),
        ("verifier", "place/verifier"),
    ] {
        let kept = fs::read_to_string(lane.at(path)).unwrap();
        let back = || {
            lane.mode(path, 0o644);
            lane.write(path, &kept);
        };
        let gone = || {
            fs::remove_file(lane.at(path)).unwrap();
        };
        let put = || lane.write(path, &kept);
        vary(&[(step, "not configured")], &gone, &put);
        if step != "verifier" {
            vary(
                &[(step, "not configured")],
                &|| lane.write(path, "# no line\n\n"),
                &put,
            );
        }
        lane.mode(path, 0);
        if fs::read(lane.at(path)).is_err() {
            lane.held(&work, &[(step, "not configured")]);
        }
        back();
    }
    lane.given.replace(lane.path("place/none"));
    lane.held(&work, &[("names", "not configured")]);
    lane.given.replace(String::new());
    let names = "place/filenames";
    let kept = fs::read_to_string(lane.at(names)).unwrap();
    let forbid = || lane.write(names, &format!("{kept}two.*\n"));
    vary(
        &[(
            "filenames",
            "rejecting: a forbidden name in the range: two.txt",
        )],
        &forbid,
        &|| lane.write(names, &kept),
    );
    let unstamped = || fs::remove_file(lane.at(&format!("stamps/{}.diff", work.head))).unwrap();
    let back = || lane.stamp(&work, "");
    vary(&[("stamp", "missing")], &unstamped, &back);
    let wrong = "--- a/README\n+++ b/README\n@@ -1 +1 @@\n-not the base\n+stamped\n";
    vary(
        &[("stamp", "rejecting")],
        &|| lane.stamp(&work, wrong),
        &back,
    );

    // what a wall of the turn says
    let says = |wall: &str, said: &str, steps: &[(&str, &str)]| {
        let kept = fs::read_to_string(lane.at(&format!("say/{wall}"))).unwrap();
        vary(steps, &|| lane.write(&format!("say/{wall}"), said), &|| {
            lane.write(&format!("say/{wall}"), &kept)
        });
    };
    let zero = "0".repeat(64);
    says("scan", "print all is well\n", &[("scan", "unanswered")]);
    says(
        "scan",
        &format!("print verdict: scan green {zero}\n"),
        &[("scan", "unanswered")],
    );
    says("scan", "scan red\n", &[("scan", "rejecting")]);
    says(
        "guard",
        "guard green\nguard/layout green\n",
        &[("guard/links", "missing")],
    );
    says(
        "guard",
        "guard green\nguard/layout green\nguard/links red\n",
        &[("guard/links", "rejecting")],
    );
    says("gitleaks", "silent\n", &[("gitleaks", "unanswered")]);
    let away = || fs::remove_file(lane.at("bin/gitleaks")).unwrap();
    vary(&[("gitleaks", "not installed")], &away, &|| lane.gitleaks());

    // a wall that hits says so as it does where nothing is declared
    let refused = |state: LandState, says: &str| {
        let stood = (lane.shared(), lane.lines("pushes"));
        let seen = lane.land(&work);
        let told = format!(
            "{} {}",
            seen.why.clone().unwrap_or_default(),
            seen.hits.join(", ")
        );
        assert!(
            seen.state == state && told.contains(says),
            "{says}: {seen:?}"
        );
        assert_eq!((lane.shared(), lane.lines("pushes")), stood);
    };
    lane.write("say/gitleaks", "hit\n");
    refused(LandState::Stopped, "README (gitleaks)");
    lane.write("say/gitleaks", "clean\n");
    lane.write("say/guard", "print a broken link\nexit 3\n");
    refused(
        LandState::HandedBack,
        "land.guard_red: the guard the Owner set exited 3",
    );
    lane.write(
        "say/guard",
        "guard/layout green\nguard/links green\nguard green\n",
    );
    let kept = fs::read_to_string(lane.at("place/names")).unwrap();
    lane.write("place/names", "only a word\n");
    lane.prove(&work, &[]);
    refused(LandState::Stopped, "two.txt (names: ");
    lane.write("place/names", &kept);

    // the client itself: one that can be written, and one with other bytes
    lane.mode("kit/day_check.py", 0o644);
    lane.held(&work, &[("day_check", "not installed")]);
    let client = fs::read_to_string(lane.at("kit/day_check.py")).unwrap();
    lane.write("kit/day_check.py", &format!("{client}\n"));
    lane.mode("kit/day_check.py", 0o444);
    lane.held(&work, &[("day_check", "not installed")]);
    lane.mode("kit/day_check.py", 0o644);
    lane.write("kit/day_check.py", &client);
    lane.mode("kit/day_check.py", 0o444);

    lane.lands(&work, &day["commit"]);
}

/// 2. A verdict is about one base, one hand-in, one stamp and one policy, and it is read again right before the push: when
/// one of them moves, before the landing or inside its turn, nothing is pushed until it is judged again.
fn moved(lane: &Lane) {
    let mut work = lane.work("three.txt", "a third harmless line\n");
    let day = lane.prove(&work, &[]);
    text(Command::new("sh").arg("-ec").arg(lane.elsewhere()));
    lane.all_held(
        &work,
        "drifted: what was judged outside had another base, tree, commit, range",
    );
    lane.prove(&work, &[]);
    let kept = fs::read_to_string(lane.at("place/names")).unwrap();
    lane.stamp(&work, &new_file("STAMP-3"));
    lane.all_held(
        &work,
        "drifted: what was judged outside had another tree, commit, range, inputs:stamp",
    );
    lane.stamp(&work, "");
    lane.write("place/names", &format!("{kept}another-host\n"));
    lane.all_held(
        &work,
        "drifted: what was judged outside had another inputs:names",
    );
    lane.write("place/names", &kept);
    lane.empower(&day["policy"], &[]);
    lane.all_held(&work, "drifted: its referee is no longer named");
    let declared = lane.setting(keys::LAND_REQUIRED.as_str());
    let revised = declared.replace("place/verifier", "place/hidden/unit");
    lane.set(keys::LAND_REQUIRED.as_str(), &revised);
    lane.all_held(
        &work,
        "drifted: what was judged outside had another policy, inputs:verifier",
    );
    lane.set(keys::LAND_REQUIRED.as_str(), &declared);

    // inside the turn, once the client has judged it green and the walls run
    let day = lane.prove(&work, &[]);
    let (base, pushes) = (lane.shared(), lane.lines("pushes"));
    lane.during(&lane.elsewhere());
    lane.names(
        &work,
        &OUTSIDE.map(|check| (check, "drifted: what was judged outside had another base")),
    );
    let joined =
        text(
            lane.git("shared.git")
                .args(["log", "--format=%s", &format!("{base}..main")]),
        );
    assert_eq!(
        (joined.as_str(), lane.lines("pushes")),
        ("other", pushes + 1)
    );
    assert_ne!(lane.prove(&work, &[])["candidate"], day["candidate"]);
    // a shared branch set back under the base would take a plain push of the same commit
    text(
        Command::new("sh")
            .arg("-ec")
            .arg(lane.elsewhere().repeat(2)),
    );
    lane.prove(&work, &[]);
    let (base, pushes) = (lane.shared(), lane.lines("pushes"));
    let back = format!(
        "git --git-dir='{}' update-ref refs/heads/main",
        lane.path("shared.git")
    );
    lane.during(&format!("{back} {base}^\n"));
    lane.names(
        &work,
        &OUTSIDE.map(|check| (check, "drifted: what was judged outside had another base")),
    );
    assert_eq!(
        lane.shared(),
        text(
            lane.git("shared.git")
                .args(["rev-parse", &format!("{base}^")])
        )
    );
    assert_eq!(lane.lines("pushes"), pushes);
    text(Command::new("sh").arg("-ec").arg(format!("{back} {base}")));

    let revise =
        json!({"key":keys::LAND_REQUIRED.as_str(), "place":"Vault", "value":{"Text":revised}});
    let owner = format!(
        "ONEIRON_DOOR='{}' '{}' call",
        lane.path("keys/door"),
        lane.program.display()
    );
    lane.during(&format!("{owner} setting.set '{revise}'\n"));
    lane.held(&work, &[("policy", "drifted")]);
    lane.set(keys::LAND_REQUIRED.as_str(), &declared);

    let day = lane.prove(&work, &[]);
    let verifier = &day["subjects"]["verifier"];
    let reject = lane.filing(verifier, ReviewDecision::Reject);
    lane.during(&lane.typed(lane.referee, verbs::REVIEW.as_str(), &reject));
    lane.held(&work, &[("verifier", "rejecting")]);
    let said: Value = serde_json::from_slice(&fs::read(lane.at("say/did")).unwrap()).unwrap();
    let filing = serde_json::from_value(output(said)["id"].take()).unwrap();
    lane.filed(verifier, filing, ReviewDecision::Reject);
    lane.judged(verifier, ReviewDecision::Approve);

    // the work is handed in again while its landing runs: what lands is no longer what the row holds
    let stood = (lane.shared(), lane.lines("pushes"));
    let again = lane.typed(lane.builder, verbs::HAND_IN.as_str(), &lane.hand_in(&work));
    lane.during(&again);
    lane.start(&work);
    until("the hand-in in the turn", || {
        lane.at("say/did").exists().then_some(())
    });
    assert_eq!(lane.ended(&work).state, LandState::HandedIn);
    let turn = lane.at("repo/.git/oneiron-land/6d61696e");
    let numbered = |name: &str| name.bytes().all(|byte| byte.is_ascii_digit());
    until("the end of the turn", || {
        let mut held = fs::read_dir(&turn).unwrap().flatten();
        (!held.any(|file| numbered(file.file_name().to_str().unwrap()))).then_some(())
    });
    assert_eq!((lane.shared(), lane.lines("pushes")), stood);

    // another hand-in: no verdict on the last one is about it, and no builder's own is one
    lane.changes(&mut work, "three.txt", "a harmless line in its place\n");
    lane.all_held(
        &work,
        "drifted: what was judged outside had another hand_in, tree, commit, range, stack",
    );
    let day = lane.prove(&work, &["verifier"]);
    let verifier = &day["subjects"]["verifier"];
    let own = lane.filing(verifier, ReviewDecision::Approve);
    let refused = lane.typed(lane.builder, verbs::REVIEW.as_str(), &own);
    assert!(
        !Command::new("sh")
            .arg("-ec")
            .arg(refused)
            .output()
            .unwrap()
            .status
            .success()
    );
    lane.held(&work, &[("verifier", "unanswered")]);
    lane.empower(&day["policy"], &[lane.referee, lane.builder]);
    let filing = lane.review(lane.builder, &own);
    lane.filed(verifier, filing, ReviewDecision::Approve);
    lane.held(
        &work,
        &[(
            "verifier",
            "unanswered: only a builder of the hand-in cleared it",
        )],
    );
    let outside = lane.review(
        lane.referee,
        &lane.filing(verifier, ReviewDecision::Approve),
    );
    lane.filed(verifier, outside, ReviewDecision::Approve);
    lane.lands(&work, &day["commit"]);
}

/// 3. The Owner's scan that hits leaves the record it leaves where nothing is declared, and a landing cut by its host's
/// stop, in its checks or after its push, ends landed once.
fn hit_and_restart(lane: &mut Lane) {
    let work = lane.work("four.txt", "a fourth harmless line\n");
    let day = lane.prove(&work, &[]);
    lane.write("say/scan", "print four.txt:1: what it matched\nexit 3\n");
    let stood = (lane.shared(), lane.lines("pushes"));
    let hit = lane.land(&work);
    assert_eq!(
        (hit.state, &hit.hits),
        (LandState::HandedIn, &vec!["four.txt:1".to_string()])
    );
    assert!(hit.why.as_deref().unwrap().starts_with(SCAN_HIT), "{hit:?}");
    let declared = lane.setting(keys::LAND_REQUIRED.as_str());
    lane.set(keys::LAND_REQUIRED.as_str(), "");
    assert_eq!(lane.land(&work), hit);
    lane.set(keys::LAND_REQUIRED.as_str(), &declared);
    assert_eq!((lane.shared(), lane.lines("pushes")), stood);
    lane.write("say/scan", "scan green\n");

    lane.during(&format!("touch '{}'; exec sleep 300\n", lane.path("held")));
    lane.start(&work);
    until("the landing in its scan", || {
        lane.at("held").exists().then_some(())
    });
    lane.restart();
    let seen = lane.landed(&work, &day["commit"], &stood.0, stood.1);
    assert!(
        seen.scan
            .as_deref()
            .unwrap()
            .contains("sent again after its host's stop"),
        "{seen:?}"
    );

    let work = lane.work("five.txt", "a fifth harmless line\n");
    let day = lane.prove(&work, &[]);
    let first = lane.path("published");
    let after =
        format!("if [ ! -e '{first}' ]; then : > '{first}'; exec sleep 300; fi; echo \"after $1\"");
    lane.set(keys::LAND_AFTER.as_str(), &after);
    let stood = (lane.shared(), lane.lines("pushes"));
    lane.start(&work);
    until("the landing after its push", || {
        lane.at("published").exists().then_some(())
    });
    assert_eq!(
        (lane.landing(&work).state, json!(lane.shared())),
        (LandState::Landing, day["commit"].clone())
    );
    lane.restart();
    let seen = lane.landed(&work, &day["commit"], &stood.0, stood.1);
    assert!(
        seen.scan
            .as_deref()
            .unwrap()
            .contains("nothing was merged or pushed again"),
        "{seen:?}"
    );
    assert_eq!(seen.after, Some(format!("after: after {}", lane.shared())));
    lane.set(keys::LAND_AFTER.as_str(), "");
}

/// 5. Where nothing is declared, a landing asks for no evidence and says what was not set, and compiles as before.
fn nothing_declared(lane: &Lane) {
    for key in [keys::LAND_REQUIRED, keys::LAND_SCAN, keys::LAND_GUARD] {
        lane.set(key.as_str(), "");
    }
    fs::remove_file(lane.at("bin/gitleaks")).unwrap();
    let work = lane.work("PRIVATE.pem", "a harmless line under any name\n");
    let (runs, compiled) = (lane.lines("done.log"), lane.lines("cargo.log"));
    assert_eq!(compiled, 0);
    let (base, pushes) = (lane.shared(), lane.lines("pushes"));
    let seen = lane.land(&work);
    let commit = json!(seen.commit);
    let record = lane.landed(&work, &commit, &base, pushes).scan.unwrap();
    for said in [
        "the done command, passed on the merged tree",
        "scan: not set",
        "guard: not set",
        "no names list given",
        "no gitleaks on this machine",
        "build: cargo build --workspace --all-targets of Cargo.toml, passed",
    ] {
        assert!(
            record.contains(said) && !record.contains("required"),
            "{said}: {record}"
        );
    }
    assert_eq!(
        (lane.lines("done.log"), lane.lines("cargo.log")),
        (runs + 1, 1)
    );
}

#[test]
fn lane_piece() {
    let mut lane = Lane::make();
    lane.declare();
    matching_hit(&lane);
    each_obligation(&lane);
    moved(&lane);
    hit_and_restart(&mut lane);
    nothing_declared(&lane);
}

fn without_gitleaks() -> Lane {
    let lane = Lane::make();
    fs::remove_file(lane.at("bin/gitleaks")).unwrap();
    lane
}

#[test]
fn second_request_rejected_during_scan() {
    let lane = without_gitleaks();
    lane.steps(json!([{"name":"verifier"}]));
    lane.set(keys::LAND_SCAN.as_str(), &lane.wall("scan"));
    let work = lane.work("two-requests", "plain\n");
    let day = lane.day(&work).unwrap();
    lane.empower(&day["policy"], &[lane.referee]);
    let subject = &day["subjects"]["verifier"];
    lane.judged(subject, ReviewDecision::Approve);
    let request = json!({"Request":{"key":lane.fresh(), "subject":subject}});
    let reject = json!({"File":{
        "key":lane.fresh(), "request":"@second", "issuer":lane.issuer, "subject":subject,
        "decision":ReviewDecision::Reject, "supersedes":null
    }});
    let review = verbs::REVIEW;
    let verb = review.as_str();
    let ask = lane.typed(lane.issuer, verb, &request);
    let file = lane
        .typed(lane.referee, verb, &reject)
        .replace("@second", "'\"$second\"'");
    lane.during(&format!(
        "second=$({} | python3 -c 'import json,sys; print(json.load(sys.stdin)[\"output\"][\"id\"])')\n{file}",
        ask.trim()
    ));
    lane.held(&work, &[("verifier", "rejecting")]);
    let filed = fs::read(lane.at("say/did")).unwrap();
    assert!(output(serde_json::from_slice(&filed).unwrap())["id"].is_string());
}

#[test]
fn rule_introduced_before_the_turn() {
    let lane = without_gitleaks();
    let work = lane.work("queued", "plain\n");
    let stood = (lane.shared(), lane.lines("pushes"));
    // Hold the draw lock until after dispatch. No timer decides which policy the turn sees.
    let draw = "repo/.git/oneiron-land/6d61696e/draw";
    lane.write(draw, "");
    let lock = fs::File::open(lane.at(draw)).unwrap();
    lock.lock().unwrap();
    lane.start(&work);
    assert_eq!(lane.landing(&work).state, LandState::Landing);
    lane.steps(json!([{"name":"verifier"}]));
    drop(lock);
    let seen = lane.ended(&work);
    assert_eq!(seen.state, LandState::HandedIn, "{seen:?}");
    assert!(seen.why.unwrap().contains("policy: drifted"));
    assert_eq!((lane.shared(), lane.lines("pushes")), stood);
    lane.held(&work, &[("verifier", "missing")]);
}

fn stopped_by_name(lane: &Lane, work: &Work, hit: &str) {
    let stood = (lane.shared(), lane.lines("pushes"));
    let seen = lane.land(work);
    assert_eq!(seen.state, LandState::Stopped, "{seen:?}");
    assert!(seen.hits.iter().any(|h| h.contains(hit)), "{seen:?}");
    assert_eq!((lane.shared(), lane.lines("pushes")), stood);
}

#[test]
fn private_list_revised_during_scan() {
    let lane = without_gitleaks();
    lane.steps(json!([{"name":"names", "inputs":[lane.at("place/names")]}]));
    let work = lane.work("machine", "new-host\n");
    let private = lane.path("place/private");
    lane.given.replace(private.clone());
    lane.write("place/private", "old-host\n");
    lane.set(keys::LAND_SCAN.as_str(), &lane.wall("scan"));
    lane.during(&format!("echo new-host >> '{private}'\n"));
    let before = lane.day(&work).unwrap();
    lane.held(&work, &[("day_check", "drifted")]);
    assert_ne!(before["candidate"], lane.day(&work).unwrap()["candidate"]);
    stopped_by_name(&lane, &work, "machine (a name or path");
}

#[test]
fn second_names_file_and_root_lockfile() {
    let lane = without_gitleaks();
    lane.write("place/second list", "second-host\n");
    lane.steps(
        json!([{"name":"names", "inputs":[lane.at("place/names"), lane.at("place/second list")]}]),
    );
    let second = lane.work("hosts", "SECOND-host\n");
    stopped_by_name(&lane, &second, "hosts (names:");
    let lock = lane.work("Cargo.lock", "name = \"secret-host\"\n");
    stopped_by_name(&lane, &lock, "Cargo.lock (names:");
}

#[test]
fn changed_execution_inputs_need_new_done_and_build_verdicts() {
    let lane = without_gitleaks();
    lane.steps(json!([{"name":"done"}, {"name":"build"}]));
    let work = lane.work("execution", "plain\n");
    let day = lane.day(&work).unwrap();
    lane.empower(&day["policy"], &[lane.referee]);
    for check in ["done", "build"] {
        lane.judged(&day["subjects"][check], ReviewDecision::Approve);
    }
    let question: Value = serde_json::from_slice(&fs::read(lane.at("question")).unwrap()).unwrap();
    // The newest passing receipt has the same command, expectation and commit, but another build environment.
    lane.run(
        &work,
        json!([["BUILDER_SAYS", "green"], ["RUSTFLAGS", "-Dwarnings"]]),
    );
    let runs = lane.lines("done.log");
    lane.held(
        &work,
        &[
            ("done", "inputs:done, inputs:build"),
            ("build", "inputs:done, inputs:build"),
        ],
    );
    assert_eq!((lane.lines("done.log"), lane.lines("cargo.log")), (runs, 0));
    for (field, value) in [
        ("fence", json!("host.fence.linux_landlock_run")),
        ("admitted", json!("tool:/tools")),
        (
            "build",
            json!("build --release --workspace --all-targets --manifest-path"),
        ),
    ] {
        let mut changed = question.clone();
        changed[field] = value;
        let other = lane.subjects(&changed).unwrap();
        for check in ["done", "build"] {
            assert_ne!(
                other["subjects"][check], day["subjects"][check],
                "{check}: {field}"
            );
        }
    }
}

#[test]
fn gitleaks_changed_or_removed_during_scan() {
    let lane = Lane::make();
    lane.steps(json!([{"name":"gitleaks", "inputs":[lane.at("place/gitleaks")]}]));
    lane.set(keys::LAND_SCAN.as_str(), &lane.wall("scan"));
    let work = lane.work("scanner", "plain\n");
    let tool = lane.path("bin/gitleaks");
    lane.during(&format!("echo '# next version' >> '{tool}'\n"));
    lane.held(&work, &[("day_check", "drifted")]);
    lane.during(&format!("rm '{tool}'\n"));
    lane.held(&work, &[("gitleaks", "not installed")]);
}

#[test]
fn optional_walls_keep_two_arguments_with_filenames_declared() {
    let lane = without_gitleaks();
    lane.steps(json!([{"name":"filenames", "inputs":[lane.at("place/filenames")]}]));
    for key in [keys::LAND_SCAN, keys::LAND_GUARD] {
        lane.set(key.as_str(), r#"test "$#" = 2 && echo two"#);
    }
    let work = lane.work("optional", "plain\n");
    let day = lane.day(&work).unwrap();
    let seen = lane.lands(&work, &day["commit"]);
    let scan = seen.scan.unwrap();
    assert!(
        scan.contains("scan: two") && scan.contains("guard: two"),
        "{scan}"
    );
}
