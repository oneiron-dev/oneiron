//! The kit's bundles: a helper's work folder laid before it runs, whole or not at all, and its verified
//! return brought home to the lead's private place, each file once, then acknowledged once. Only an order
//! that ended well and whose worker signed for this ticket, product and model is a return.
//!
//! The vault, the lead's seat and her files are real. No unit runs here: the home's records of the job
//! (its ticket, order, result and report) are answered by a stand-in, and are read as the pack's own forms.
use core_pack_api::base::fingerprint::file_hash;
use pack_gpu_jobs::forms::{AttemptRow, JobTicket, ReportItem, ResultRecord};
use proofs_host::kit::{Kit, Reply, artifact, cases, hex, line_service, list};
use proofs_host::program::{Home, Seat, program, read, script, text, with, world};
use proofs_host::stage::Stage;
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

/// The program, but for the verbs of the GPU pack: those answer from the records, one report a page.
const DOOR: &str = r#"#!/usr/bin/python3 -I
import json, os, sys
folder, real, argv = 'FOLDER', 'REAL', sys.argv[1:]
verb = argv[argv.index('call') + 1] if 'call' in argv else ''
if not verb.startswith('gpu.'):
    os.execve(real, [real, *argv], {'ONEIRON_DOOR': folder + '/seats'})
args, place = json.load(sys.stdin), json.loads(argv[argv.index('--place') + 1])
held = json.load(open(folder + '/records'))
job = next((job for job in held['jobs'] if args == job['ticket']['ticket'] or isinstance(args, dict)
            and args.get('order', args.get('report')) in (job['item']['order'], job['item']['report'])), None)
if verb == 'gpu.report.page':
    at = args['after'][0] if args['after'] else 0
    out = {'items': [each['item'] for each in held['jobs'][at:at + 1]], 'unread_total': 0,
           'next': [at + 1, '01' + '00' * 32] if at + 1 < len(held['jobs']) else None}
elif verb == 'gpu.order.for_ticket':
    out = {'order': job['item']['order'] if job['attempts'] else None}
elif verb == 'gpu.order.bound':
    out = {'order': {'attempts': job['attempts'], 'state': {'state': 'Done'}}, 'ticket': job['ticket']}
elif verb == 'gpu.result.read':
    out = {'result': job['result']}
elif verb == 'gpu.output.read':
    out = {'bytes': job['bytes'][args['name']][args['from']:][:args['len']]}
elif verb == 'gpu.report.ack':
    assert args['intake'] == held['intake'] and job['item']['state'].keys() == {'Received'}
    job['item']['state'] = {'Acked': args['report']}
    json.dump(held, open(folder + '/records', 'w')); out = args['report']
receipt = {'end': 'Applied', 'verb': verb, 'place': place, 'actor': {'kind': 'Person', 'id': held['lead']}}
print(json.dumps({'answer': 'done', 'receipt': receipt, 'output': out}))
"#;
const RESULT: &str = "The parser reads an empty slice.\n";

/// A job's ticket, what is asked to stage it, and its report's item.
struct Job {
    ticket: Value,
    asked: Value,
    item: Value,
}

struct Desk {
    kit: Kit,
    lead: Seat,
    room: Value,
    private: Value,
    profile: Value,
    jobs: Cell<u8>,
}

fn id(name: &str, number: u8) -> Value {
    json!(format!(
        "01{}",
        hex(&file_hash(format!("{name} {number}").as_bytes()))
    ))
}

/// The same value, which must be a form of the pack's as the door writes it.
fn formed<T: serde::Serialize + serde::de::DeserializeOwned>(value: Value) -> Value {
    assert_eq!(json!(read::<T>(&value)), value);
    value
}

impl Desk {
    fn new() -> Desk {
        let home = Home::with(&["notes", "talk", "artifacts"]);
        let folder = home.machine.folder().display().to_string();
        let real = program().display().to_string();
        let door = DOOR.replace("FOLDER", &folder).replace("REAL", &real);
        let door = script(home.machine.folder(), "door.py", &door);
        let kit = Kit::over(home, "bundles", &door);
        let (lead, private) = (kit.member_seat("lead"), world());
        let room = kit.room(&[&lead]);
        kit.member_at(&lead, &private);
        for folder in ["mirror", "work", "store"] {
            fs::create_dir(kit.file(folder)).unwrap();
        }
        fs::write(kit.file("store/alpha.bin"), "weights").unwrap();
        for (name, mode) in [("store/alpha.bin", 0o400), ("store", 0o500)] {
            fs::set_permissions(kit.file(name), fs::Permissions::from_mode(mode)).unwrap();
        }
        let profile = json!({"source":{"vault":kit.status["vault"], "place":kit.place, "room":room, "lead":lead.id},
            "bundles":kit.file("mirror"), "models":kit.file("store"), "artifacts":private,
            "helpers":{"build":"astra", "ideas":"astra", "review":"astra", "view":"fable"},
            "roots":{"work":{"path":kit.file("work"), "roles":["build"]}}});
        // The home's facts of its own, which no verb gives: the frozen ticket, and the lead's intake.
        let held = kit.file("records");
        fs::write(
            &held,
            json!({"jobs":[], "lead":lead.id, "intake":null}).to_string(),
        )
        .unwrap();
        line_service(&kit.file("facts"), move |asked| {
            let held: Value = serde_json::from_slice(&fs::read(&held).unwrap()).unwrap();
            let ticket = &asked["params"]["args"]["ticket"];
            let jobs = list(&held["jobs"]);
            let result = match jobs.iter().find(|job| job["ticket"]["ticket"] == *ticket) {
                Some(job) => json!({"status":"existing", "ticket":job["ticket"]}),
                None if asked["method"] == "detached_facts" => json!({"status":"none"}),
                None if held["intake"].is_null() => json!({"status":"done", "items":[]}),
                None => {
                    json!({"status":"done", "items":[{"report":jobs[0]["item"]["report"], "intake":held["intake"]}]})
                }
            };
            Some(json!({"jsonrpc":"2.0", "id":1, "result":result}))
        });
        Desk {
            kit,
            lead,
            room,
            private,
            profile,
            jobs: Cell::new(0),
        }
    }

    fn records(&self, change: impl FnOnce(&mut Value)) {
        let held = self.kit.file("records");
        let mut records = serde_json::from_slice(&fs::read(&held).unwrap()).unwrap();
        change(&mut records);
        fs::write(&held, records.to_string()).unwrap();
    }

    /// A job a helper of this role was authorised to do over these inputs, not started yet.
    fn job(&self, role: &str, deliverable: &str, inputs: &[(&str, &str)]) -> Job {
        let number = self.jobs.replace(self.jobs.get() + 1);
        let (mut pins, mut files) = (vec![], json!({}));
        for (name, words) in inputs {
            let name = format!("job-{number}/{name}");
            let file = json!({"file":null, "name":name, "media_type":"text/plain", "bytes":words.as_bytes(), "fork_from":null, "made_from":null});
            let made = self
                .kit
                .by_at(&self.lead, &self.private, "artifacts.upload", file);
            pins.push(json!([name, made["hash"]]));
            files[&name] = json!({"file":made["file"], "version":made["version"]});
        }
        let (lead, place, some) = (&self.lead.id, &self.kit.place, |name| id(name, number));
        let target = json!({"place":place, "lead":lead, "carrier":lead, "room":self.room, "request":lead,
            "task":lead, "dispatch":lead, "attempt":null, "grant":lead});
        let assignment = json!({"task":lead, "place":place, "given":lead, "by":lead, "to":lead,
            "attempt":null, "revision":1, "digest":vec![0; 32], "versions":[]});
        let order = json!({"workload":lead, "request":null, "cutoff_ms":null, "limits":{"machines":[], "devices":[], "caps":[]},
            "wishes":{"machine":null, "warm":[], "role":""}, "class":"Normal", "wait":"Open", "retry_on":[], "rent_from":null,
            "after":null, "output_to":null});
        let rule = format!("plan-v1:{:02x}{}", role.len(), hex(role.as_bytes()));
        let ticket = json!({"ticket":some("ticket"), "target":target, "assignment":assignment, "need":"", "prompt":"",
            "difficulty":"Hard", "deliverable":deliverable, "budget":1, "unit":"second", "deadline":1, "entry":"bin/worker",
            "inputs":pins, "model":"fam/alpha", "revision":some("revision"), "rule":rule, "verdict_file":"VERDICT",
            "recipient":lead, "order":order});
        let item = json!({"at":number, "report":some("report"), "order":some("order"), "handle":some("handle"),
            "state":{"Unread":some("report")}});
        let (ticket, item) = (formed::<JobTicket>(ticket), formed::<ReportItem>(item));
        let brief = format!("job-{number}/brief.md");
        let asked = json!({"brief":brief, "files":files, "roots":[], "models":[]});
        let job = json!({"ticket":ticket, "item":item, "attempts":[], "result":null, "bytes":{}});
        self.records(|records| records["jobs"].as_array_mut().unwrap().push(job));
        Job {
            ticket,
            asked,
            item,
        }
    }

    /// The worker ran: it handed in these words and signed for them; `spoil` may change the record.
    fn worked(&self, job: &Job, words: &str, spoil: impl FnOnce(&mut Value)) {
        let deliverable = text(&job.ticket["deliverable"]);
        let product = format!("{}{}", &deliverable[..1], deliverable[1..].to_lowercase());
        let digest = file_hash(words.as_bytes());
        let marker = json!({"ticket":job.ticket["ticket"], "product":product, "digest":digest, "reported_model":"fam/alpha@rev-1"});
        let (marker, order) = (marker.to_string(), &job.item["order"]);
        let row = |bytes: &str| json!({"hash":file_hash(bytes.as_bytes()), "bytes":bytes.len(), "declared":true, "refused":null});
        let result = json!({"handle":job.item["handle"], "order":order, "target":job.ticket["target"], "state":"Done",
            "verdict":"must-fix: one", "costs":[], "outputs":[[1, deliverable, row(words)], [1, "COMPLETE", row(&marker)]],
            "report":job.item["report"]});
        let attempt = json!({"phase":"Ended", "key":order, "machine":order, "try_number":1, "cutoff_at":null, "started_at":1,
            "end":{"cause":"gpu.exited", "occupied_ms":1, "exit":0, "checkpoint":null}, "unconfirmed_since":null,
            "launch_not_asked":false, "lookup_erred_since":null, "output_owed_since":null});
        let done = json!({"result":formed::<ResultRecord>(result), "attempts":[[1, formed::<AttemptRow>(attempt)]],
            "bytes":{(deliverable):words.as_bytes(), "COMPLETE":marker.as_bytes()}});
        self.records(|records| {
            let mut jobs = records["jobs"].as_array_mut().unwrap().iter_mut();
            let kept = jobs.find(|kept| kept["ticket"] == job.ticket).unwrap();
            *kept = with(kept, done);
            spoil(kept);
        });
    }

    fn run(&self, op: &str, phase: &str, about: Value, input: Value) -> Reply {
        let settings = json!({"helpers":{"fable_kib":1}});
        let frame = self
            .kit
            .frame(&self.lead, &self.room, phase, &about, settings, input);
        let mut command = self.kit.command(&self.lead, op, &self.profile);
        command.env("ONEIRON_DOOR", self.kit.file("facts"));
        self.kit.heard(command, &frame, |_| panic!("no ask"))
    }

    fn stage(&self, job: &Job, change: Value) -> Reply {
        let about = json!({"note":job.ticket["ticket"], "pin":job.ticket["revision"]});
        self.run("stage", "before", about, with(&job.asked, change))
    }

    fn collect(&self, job: &Job) -> Reply {
        let about = json!({"note":job.item["report"], "pin":job.item["handle"]});
        self.run("collect", "after", about, json!({}))
    }

    /// Every file of the lead's private place under one name: its versions, and the newest words.
    fn shelf(&self, under: &Value) -> BTreeMap<String, (usize, String)> {
        let by = |verb, args| self.kit.by_at(&self.lead, &self.private, verb, args);
        let (files, under) = (
            by("artifacts.list", json!({"after":null, "count":1000})),
            format!("{}/", text(under)),
        );
        let mut found = BTreeMap::new();
        for file in list(&files) {
            if let Some(name) = text(&file["name"]).strip_prefix(&under) {
                let artifact = artifact(&file["file"]);
                let versions = list(&by("artifacts.versions", json!({"artifact":artifact}))).len();
                let whole = by(
                    "artifacts.read",
                    json!({"artifact":artifact, "version":null, "from":0, "len":null}),
                );
                let words = String::from_utf8(read(&whole["bytes"])).unwrap();
                assert!(
                    found.insert(name.into(), (versions, words)).is_none(),
                    "two files are named {name}"
                );
            }
        }
        found
    }

    fn told(&self, job: &Job) -> Value {
        serde_json::from_str(&self.shelf(&job.item["report"])["WHERE"].1).unwrap()
    }
}

fn bundle_modes(root: &Path, path: &Path, modes: &mut Vec<String>) {
    let meta = fs::symlink_metadata(path).unwrap();
    let mode = meta.permissions().mode() & 0o7777;
    let relative = path.strip_prefix(root).unwrap();
    modes.push(format!("{mode:o} {}", relative.display()));
    if meta.is_dir() {
        for entry in fs::read_dir(path).unwrap() {
            bundle_modes(root, &entry.unwrap().path(), modes);
        }
    }
}

#[test]
fn kit_piece() {
    let desk = Desk::new();
    let build = desk.job(
        "build",
        "RESULT",
        &[
            ("brief.md", "Read an empty slice."),
            ("cases.bin", "cases"),
            ("data/table.bin", "table"),
        ],
    );
    let bundle = desk.kit.file("mirror/job-0");
    let swapped = with(
        &build.asked["files"],
        json!({"job-0/brief.md":build.asked["files"]["job-0/cases.bin"]}),
    );
    for [change, reason] in cases(
        json!([[{"files":swapped}, "pin-mismatch"], [{"files":{}}, "unapproved-input"],
        [{"roots":["home"]}, "unapproved-root"], [{"models":["../work/lib.rs"]}, "unsafe-name"]]),
    ) {
        desk.stage(&build, change).because("refused", text(&reason));
    }
    assert!(!bundle.exists(), "a refusal lays nothing down");
    let good = json!({"roots":["work"], "models":["alpha.bin"]});
    let staged = desk.stage(&build, good.clone()).because("done", "ok");
    assert_eq!(fs::read(bundle.join("cases.bin")).unwrap(), b"cases");
    assert_eq!(
        fs::read_link(bundle.join("roots/work")).unwrap(),
        desk.kit.file("work")
    );
    assert_eq!(
        fs::read(bundle.join("model-copies/alpha.bin")).unwrap(),
        b"weights"
    );
    // The home runs its worker under another account and gives it neither owner nor group, so the last
    // digit of a mode is all it has: it reads the whole bundle, and writes two folders of it.
    let mut modes = Vec::new();
    bundle_modes(&bundle, &bundle, &mut modes);
    modes.sort();
    assert_eq!(
        modes,
        [
            "1777 CLIMB-HANDOFF",
            "1777 out",
            "444 WHERE.json",
            "444 brief.md",
            "444 cases.bin",
            "444 data/table.bin",
            "444 model-copies/alpha.bin",
            "755 ",
            "755 data",
            "755 model-copies",
            "755 roots",
            "777 models",
            "777 roots/work"
        ]
    );
    assert_eq!(desk.stage(&build, good).refs, staged.refs);
    desk.stage(&build, json!({})).because("refused", "changed");

    // The build's return: its result and what it left in `out`; links and strays stay behind. Each upload
    // lands and its answer is lost: not known, so not claimed, and not done twice.
    fs::write(bundle.join("out/report.txt"), "built\n").unwrap();
    fs::write(bundle.join("stray.txt"), "stray").unwrap();
    symlink("/etc/hostname", bundle.join("out/outside")).unwrap();
    desk.worked(&build, RESULT, |_| ());
    let report = &build.item["report"];
    desk.kit.lose("* call artifacts.upload *");
    for stands in 1..=4 {
        desk.collect(&build).because("unknown", "door-unanswered");
        assert_eq!(
            desk.shelf(report)
                .values()
                .map(|file| file.0)
                .sum::<usize>(),
            stands
        );
    }
    desk.kit.plainly();
    let home = desk.collect(&build).because("waiting", "intake-pending");
    let shelf = desk.shelf(report);
    assert_eq!(
        shelf.keys().collect::<Vec<_>>(),
        ["RESULT", "WHERE", "out/report.txt"]
    );
    assert_eq!((&*shelf["RESULT"].1, shelf["WHERE"].0), (RESULT, 2));
    let told = desk.told(&build);
    assert_eq!(
        (&told["state"], &told["source"]["ticket"]),
        (&json!("returned"), &build.ticket["ticket"])
    );
    for left in [
        json!({"name":"out/outside", "why":"link"}),
        json!({"name":"stray.txt", "why":"stray"}),
    ] {
        assert!(list(&told["omissions"]).contains(&left), "{told}");
    }
    // It is acknowledged once, and only when the home has the lead's intake; nothing is written again.
    desk.records(|records| {
        records["intake"] = id("intake", 0);
        records["jobs"][0]["item"]["state"] = json!({"Received":report});
    });
    desk.kit.lose("* call gpu.report.ack *");
    desk.collect(&build).because("unknown", "door-unanswered");
    desk.kit.plainly();
    let done = desk.collect(&build).because("done", "see-where");
    assert!(done.refs == home.refs && done.of("gpu.report.ack").is_empty());
    assert_eq!(desk.shelf(report), shelf);

    // Ideas and both reviews come home in the shape their lead reads. Of a review only what shows its
    // evidence is for now; the rest goes once into the room's one LATER.
    let ideas = "1. Keep the parse tree\n   First test: parse twice\n   Cost: 20 minutes\n";
    let listed = "## MUST FIX (2)\n- src/parser.rs:42 panics\n- The naming is odd.\n## NICE\n- Rename the helper.\n";
    let lined = "Must-fix: reject it.\nEvidence: parse(&[]) panics\nNice: Rename the helper.\nSkip: Keep the shim.\n";
    let headed = "## MUST FIX\n### 1. Empty slice panics\n\
        src/parser.rs:42 indexes before the length check\n\
        ### MUST FIX 2: The offset wraps\nEvidence: offset 300 reads byte 44\n\
        ## NICE\n- Rename the helper.\n";
    let view = "## Ideas\nFold.\n## Architecture\nOne.\n## Questions\nWho?\n";
    for (role, deliverable, words, name, kept) in [
        ("ideas", "IDEAS", ideas, "IDEAS", ideas),
        (
            "review",
            "REVIEW",
            listed,
            "MUST-FIX",
            "- src/parser.rs:42 panics\n",
        ),
        (
            "review",
            "REVIEW",
            lined,
            "MUST-FIX",
            "- reject it.\n  Evidence: parse(&[]) panics\n",
        ),
        (
            "review",
            "REVIEW",
            headed,
            "MUST-FIX",
            "- Empty slice panics\n  src/parser.rs:42 indexes before the length check\n\
             - The offset wraps\n  Evidence: offset 300 reads byte 44\n",
        ),
        ("view", "REVIEW", view, "REVIEW", view),
    ] {
        let job = desk.job(role, deliverable, &[("brief.md", "Look at it.")]);
        desk.stage(&job, json!({"roots":["work"]}))
            .because("refused", "unapproved-root");
        desk.stage(&job, json!({})).is("done");
        desk.worked(&job, words, |_| ());
        desk.collect(&job).because("waiting", "intake-pending");
        assert_eq!(desk.shelf(&job.item["report"])[name].1, kept);
        assert!(role != "ideas" || desk.told(&job)["ideas"][0]["first_test"] == "parse twice");
    }
    let later = &desk.shelf(&desk.room)["LATER"];
    assert_eq!(
        later,
        &(
            2,
            "- NICE: Rename the helper.\n- SKIP: Keep the shim.\n".into()
        )
    );
    // `none` is said by the verdict and the findings together, and by neither of them alone.
    for [words, verdict, told] in cases(json!([
        [
            "Fix it.\n## NICE\n- Rename the helper.\n",
            "must-fix: one",
            "unread: no finding is classed must-fix, and the verdict does not rule one out\n"
        ],
        [
            "## MUST FIX\n- The naming is odd.\n",
            "no must-fix",
            "unproved: no must-fix of this review shows evidence, and WHERE lists each one\n"
        ],
        [
            "MUST FIX: none\nNICE: Rename the helper.\n",
            "no must-fix",
            "none\n"
        ]
    ])) {
        let job = desk.job("review", "REVIEW", &[("brief.md", "Look at it.")]);
        desk.worked(&job, text(&words), |kept| {
            kept["result"]["verdict"] = verdict
        });
        desk.collect(&job).because("waiting", "intake-pending");
        assert_eq!(desk.shelf(&job.item["report"])["MUST-FIX"].1, text(&told));
    }
    let large = desk.job("view", "REVIEW", &[("brief.md", &"x".repeat(1_100))]);
    desk.stage(&large, json!({}))
        .because("refused", "over-limit");
    let stranger = desk.job("unlisted", "REVIEW", &[("brief.md", "Look at it.")]);
    desk.stage(&stranger, json!({}))
        .because("refused", "unapproved-helper");

    // An end that is no return keeps its reason beside the report; its worker has run, so no bundle is laid
    // for it any more.
    for [pointer, value, reason] in cases(json!([
        ["/result/state", "Cancelled", "cancelled"],
        ["/attempts/0/1/end/exit", 3, "exit-mismatch"],
        [
            "/attempts/0/1/end/cause",
            "gpu.output_mismatch",
            "output-mismatch"
        ],
        ["/result/outputs/1/1", "OTHER", "marker-missing"],
        ["/result/outputs/0/2/hash", [1], "digest-mismatch"],
        ["/ticket/model", "fam/beta", "model-mismatch"]
    ])) {
        let job = desk.job("build", "RESULT", &[("brief.md", "Do it.")]);
        desk.worked(&job, RESULT, |kept| {
            *kept.pointer_mut(text(&pointer)).unwrap() = value
        });
        desk.collect(&job).because("refused", text(&reason));
        assert_eq!(
            desk.shelf(&job.item["report"]).keys().collect::<Vec<_>>(),
            ["WHERE"]
        );
        assert_eq!(desk.told(&job)["reason"], reason);
        desk.stage(&job, json!({}))
            .because("refused", "already-started");
    }
}

/// No line of a review is lost. It stands under the first class met on the way up from it through ever
/// shallower headings: its words are in a finding of that class, or it is counted as one under no class.
#[test]
fn every_line_of_a_review_keeps_its_class() {
    let mut stage = Stage::of("kit");
    let mut findings = |words: &str| -> (Vec<(String, String)>, usize) {
        read(&stage.ask("bundles", "findings", json!([words])).unwrap())
    };
    for title in [
        "## MUST FIX\n### 1. Panics",
        "### MUST FIX 1: Panics",
        "### MUST-FIX #1 - Panics",
        "## Must fix 1. Panics",
        "**MUST FIX 1:** Panics",
    ] {
        let found = vec![("MUST FIX".into(), "Panics\nat b.rs:7".into())];
        assert_eq!(
            findings(&format!("{title}\nat b.rs:7\n")),
            (found, 0),
            "{title}"
        );
    }
    assert_eq!(
        findings("Nice 2-step parser.\nSkip 12:30 runs.\n"),
        (vec![], 2)
    );
    // What is deeper than a finding's own heading is part of it, and a comment in its code is no heading.
    let fenced = findings("## MUST FIX\n### 1. a\n#### Fix\n```sh\n# b\n```\nc\n");
    assert_eq!(
        fenced,
        (
            vec![("MUST FIX".into(), "a\nFix\n```sh\n# b\n```\nc".into())],
            0
        )
    );

    let lines = [
        "## MUST FIX",
        "### MUST FIX 1: w",
        "## NICE",
        "Nit: w",
        "# w",
        "### 1. w",
        "#### w",
        "- w",
        "w",
    ];
    let class = |line: &str| match line {
        "## MUST FIX" | "### MUST FIX 1: w" => Some("MUST FIX"),
        "## NICE" => Some("NICE"),
        "Nit: w" => Some("NIT"),
        _ => None,
    };
    // A line that is no heading stands below every heading there is.
    let level = |line: &str| match line.matches('#').count() {
        0 => 7,
        level => level,
    };
    for number in 0..lines.len().pow(4) {
        let shape = [0, 1, 2, 3].map(|at| lines[number / lines.len().pow(at) % lines.len()]);
        let under = |at: usize| {
            let mut depth = level(shape[at]);
            for line in shape[..at].iter().rev() {
                if level(line) < depth || depth == 7 {
                    if class(line).is_some() {
                        return class(line);
                    }
                    depth = level(line);
                }
            }
            None
        };
        let words: Vec<_> = (0..4)
            .map(|at| shape[at].replace('w', &format!("w{at}")))
            .collect();
        let words = words.join("\n");
        let (found, loose) = findings(&words);
        let mut unclassed = 0;
        for at in 0..4 {
            let kept = class(shape[at]).or_else(|| under(at));
            unclassed += usize::from(kept.is_none() && level(shape[at]) == 7);
            let holds = found
                .iter()
                .filter(|(_, words)| words.contains(&format!("w{at}")));
            let holds: Vec<_> = holds.map(|(class, _)| class.as_str()).collect();
            let kept: Vec<_> = kept
                .filter(|_| shape[at].contains('w'))
                .into_iter()
                .collect();
            assert_eq!(holds, kept, "{words}");
        }
        assert_eq!(loose, unclassed, "{words}");
    }
}
