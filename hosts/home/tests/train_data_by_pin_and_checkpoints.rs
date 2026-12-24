//! A training run whose training part is files on the machine's own disk, and whose program writes checkpoints that the
//! machine keeps while it runs. It is set up as `train_fenced_job` is: an agent lead starts the run at a ticket of its
//! own and lays out what it pinned with `oneiron train-stage`, its carrier places the order, and the unit's stand-in runs
//! the staged program on this machine's own CPU, beside the test, as a machine does. The program is a stand-in that
//! counts: it reads its pinned files, counts up, writes a checkpoint every so many counts (beside its name, then renamed
//! onto it), and goes on from one it is shown.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use host_home::linked::linked;
use host_node::outside::local_scope::training::kept_at;
use pack_model_training::forms::{
    Base, Destination, DiskData, DiskStart, FileKind, FilePin, InputsSeen, Layout, OnDisk,
    PinnedPlan, PinnedVersion, Prepared, ProbeCase, ProbePlan, RunOutcome, RunSeen, RunState,
    SkillStart, StartPlan, gpu,
};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use pack_skills::forms::Saved;
use proofs_host::program::{read, said, with};
use proofs_host::seats::{Company, key_of};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The stand-in that counts, as the skill's one program file, and the skill's text.
const PROGRAM: &str = "count.py";
const COUNTER: &str = r#"import json, os, sys, time

settings, result, checkpoint = sys.argv[1:4]
shards = sys.argv[4:]
with open(settings) as f:
    told = json.load(f)
to, every, size, tag = told["to"], told["every"], told["size"], told.get("tag", "")
halt, wait_kept = told.get("halt_after"), told.get("wait_kept", False)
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
count, state = 0, seed
if os.path.exists(checkpoint):
    with open(checkpoint, "rb") as f:
        words = f.read(64).split(b"\n")[0].split(b" ")
    count, state = int(words[1]), int(words[2])
    said.append("shown %d" % count)
shown, written = count > 0, 0
start = time.perf_counter_ns()
while count < to:
    count += 1
    state = (state * 6364136223846793005 + count) % 18446744073709551616
    if count % every == 0:
        body = ("count %d %d %s\n" % (count, state, tag)).encode()
        body += bytes(size - len(body))
        beside = checkpoint + ".tmp"
        if halt is not None and not shown and written == halt:
            with open(beside, "wb") as f:
                f.write(body[: size // 2])
            said.append("halted at %d" % count)
            print("\n".join(said))
            sys.exit(3)
        with open(beside, "wb") as f:
            f.write(body)
        os.replace(beside, checkpoint)
        written += 1
        if wait_kept:
            target = wait_kept[str(count)]
            waited = 0
            while not os.path.exists(target) and waited < 3000:
                time.sleep(0.01)
                waited += 1
            kept = os.path.exists(target) and os.stat(checkpoint).st_nlink == 1
            said.append(("kept %d" if kept else "not kept %d") % count)
span = time.perf_counter_ns() - start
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
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "count.safetensors";
const CHECKPOINT: &str = "state.ckpt";
/// The training part on the machine's disk: two files, and one beside them that no plan names.
const SHARDS: [(&str, u8); 2] = [("shard-a.bin", 7), ("shard-b.bin", 11)];
const SHARD_BYTES: usize = 64 << 10;
const OTHER: &str = "other.bin";

/// The lead's rows, one a line.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";

/// What the lead may do beside its own work: prepare, start and take its runs.
const TRAINS: &str = "memory.put_record skills.get train.prepare train.start train.pin_dispatch \
    train.inputs train.take train.read";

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
            let path = kept_at(state, &BlobHash::of(&checkpoint(count, "")));
            (count.to_string(), json!(path.to_str().unwrap()))
        })
        .collect();
    settings["wait_kept"] = Value::Object(targets);
    settings
}

/// MUST PROVE: the unit is shown the files the plan pinned on the machine's disk, read only, under the names the plan
/// gives them, linked and never copied, and no other file of their folder.
#[test]
fn a_run_is_shown_its_pinned_files_read_only_and_no_other() {
    apart(
        "a_run_is_shown_its_pinned_files_read_only_and_no_other",
        || {
            let lab = Lab::open();
            let run = lab.started("shown", Some(lab.on_disk(Vec::new())), &counting(), false);
            for (name, _) in SHARDS {
                let linked = lab.c.scope().mirror.join(&run.stage).join("run").join(name);
                let (on_disk, staged) = (inode(&lab.data.join(name)), inode(&linked));
                assert_eq!(
                    staged, on_disk,
                    "{name} is linked into the stage, not copied"
                );
            }
            let stage = lab.c.scope().mirror.join(&run.stage).join("run");
            assert!(
                !stage.join(OTHER).exists(),
                "a file no plan names is not there"
            );
            let (order, attempts) = lab.ran(&run);
            let launch = lab.c.unit.launches().pop().unwrap().request;
            let shards = SHARDS.map(|(name, fill)| {
                let path = run.stage.join("run").join(name);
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
                    fs::read(lab.data.join(name)).unwrap(),
                    shard(fill),
                    "{name} is as it was"
                );
            }
        },
    );
}

/// MUST PROVE: a file on the disk whose bytes are not the pinned ones stops the start: `train-stage` names it with the
/// word, the machine's scope refuses the launch, and nothing runs and nothing is spent.
#[test]
fn a_pinned_file_with_another_hash_stops_the_start_and_names_the_file() {
    apart(
        "a_pinned_file_with_another_hash_stops_the_start_and_names_the_file",
        || {
            let lab = Lab::open();
            let c = &lab.c;
            let run = lab.started("changed", Some(lab.on_disk(Vec::new())), &counting(), false);
            let changed = lab.data.join("shard-b.bin");
            fs::set_permissions(&changed, fs::Permissions::from_mode(0o644)).unwrap();
            fs::write(&changed, shard(12)).unwrap();
            let staged = lab.stages(&run);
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

/// MUST PROVE: a run whose files must first be fetched from a public place opens a network: its order is placed by
/// `gpu.order.place_open`, which asks the Owner first, and before his yes no order stands and nothing runs.
#[test]
fn a_run_whose_data_must_be_fetched_asks_first_and_places_nothing_before_the_yes() {
    apart(
        "a_run_whose_data_must_be_fetched_asks_first_and_places_nothing_before_the_yes",
        || {
            let lab = Lab::open();
            let (c, lead) = (&lab.c, &lab.c.team.lead);
            // Opening a network is the Owner's to give: the lead holds the power, and its every use asks him.
            c.grant_of(lead, "gpu.order.place_open", json!({}));
            let cut = lab.cut();
            let shards = SHARDS.map(|(name, _)| name);
            let plan = plan(&counting(), Destination::Here, c.scope().machine, &shards);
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
            let seen: RunSeen = read(&c.by(lead, "train.read", json!({"run": cut.run})));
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

/// MUST PROVE: while the run goes, each whole checkpoint its program writes under the name the plan gives is kept by its
/// hash on the machine: the program waits for each to be kept before it goes on.
#[test]
fn whole_checkpoints_are_kept_by_hash_while_the_run_goes() {
    apart(
        "whole_checkpoints_are_kept_by_hash_while_the_run_goes",
        || {
            let lab = Lab::open();
            let run = lab.started(
                "kept",
                Some(lab.on_disk(vec![CHECKPOINT.into()])),
                &counting_kept(&lab.c.scope().state),
                false,
            );
            let (order, attempts) = lab.ran(&run);
            let said = lab.said(attempts[0]);
            for count in [10_000, 20_000, 30_000] {
                assert!(said.contains(&format!("kept {count}\n")), "{said}");
                let whole = checkpoint(count, "");
                let at = kept_at(&lab.c.scope().state, &BlobHash::of(&whole));
                assert_eq!(fs::read(at).unwrap(), whole, "kept by its hash");
            }
            assert_eq!(lab.result(&run, &order), finished(30_000));
        },
    );
}

/// MUST PROVE: a run stopped in the middle (its program ends with 3, an end its order lists in `retry_on`) is started
/// again as a new attempt of the same order, which is shown the last whole checkpoint under its name and ends with the
/// bytes of a run that was never stopped.
#[test]
fn a_stopped_run_goes_on_from_its_last_whole_checkpoint_and_ends_with_the_bytes_of_the_unstopped_run()
 {
    apart(
        "a_stopped_run_goes_on_from_its_last_whole_checkpoint_and_ends_with_the_bytes_of_the_unstopped_run",
        || {
            let lab = Lab::open();
            let unstopped = lab.started(
                "unstopped",
                Some(lab.on_disk(Vec::new())),
                &counting(),
                false,
            );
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
        },
    );
}

/// MUST PROVE: the checkpoint a stopped program left half written beside its name is never kept and never shown: the
/// machine keeps the whole ones alone, and the next attempt is shown the last whole one.
#[test]
fn a_half_written_checkpoint_is_never_shown_and_never_kept() {
    apart(
        "a_half_written_checkpoint_is_never_shown_and_never_kept",
        || {
            let lab = Lab::open();
            let (_, _, attempts) = lab.stopped();
            assert!(
                lab.said(attempts[0]).contains("halted at 20000\n"),
                "the program left half a checkpoint"
            );
            let half = checkpoint(20_000, "")[..32 << 10].to_vec();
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
                .map(|count| BlobHash::of(&checkpoint(count, "")).to_hex())
                .to_vec();
            whole.sort();
            assert_eq!(kept, whole, "the whole ones, and no other");
            let second = lab.said(attempts[1]);
            assert!(
                !second.contains(".tmp") && second.contains("shown 10000\n"),
                "{second}"
            );
        },
    );
}

/// MUST PROVE: `train.read` shows every attempt of the run's order: when it began and ended, why it ended, and the
/// latest whole checkpoint it left, which is the one the next attempt was shown.
#[test]
fn train_read_shows_every_attempt_and_its_checkpoints() {
    apart("train_read_shows_every_attempt_and_its_checkpoints", || {
        let lab = Lab::open();
        let (run, _, attempts) = lab.stopped();
        let seen: RunSeen = read(
            &lab.c
                .by(&lab.c.team.lead, "train.read", json!({"run": run.id})),
        );
        let told = seen.row.receipt.unwrap().take.evidence.unwrap();
        let exited = Name::new("gpu.exited");
        let hash = |count| Some(BlobHash::of(&checkpoint(count, "")));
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
        // What the second was shown is what the first left: its program said so.
        assert!(lab.said(attempts[1]).contains("shown 10000\n"));
    });
}

/// MUST PROVE: a decision run's pinned plan has the bytes it had before a plan could name files on the disk: these,
/// written down from the head, once what is this home's own (the versions, the hashes of the program, the ticket and
/// the machine) stands as below.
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
        let cut = lab.cut();
        let made = c.ticket(&c.team, "decision", 8_000, |_, _| ());
        let destination = Destination::Ticket {
            ticket: read(&made["ticket"]),
            request: read(&made["target"]["request"]),
        };
        let command = [
            "python3",
            "-I",
            "-B",
            "scripts/train.py",
            "rows.jsonl",
            "settings.json",
            "model.safetensors",
        ];
        let plan = StartPlan {
            argv: command.map(String::from).to_vec(),
            settings: b"{\"rate\":0.5}\n".to_vec(),
            base: Base::Scratch,
            layout: Layout {
                nodes: 1,
                processes: 1,
                rows: "rows.jsonl".into(),
                settings: "settings.json".into(),
                base: None,
            },
            placement: vec![c.scope().machine.to_hex()],
            destination,
            evaluation: ProbePlan {
                harness: "decision/paired@1".into(),
                settings: b"more than twice the noise".to_vec(),
                cases: vec![ProbeCase {
                    id: "probe-1".into(),
                    input: BlobHash([0x22; 32]),
                }],
            },
            writes: vec![(FileKind::Weights, "model.safetensors".into())],
            ..lab_plan_resources()
        };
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
        let seen: RunSeen = read(&c.by(lead, "train.read", json!({"run": cut.run})));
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

/// The bytes of a decision run's pinned plan at the head (`rebuild` 8487193269d1), the parts this home makes for itself
/// set as the test sets them: the skill and the program at versions of 0x51 and 0x52 with the hashes "a" and "b" 64 times,
/// the entry `scripts/train.py` of 4,347 bytes with the hash of 0x11, the machine of 0x33, the ticket of 0x54 and its
/// request of 0x55.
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

/// A plan's resources, as the tests here ask them.
fn lab_plan_resources() -> StartPlan {
    StartPlan {
        argv: Vec::new(),
        settings: Vec::new(),
        base: Base::Scratch,
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: String::new(),
            settings: String::new(),
            base: None,
        },
        resources: gpu::Request {
            threads: 1,
            memory_mib: 128,
            disk_mib: 64,
            devices: Vec::new(),
            tools: Vec::new(),
            whole_machine: false,
        },
        placement: Vec::new(),
        destination: Destination::Here,
        evaluation: ProbePlan {
            harness: String::new(),
            settings: Vec::new(),
            cases: Vec::new(),
        },
        writes: Vec::new(),
    }
}

/// MUST PROVE (Design's bar, said before the run): keeping checkpoints costs the program's own timed span at most one
/// per cent. The span is the program's own loop of 6,000,000 counts, timed by its own clock in nanoseconds: some second
/// on this machine, so one per cent of it is some ten milliseconds, far above that clock's grain. In it the program
/// writes a checkpoint of 2 MiB every 750,000 counts, eight of them, each beside its name and renamed onto it, and does
/// not wait for the machine to keep them. Five runs keep their checkpoints and five do not, in the turns ABBA ABBA AB so
/// that a drift of the machine falls on both alike, after one run that warms the machine and counts for neither. It
/// prints the two medians and asserts nothing about the bar.
///
/// With `TRAIN_KEEP_LEG` set to `without` or `with`, it is one leg of the done command's rounds (Design, 24 Dec 19:01):
/// it runs that arm alone, one run that warms the machine and then three timed spans (the same count for either arm),
/// some 19 s a leg in all, and prints the one line `leg without median <x> ms` or `leg with median <x> ms`, which the
/// done command reads, and beside it the line `leg <arm> spans <least>..<most> ms of <k>` of its timed spans (Design,
/// 24 Dec 21:40). Each span is the program's own loop between its own two stamps, in either arm alike: the test's wait
/// for the run's end is outside it. It asserts nothing about the bar either: the done command judges the bar by its
/// rounds.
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
                let run = lab.started(&tag, Some(lab.on_disk(names)), &settings, false);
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

/// Runs the body of the test `name` in a process of its own: this test program, asked for that test alone. What the
/// home's door says on its standard error while the body runs is then that process's, and the line this program prints
/// of the test stands alone. The lines of the speed bar it printed are printed here too, and a body that failed fails
/// the test with what its process said.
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
        ran.status.success(),
        "{name} failed in its own process:\n{out}\n{}",
        err.join("\n")
    );
}

/// Set in the process that runs a test's body.
const APART: &str = "TRAIN_DATA_BY_PIN_APART";

/// Names the one arm that a leg of the done command's rounds runs: `without` or `with`.
const LEG: &str = "TRAIN_KEEP_LEG";

/// The timed spans of a leg, after its run that warms the machine: the same count for either arm.
const LEG_SPANS: usize = 3;

fn median(mut spans: Vec<f64>) -> f64 {
    spans.sort_by(f64::total_cmp);
    spans[spans.len() / 2]
}

/// The company whose lead trains here, the counting skill as the Owner saved it, the lead's rows, and the folder of the
/// machine's disk with the training part, outside the scope's mirror.
struct Lab {
    c: Company,
    skill: Saved,
    rows: Vec<Value>,
    data: PathBuf,
}

/// A run of the lead's that waits for its ticket, its files laid out for the unit.
struct Run {
    id: Id,
    ticket: Value,
    /// The folder `train-stage` laid them out in, as the mirror names it.
    stage: PathBuf,
}

impl Lab {
    fn open() -> Lab {
        let c = Company::open(linked);
        c.ample();
        c.install("skills");
        c.install("train");
        c.grant_of(&c.team.lead, TRAINS, json!({}));
        c.unit.runs_entries_alongside();
        fs::write(c.file("scope.json"), json!(c.scope()).to_string()).unwrap();
        let files = [json!({"path": PROGRAM, "bytes": COUNTER.as_bytes()})];
        let save = json!({"file": SKILL, "files": files, "protected": false, "shipped_by": null});
        let skill = read(&c.owner("skills.save", save));
        let put = |line: &str| {
            let record = PutRecordInput {
                kind: Name::new("memory.record"),
                text: line.into(),
                fields: Default::default(),
                source: Source::Generated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: Vec::new(),
                occurred: None,
            };
            c.by(&c.team.lead, PUT_RECORD.as_str(), json!(record))
        };
        let rows = LINES.lines().map(put).collect();
        let data = c.file("corpus");
        fs::create_dir_all(&data).unwrap();
        for (name, fill) in SHARDS.into_iter().chain([(OTHER, 13)]) {
            fs::write(data.join(name), shard(fill)).unwrap();
            fs::set_permissions(data.join(name), fs::Permissions::from_mode(0o444)).unwrap();
        }
        Lab {
            c,
            skill,
            rows,
            data,
        }
    }

    /// The training part on this machine's disk, and these checkpoints.
    fn on_disk(&self, checkpoints: Vec<String>) -> OnDisk {
        let files = SHARDS.map(|(name, fill)| pin(name, &shard(fill))).to_vec();
        let folder = self.data.to_str().unwrap().to_string();
        OnDisk {
            data: Some(DiskData {
                folder,
                files,
                fetch: None,
            }),
            checkpoints,
        }
    }

    /// The lead cuts its rows, in their order and with none held out.
    fn cut(&self) -> Prepared {
        let cut = json!({
            "seat": {"Role": {"role": "chat"}},
            "rows": self.rows,
            "held_out_permille": 0,
            "order": "Input",
            "holdout": "None",
        });
        read(&self.c.by(&self.c.team.lead, "train.prepare", cut))
    }

    /// The lead starts a run of the counting program at a ticket made for it (whose order tries an exit again, when
    /// `retries`), and lays out its files.
    fn started(
        &self,
        label: &str,
        on_disk: Option<OnDisk>,
        settings: &Value,
        retries: bool,
    ) -> Run {
        let (c, lead) = (&self.c, &self.c.team.lead);
        let cut = self.cut();
        let made = c.ticket(&c.team, label, 60_000, |_, order| {
            if retries {
                order["retry_on"] = json!(["gpu.exited"]);
            }
        });
        let destination = Destination::Ticket {
            ticket: read(&made["ticket"]),
            request: read(&made["target"]["request"]),
        };
        let shards = on_disk.as_ref().map_or(0, |_| SHARDS.len());
        let plan = plan(
            settings,
            destination,
            c.scope().machine,
            &SHARDS.map(|(name, _)| name)[..shards],
        );
        let (run, skill) = (cut.run, self.skill.skill);
        let start = match on_disk {
            Some(on_disk) => json!(DiskStart {
                run,
                skill,
                program: None,
                plan: plan.clone(),
                on_disk
            }),
            None => json!(SkillStart {
                run,
                skill,
                program: None,
                plan: plan.clone()
            }),
        };
        let started: RunOutcome = read(&c.by(lead, "train.start", start));
        let RunState::Ticketed { workload, .. } = started.state else {
            panic!("the run waits for its ticket: {started:?}")
        };
        let (rows, settings) = (cut.training.hash, BlobHash::of(&plan.settings));
        let named = json!({
            "entry": PROGRAM,
            "inputs": [[ROWS, rows.0], [SETTINGS, settings.0]],
            "model": "scratch",
            "revision": self.skill.hash,
            "rule": plan.evaluation.harness,
            "verdict_file": RESULT,
            "deliverable": RESULT,
        });
        let mut ticket = with(&made, named);
        ticket["order"]["workload"] = json!(workload);
        let whole = json!({"run": cut.run, "input": null, "range": {"from": 0, "len": 0}});
        let seen: InputsSeen = read(&c.by(lead, "train.inputs", whole));
        let on_the_disk = seen.data.iter().flat_map(|data| &data.files).count();
        assert_eq!(
            on_the_disk, shards,
            "the files on the disk are not in the manifest"
        );
        let run = Run {
            id: cut.run,
            ticket,
            stage: Path::new("train").join(seen.spec.to_hex()),
        };
        let stage = c.scope().mirror.join(&run.stage);
        assert_eq!(said(self.stages(&run)), format!("{}\n", stage.display()));
        run
    }

    /// `oneiron train-stage` of the lead's, for this run.
    fn stages(&self, run: &Run) -> std::process::Output {
        let scope = self.c.file("scope.json").display().to_string();
        let words = ["train-stage", &run.id.to_hex(), "--local-scope", &scope];
        self.c.run_as(&self.c.team.lead, words)
    }

    /// The lead authorizes the run's ticket and its carrier places the order; the lead takes the run once it is over:
    /// the order, and the key of each of its attempts.
    fn ran(&self, run: &Run) -> (Value, Vec<Id>) {
        let order = self.c.order_of(&self.c.team, &run.ticket);
        assert_eq!(self.ended(run), Ok(()), "the run is kept");
        let attempts = self.c.read(&order)["attempts"].as_array().unwrap().clone();
        let keys = attempts
            .iter()
            .map(|attempt| read(&attempt[1]["key"]))
            .collect();
        (order, keys)
    }

    /// Takes the run until it is over: kept, or given up and why.
    fn ended(&self, run: &Run) -> Result<(), String> {
        let named = json!({"run": run.id});
        self.c.until("the end of the run", || {
            let taken: RunOutcome =
                read(&self.c.by(&self.c.team.lead, "train.take", named.clone()));
            match taken.state {
                RunState::KeptUnproved => Some(Ok(())),
                RunState::GivenUp { why } => Some(Err(why.as_str().to_string())),
                _ => None,
            }
        })
    }

    /// A run with checkpoints whose first attempt stops after its first whole one, leaving the next one half written,
    /// at a ticket whose order tries an exit once more, at once: the run, its order and its attempts.
    fn stopped(&self) -> (Run, Value, Vec<Id>) {
        let tries =
            json!({"Map": {"retry_on": {"Map": {"count": {"Int": 1}, "first_ms": {"Int": 0}}}}});
        self.c.set("gpu.retry", tries);
        let mut settings = counting_kept(&self.c.scope().state);
        settings["halt_after"] = json!(1);
        let on_disk = self.on_disk(vec![CHECKPOINT.into()]);
        let run = self.started("stopped", Some(on_disk), &settings, true);
        let (order, attempts) = self.ran(&run);
        (run, order, attempts)
    }

    /// What the attempt's program printed.
    fn said(&self, attempt: Id) -> String {
        String::from_utf8(self.c.unit.ran(attempt).expect("the entry ran").stdout).unwrap()
    }

    /// The run's one file, read where gpu-jobs kept it.
    fn result(&self, run: &Run, order: &Value) -> Vec<u8> {
        let lead = &self.c.team.lead;
        let seen: RunSeen = read(&self.c.by(lead, "train.read", json!({"run": run.id})));
        let n = seen
            .row
            .receipt
            .unwrap()
            .take
            .evidence
            .unwrap()
            .succeeded
            .unwrap();
        let file = &seen.files[0];
        let whole = json!({"order": order, "n": n, "name": RESULT, "from": 0, "len": file.bytes});
        read(&self.c.by(lead, "gpu.output.read", whole)["bytes"])
    }
}

/// The counting program over these files, at this ticket, on this machine.
fn plan(settings: &Value, destination: Destination, machine: Id, shards: &[&str]) -> StartPlan {
    let command = ["python3", "-I", "-B", PROGRAM, SETTINGS, RESULT, CHECKPOINT];
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash([0x22; 32]),
    };
    StartPlan {
        argv: command
            .iter()
            .chain(shards)
            .map(|word| word.to_string())
            .collect(),
        settings: settings.to_string().into_bytes(),
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: ROWS.into(),
            settings: SETTINGS.into(),
            base: None,
        },
        placement: vec![machine.to_hex()],
        destination,
        evaluation: ProbePlan {
            harness: "count/exact@1".into(),
            settings: Vec::new(),
            cases: vec![probe],
        },
        writes: vec![(FileKind::Weights, RESULT.into())],
        ..lab_plan_resources()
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
fn counted(count: u64) -> (u64, u64) {
    let mut seed: u128 = 0;
    for (_, fill) in SHARDS {
        let bytes = shard(fill);
        let sum: u128 = bytes.iter().map(|b| u128::from(*b)).sum();
        seed = (seed * 1_000_003 + bytes.len() as u128 + sum) % (1 << 61);
    }
    let seed = seed as u64;
    let state = (1..=count).fold(seed, |state, at| {
        state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(at)
    });
    (seed, state)
}

/// The checkpoint the program writes after `count` counts.
fn checkpoint(count: u64, tag: &str) -> Vec<u8> {
    let mut body = format!("count {count} {} {tag}\n", counted(count).1).into_bytes();
    body.resize(64 << 10, 0);
    body
}

/// The result of a run that counted to `count`.
fn finished(count: u64) -> Vec<u8> {
    let (seed, state) = counted(count);
    format!("count {count} {state} seed {seed}\n").into_bytes()
}
