//! Pinned disk shards, whole checkpoint retention, retry and the checkpoint timing benchmark.
#[path = "training_lab/mod.rs"]
mod training_lab;
use training_lab::{Lab, ROWS, Run, SETTINGS, destination};
#[path = "training_lab/counting.rs"]
mod counting_lab;
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::BlobHash;
use counting_lab::{CHECKPOINT, CHECKPOINT_BYTES, COUNTER, counted};
use host_node::outside::local_scope::training::kept_at;

use pack_model_training::forms::{
    Destination, DiskData, DiskStart, FilePin, OnDisk, PinnedPlan, PinnedVersion, RunOutcome,
    RunState, SkillStart, StartPlan,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use pack_skills::forms::Saved;
use proofs_host::program::read;
use proofs_host::seats::key_of;
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The stand-in that counts, as the skill's one program file, and the skill's text.
const PROGRAM: &str = "count.py";
const COUNT_SHARDS: &str = r#"settings, result, checkpoint = sys.argv[1:4]
shards = sys.argv[4:]
with open(settings) as f:
    told = json.load(f)
said = ["folder " + " ".join(sorted(os.listdir(".")))]
seed = 0
for name in shards:
    with open(name, "rb") as f:
        data = f.read()
    seed = (seed * 1000003 + len(data) + sum(data)) % (1 << 61)
    try:
        with open(name, "ab") as f:
            f.write(b"!")
        said.append("wrote " + name)
    except OSError:
        said.append("read only " + name)
suffix = " " + told.get("tag", "")
count, state, span = count_from(seed, told, checkpoint, said, suffix)
with open(result + ".tmp", "wb") as f:
    f.write(("count %d %d seed %d\n" % (count, state, seed)).encode())
os.replace(result + ".tmp", result)
said.append("span %.3f ms" % (span / 1e6))
print("\n".join(said))
"#;
const SKILL: &str = "---
name: count-on-disk
description: Counts over files on the machine's disk, writes a checkpoint every so many counts, and goes on from the one it is shown.
---
# Count on disk

`count.py <settings> <result> <checkpoint> <file>...` reads its files, counts up to `to`, and writes the checkpoint
every `every` counts, `size` bytes, beside its name first and then renamed onto it. Shown a checkpoint, it goes on from
it.
";

/// The run's own files, as the command names them.
const RESULT: &str = "count.safetensors";
/// The training part on the machine's disk: two files, and one beside them that no plan names.
const SHARDS: [(&str, u8); 2] = [("shard-a.bin", 7), ("shard-b.bin", 11)];
const SHARD_BYTES: usize = 64 << 10;
const OTHER: &str = "other.bin";

/// The lead's rows, one a line.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";

/// A run of 30,000 counts with a checkpoint of 64 KiB every 10,000: three whole ones.
fn counting() -> Value {
    json!({"to": 30_000, "every": 10_000, "size": 64 << 10})
}

/// The same, whose program waits for each of its checkpoints to appear in `state/train-kept/by-hash/`
/// (without hard-linking the unit's checkpoint inode) before it goes on.
fn counting_kept(state: &Path) -> Value {
    let mut settings = counting();
    let targets: serde_json::Map<String, Value> = [10_000, 20_000, 30_000]
        .into_iter()
        .map(|count| {
            let path = kept_at(state, &BlobHash::of(&checkpoint(count)));
            (count.to_string(), json!(path.to_str().unwrap()))
        })
        .collect();
    settings["wait_kept"] = Value::Object(targets);
    settings
}

#[test]
fn a_run_is_shown_its_pinned_files_read_only_and_no_other() {
    apart(
        "a_run_is_shown_its_pinned_files_read_only_and_no_other",
        || {
            let lab = Lab::open();
            let run = lab.started("shown", lab.on_disk(Vec::new()), &counting(), false);
            let stage = lab.c.scope().mirror.join(run.stage()).join("run");
            for (name, _) in SHARDS {
                let linked = stage.join(name);
                let (on_disk, staged) = (inode(&lab.c.file("corpus").join(name)), inode(&linked));
                assert_eq!(
                    staged, on_disk,
                    "{name} is linked into the stage, not copied"
                );
            }
            assert!(
                !stage.join(OTHER).exists(),
                "a file no plan names is not there"
            );
            let (order, attempts) = lab.ran(&run);
            let launch = lab.c.unit.launches().pop().unwrap().request;
            let shards = SHARDS.map(|(name, fill)| {
                let path = run.stage().join("run").join(name);
                (path, ContentHash(BlobHash::of(&shard(fill)).0))
            });
            for shown in &shards {
                assert!(launch.inputs.contains(shown), "{shown:?} is shown");
            }
            let other = |(path, _): &(PathBuf, ContentHash)| path.ends_with(OTHER);
            assert!(!launch.inputs.iter().any(other));
            let said = lab.said(attempts[0]);
            let folder =
                format!("folder SKILL.md {PROGRAM} {ROWS} {SETTINGS} shard-a.bin shard-b.bin");
            assert_eq!(said.lines().next(), Some(folder.as_str()), "{said}");
            for (name, _) in SHARDS {
                assert!(said.contains(&format!("read only {name}\n")), "{said}");
            }
            assert_eq!(lab.result(&run, &order), finished(30_000));
            for (name, fill) in SHARDS {
                assert_eq!(
                    fs::read(lab.c.file("corpus").join(name)).unwrap(),
                    shard(fill),
                    "{name} is as it was"
                );
            }
        },
    );
}

#[test]
fn a_pinned_file_with_another_hash_stops_the_start_and_names_the_file() {
    apart(
        "a_pinned_file_with_another_hash_stops_the_start_and_names_the_file",
        || {
            let lab = Lab::open();
            let c = &lab.c;
            let run = lab.started("changed", lab.on_disk(Vec::new()), &counting(), false);
            let changed = lab.c.file("corpus").join("shard-b.bin");
            fs::set_permissions(&changed, fs::Permissions::from_mode(0o644)).unwrap();
            fs::write(&changed, shard(12)).unwrap();
            let staged = lab.stage(&run, &[]);
            assert_eq!(staged.status.code(), Some(1));
            let told = String::from_utf8(staged.stderr).unwrap();
            assert!(
                told.contains("train.data_changed") && told.contains("`shard-b.bin`"),
                "{told}"
            );
            let before = (c.unit.launches().len(), c.line());
            c.order_of(&c.team, &run.ticket);
            let why = lab.ended(&run);
            assert_eq!(why, Err("gpu.invalid_binding".to_string()));
            assert_eq!((c.unit.launches().len(), c.line()), before, "nothing ran");
        },
    );
}

#[test]
fn a_run_whose_data_must_be_fetched_asks_first_and_places_nothing_before_the_yes() {
    apart(
        "a_run_whose_data_must_be_fetched_asks_first_and_places_nothing_before_the_yes",
        || {
            let lab = Lab::open();
            let (c, lead) = (&lab.c, &lab.c.team.lead);
            // Opening a network is the Owner's to give: the lead holds the power, and its every use asks him.
            c.grant_of(lead, "gpu.order.place_open", json!({}));
            let cut = lab.cut(json!("None"));
            let plan = lab.count_plan(&counting(), Destination::Here);
            let mut on_disk = lab.on_disk(Vec::new());
            let data = on_disk.data.as_mut().expect("files on the disk");
            data.folder = "/srv/corpus/not-here-yet".into();
            data.fetch = Some("https://data.example/corpus".into());
            let start = DiskStart {
                run: cut.run,
                skill: lab.skill.skill,
                program: None,
                plan,
                on_disk,
            };
            let call =
                json!({"verb": "train.start", "place": c.place, "args": start, "call": "fetches"});
            let asked = c.tell_as(lead, call.clone());
            assert_eq!(asked["result"]["answer"], "held", "{asked}");
            let key = key_of(&json!(cut.run));
            assert!(
                c.by(lead, "gpu.order.by_key", key).is_null(),
                "nothing is placed"
            );
            let seen = lab.read_run(cut.run);
            let ordered = seen.row.receipt.and_then(|receipt| receipt.launch.order);
            assert_eq!(ordered, None, "no order before the yes");
            assert!(c.unit.launches().is_empty());
            c.confirm_the_open_ask();
            let done = c.until("the yes", || {
                let answer = c.tell_as(lead, call.clone());
                (answer["result"]["answer"] == "done").then_some(answer)
            });
            let started: RunOutcome = read(&done["result"]["output"]);
            let RunState::Ordered { order } = started.state else {
                panic!("the run is ordered after the yes: {started:?}")
            };
            let placed = c.read(&json!(order));
            assert_eq!(placed["row"]["network"], "train.fetch", "{placed}");
            c.passes(3);
            assert!(
                c.unit.launches().is_empty(),
                "no unit of this machine opens a network"
            );
        },
    );
}

#[test]
fn whole_checkpoints_are_kept_by_hash_while_the_run_goes() {
    apart(
        "whole_checkpoints_are_kept_by_hash_while_the_run_goes",
        || {
            let lab = Lab::open();
            let run = lab.started(
                "kept",
                lab.on_disk(vec![CHECKPOINT.into()]),
                &counting_kept(&lab.c.scope().state),
                false,
            );
            let (order, attempts) = lab.ran(&run);
            let said = lab.said(attempts[0]);
            for count in [10_000, 20_000, 30_000] {
                assert!(
                    said.lines().any(|line| line == format!("kept {count}")),
                    "{said}"
                );
                let whole = checkpoint(count);
                let at = kept_at(&lab.c.scope().state, &BlobHash::of(&whole));
                assert_eq!(fs::read(at).unwrap(), whole, "kept by its hash");
            }
            assert_eq!(lab.result(&run, &order), finished(30_000));
        },
    );
}

#[test]
fn a_stopped_run_goes_on_from_its_last_whole_checkpoint_and_ends_with_the_bytes_of_the_unstopped_run()
 {
    apart(
        "a_stopped_run_goes_on_from_its_last_whole_checkpoint_and_ends_with_the_bytes_of_the_unstopped_run",
        || {
            let lab = Lab::open();
            let unstopped = lab.started("unstopped", lab.on_disk(Vec::new()), &counting(), false);
            let (order, _) = lab.ran(&unstopped);
            let whole = lab.result(&unstopped, &order);
            let (run, order, attempts) = lab.stopped();
            assert_eq!(attempts.len(), 2, "one order, two attempts");
            assert!(lab.said(attempts[0]).contains("halted at 20000\n"));
            let second = lab.said(attempts[1]);
            let folder = format!(
                "folder SKILL.md {PROGRAM} {ROWS} {SETTINGS} shard-a.bin shard-b.bin {CHECKPOINT}"
            );
            assert_eq!(second.lines().next(), Some(folder.as_str()), "{second}");
            assert!(second.contains("shown 10000\n"), "{second}");
            assert_eq!(lab.result(&run, &order), whole);

            assert!(!second.contains(".tmp"));
            let half = checkpoint(20_000)[..CHECKPOINT_BYTES / 2].to_vec();
            let state = lab.c.scope().state;
            let at = kept_at(&state, &BlobHash::of(&half));
            assert!(!at.exists(), "never kept");
            let by_hash = at.parent().unwrap().to_path_buf();
            let mut kept: Vec<String> = fs::read_dir(&by_hash)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| !name.starts_with('.'))
                .collect();
            kept.sort();
            let mut whole: Vec<String> = [10_000, 20_000, 30_000]
                .map(|count| BlobHash::of(&checkpoint(count)).to_hex())
                .to_vec();
            whole.sort();
            assert_eq!(kept, whole, "the whole ones, and no other");

            let seen = lab.read_run(run.cut.run);
            let told = seen.row.receipt.unwrap().take.evidence.unwrap();
            let exited = Name::new("gpu.exited");
            let hash = |count| Some(BlobHash::of(&checkpoint(count)));
            let ends: Vec<_> = told
                .attempts
                .iter()
                .map(|attempt| {
                    let end = attempt.end.clone().expect("it ended");
                    (attempt.n, end.cause, end.exit, end.checkpoint)
                })
                .collect();
            assert_eq!(
                ends,
                [
                    (1, exited.clone(), Some(3), hash(10_000)),
                    (2, exited, Some(0), hash(30_000)),
                ]
            );
            let (first, second) = (&told.attempts[0], &told.attempts[1]);
            let ended = first.started_at.0 + first.end.as_ref().unwrap().occupied_ms;
            assert!(
                ended <= second.started_at.0,
                "the second began after the first ended"
            );
            assert_eq!(told.succeeded, Some(2));
        },
    );
}

#[test]
fn a_decision_runs_pinned_plan_keeps_its_bytes() {
    apart("a_decision_runs_pinned_plan_keeps_its_bytes", || {
        let lab = Lab::open();
        let (c, lead) = (&lab.c, &lab.c.team.lead);
        let files = [
            ("scripts/train.py", DECISION_PROGRAM),
            ("examples/rows.jsonl", LINES),
        ]
        .map(|(path, text)| json!({"path": path, "bytes": text.as_bytes()}));
        let save =
            json!({"file": DECISION_SKILL, "files": files, "protected": false, "shipped_by": null});
        let decision: Saved = read(&c.owner("skills.save", save));

        let cut = lab.cut(json!("None"));
        let made = c.ticket(&c.team, "decision", 8_000, |_, _| ());
        let output = "model.safetensors";
        let argv = ["scripts/train.py", ROWS, SETTINGS, output];
        let mut plan = lab.plan(
            &argv,
            b"{\"rate\":0.5}\n".to_vec(),
            destination(&made),
            "decision/paired@1",
            output,
        );
        plan.evaluation.settings = b"more than twice the noise".to_vec();
        let start = SkillStart {
            run: cut.run,
            skill: decision.skill,
            program: None,
            plan,
        };
        let started: RunOutcome = read(&c.by(lead, "train.start", json!(start)));
        assert!(
            matches!(started.state, RunState::Ticketed { .. }),
            "{started:?}"
        );
        let seen = lab.read_run(cut.run);
        let mut pinned: PinnedPlan = seen.row.receipt.unwrap().launch.plan.unwrap();
        let id = |fill: u8| {
            let mut stored = vec![1_u8];
            stored.extend([fill; 32]);
            Id::from_stored(&stored).unwrap()
        };
        pinned.skill = PinnedVersion {
            version: id(0x51),
            hash: "a".repeat(64),
        };
        pinned.program = PinnedVersion {
            version: id(0x52),
            hash: "b".repeat(64),
        };
        pinned.entry.hash = BlobHash([0x11; 32]);
        pinned.plan.placement = vec![id(0x33).to_hex()];
        pinned.plan.destination = Destination::Ticket {
            ticket: id(0x54),
            request: id(0x55),
        };
        let head = hex::decode_vec(HEAD_PLAN).unwrap();
        assert_eq!(
            hex::encode(&postcard::to_allocvec(&pinned).unwrap()),
            HEAD_PLAN
        );
        assert_eq!(postcard::from_bytes::<PinnedPlan>(&head).unwrap(), pinned);
    });
}

// Frozen wire bytes at rebuild 8487193269d1 with local identifiers and hashes normalized above.
const HEAD_PLAN: &str = concat!(
    "2101515151515151515151515151515151515151515151515151515151515151515140616161616161616161",
    "6161616161616161616161616161616161616161616161616161616161616161616161616161616161616161",
    "6161616161616161616161210152525252525252525252525252525252525252525252525252525252525252",
    "5240626262626262626262626262626262626262626262626262626262626262626262626262626262626262",
    "6262626262626262626262626262626262626262626210736372697074732f747261696e2e7079fb21201111",
    "1111111111111111111111111111111111111111111111111111111111110707707974686f6e33022d49022d",
    "4210736372697074732f747261696e2e70790a726f77732e6a736f6e6c0d73657474696e67732e6a736f6e11",
    "6d6f64656c2e7361666574656e736f72730d7b2272617465223a302e357d0a0001010a726f77732e6a736f6e",
    "6c0d73657474696e67732e6a736f6e0001800140000000014230313333333333333333333333333333333333",
    "3333333333333333333333333333333333333333333333333333333333333333333333333333333333333333",
    "3333330121015454545454545454545454545454545454545454545454545454545454545454210155555555",
    "55555555555555555555555555555555555555555555555555555555116465636973696f6e2f706169726564",
    "4031196d6f7265207468616e20747769636520746865206e6f697365010770726f62652d3120222222222222",
    "22222222222222222222222222222222222222222222222222220100116d6f64656c2e7361666574656e736f",
    "7273",
);

// The done command judges the 1% bar. Collect medians for warm ABBA pairs, or the
// three measured spans of a single TRAIN_KEEP_LEG arm; retain the output labels.
#[test]
fn keeping_checkpoints_costs_the_timed_span_at_most_one_per_cent() {
    apart(
        "keeping_checkpoints_costs_the_timed_span_at_most_one_per_cent",
        || {
            let leg = match std::env::var(LEG).as_deref() {
                Err(std::env::VarError::NotPresent) => None,
                Ok("without") => Some(false),
                Ok("with") => Some(true),
                other => panic!("{LEG} is without or with, not {other:?}"),
            };
            let lab = Lab::open();
            let (mut with, mut without) = (Vec::new(), Vec::new());
            let turns = if leg.is_some() { 1 + LEG_SPANS } else { 11 };
            for turn in 0..turns {
                let keeps = leg.unwrap_or(matches!(turn % 4, 2 | 3));
                let names = if keeps {
                    vec![CHECKPOINT.to_string()]
                } else {
                    Vec::new()
                };
                let tag = format!("turn-{turn}");
                let settings =
                    json!({"to": 6_000_000, "every": 750_000, "size": 2 << 20, "tag": tag});
                let run = lab.started(&tag, lab.on_disk(names), &settings, false);
                let (_, attempts) = lab.ran(&run);
                let said = lab.said(attempts[0]);
                let span = said
                    .lines()
                    .find_map(|line| line.strip_prefix("span ")?.strip_suffix(" ms"));
                let span: f64 = span.expect("the program times its loop").parse().unwrap();
                match (turn, keeps) {
                    (0, _) => {}
                    (_, true) => with.push(span),
                    (_, false) => without.push(span),
                }
            }
            if let Some(keeps) = leg {
                let (arm, spans) = if keeps {
                    ("with", with)
                } else {
                    ("without", without)
                };
                let k = spans.len();
                let least = spans.iter().copied().fold(f64::INFINITY, f64::min);
                let most = spans.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                let x = median(spans);
                println!("leg {arm} median {x:.3} ms");
                println!("leg {arm} spans {least:.3}..{most:.3} ms of {k}");
                return;
            }
            assert_eq!((with.len(), without.len()), (5, 5));
            let (x, y) = (median(without), median(with));
            println!("without keeping median {x:.3} ms");
            println!("with keeping    median {y:.3} ms");
        },
    );
}

// The benchmark output needs to reach the parent process.
fn apart(name: &str, body: impl FnOnce()) {
    if std::env::var_os(APART).is_some() {
        return body();
    }
    let program = std::env::current_exe().expect("this test program");
    let ran = std::process::Command::new(program)
        .args([name, "--exact", "--nocapture", "--test-threads=1"])
        .env(APART, name)
        .output()
        .expect("this test program runs");
    let (out, err) = (
        String::from_utf8_lossy(&ran.stdout),
        String::from_utf8_lossy(&ran.stderr),
    );

    assert!(
        out.contains(&format!("test {name} ... ")),
        "test not selected: {name}: {out}"
    );
    for line in out.lines() {
        let bar = [
            "without keeping median",
            "with keeping    median",
            "leg without median",
            "leg with median",
            "leg without spans",
            "leg with spans",
        ];
        if let Some(at) = bar.iter().find_map(|words| line.find(words)) {
            println!("{}", &line[at..]);
        }
    }
    let err: Vec<&str> = err
        .lines()
        .filter(|line| !line.starts_with("door."))
        .collect();
    assert!(
        ran.status.success() && out.contains("test result: ok. 1 passed; 0 failed; 0 ignored;"),
        "{name} failed in its own process:\n{out}\n{}",
        err.join("\n")
    );
}

const APART: &str = "TRAIN_DATA_BY_PIN_APART";

/// Names the one arm that a leg of the done command's rounds runs: `without` or `with`.
const LEG: &str = "TRAIN_KEEP_LEG";

/// The timed spans of a leg, after its run that warms the machine: the same count for either arm.
const LEG_SPANS: usize = 3;

fn median(mut spans: Vec<f64>) -> f64 {
    spans.sort_by(f64::total_cmp);
    spans[spans.len() / 2]
}

impl Lab {
    fn open() -> Self {
        let program = [COUNTER, COUNT_SHARDS].concat();
        let lab = Self::load(SKILL, &[(PROGRAM, &program)], LINES, "");
        lab.c.unit.runs_entries_alongside();
        let data = lab.c.file("corpus");
        fs::create_dir_all(&data).unwrap();
        for (name, fill) in SHARDS.into_iter().chain([(OTHER, 13)]) {
            fs::write(data.join(name), shard(fill)).unwrap();
            fs::set_permissions(data.join(name), fs::Permissions::from_mode(0o444)).unwrap();
        }

        lab
    }

    fn on_disk(&self, checkpoints: Vec<String>) -> OnDisk {
        let files = SHARDS.map(|(name, fill)| pin(name, &shard(fill))).to_vec();
        let folder = self.c.file("corpus").to_str().unwrap().to_string();
        OnDisk {
            data: Some(DiskData {
                folder,
                files,
                fetch: None,
            }),
            checkpoints,
        }
    }

    fn count_plan(&self, settings: &Value, target: Destination) -> StartPlan {
        let args = [PROGRAM, SETTINGS, RESULT, CHECKPOINT];
        let mut plan = self.plan(
            &args,
            settings.to_string().into_bytes(),
            target,
            "count/exact@1",
            RESULT,
        );
        plan.argv.extend(SHARDS.map(|(name, _)| name.to_owned()));
        plan
    }
    fn started(&self, label: &str, on_disk: OnDisk, settings: &Value, retries: bool) -> Run {
        let cut = self.cut(json!("None"));
        let c = &self.c;
        let made = c.ticket(&c.team, label, 60_000, |_, order| {
            if retries {
                order["retry_on"] = json!(["gpu.exited"]);
            }
        });

        let plan = self.count_plan(settings, destination(&made));
        let run = self.start(cut, made, plan, json!({"on_disk":on_disk}));
        let files = run.inputs.data.iter().flat_map(|data| &data.files).count();
        assert_eq!(files, SHARDS.len());
        run
    }

    fn stopped(&self) -> (Run, Value, Vec<Id>) {
        let tries =
            json!({"Map": {"retry_on": {"Map": {"count": {"Int": 1}, "first_ms": {"Int": 0}}}}});
        self.c.set("gpu.retry", tries);
        let mut settings = counting_kept(&self.c.scope().state);
        settings["halt_after"] = json!(1);
        let on_disk = self.on_disk(vec![CHECKPOINT.into()]);
        let run = self.started("stopped", on_disk, &settings, true);
        let (order, attempts) = self.ran(&run);
        (run, order, attempts)
    }
}

fn pin(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

/// A file of the training part: its bytes count up from `fill`.
fn shard(fill: u8) -> Vec<u8> {
    (0..SHARD_BYTES)
        .map(|at| fill.wrapping_add(at as u8))
        .collect()
}

/// The inode a path names.
fn inode(path: &Path) -> (u64, u64) {
    let meta = fs::metadata(path).unwrap();
    (meta.dev(), meta.ino())
}

/// What the program folds its files into, and what it holds after `count` counts: as `count.py` reckons them.
fn seed() -> u64 {
    let mut seed: u128 = 0;
    for (_, fill) in SHARDS {
        let bytes = shard(fill);
        let sum: u128 = bytes.iter().map(|b| u128::from(*b)).sum();
        seed = (seed * 1_000_003 + bytes.len() as u128 + sum) % (1 << 61);
    }
    seed as u64
}

fn checkpoint(count: u64) -> Vec<u8> {
    let mut body = format!("count {count} {} \n", counted(seed(), count)).into_bytes();
    body.resize(CHECKPOINT_BYTES, 0);
    body
}

/// The result of a run that counted to `count`.
fn finished(count: u64) -> Vec<u8> {
    let seed = seed();
    let state = counted(seed, count);
    format!("count {count} {state} seed {seed}\n").into_bytes()
}
