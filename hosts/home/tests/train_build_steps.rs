//! A training start whose plan has build steps beside it, each the build cache's own step: keyed and looked up before
//! the run's one order is placed, served from the cache, or run in the order's unit before the program and stored once
//! the order's outputs can be read. It is set up as `train_fenced_job` is: an agent lead starts the run at a ticket of
//! its own and lays out what it pinned with `oneiron train-stage`, its carrier places the order, and the unit's
//! stand-in runs the staged unit on this machine's own CPU. The program's files hold the stand-in tool (a plain program
//! that turns a source file into an output file the same way every time), the sources it builds, and the program that
//! reads what was built.

use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::BlobHash;
use host_home::linked::linked;
use pack_model_training::forms::buildcache::{
    InputValue, LookupArgs, LookupOutput, NamedInput, ReapiDigest, Step,
};
use pack_model_training::forms::{
    Base, BuildSeen, BuildStart, BuildStep, Destination, FileKind, FilePin, InputsSeen, Layout,
    OnDisk, Prepared, ProbeCase, ProbePlan, RunOutcome, RunRead, RunState, SkillStart, StartPlan,
    StepMade, StepRan, gpu,
};
use pack_model_training::pure::spec_of_pinned;
use pack_skills::forms::Saved;
use proofs_host::program::{in_a_home_of_its_own, read, said, with};
use proofs_host::seats::Company;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

/// The stand-in tool: it turns a source into an output the same way every time, and builds nothing of a source that
/// begins with `fail`.
const TOOL: &str = "tool.py";
const TOOL_TEXT: &str = r#"import sys

source, output = sys.argv[1:3]
with open(source, "rb") as f:
    data = f.read()
if data.startswith(b"fail"):
    print("tool: cannot build " + source, file=sys.stderr)
    sys.exit(4)
with open(output, "wb") as f:
    f.write(b"built\n" + data[::-1])
print("tool: built " + output + " from " + source)
"#;
/// The program: it reads each output its command names and writes them, one after the other, into its result; told
/// to, it fails once it read them.
const PROGRAM: &str = "read.py";
const PROGRAM_TEXT: &str = r#"import json, sys, time

settings, result = sys.argv[1:3]
with open(settings) as f:
    told = json.load(f)
start = time.perf_counter_ns()
body = b"result\n"
for name in sys.argv[3:]:
    with open(name, "rb") as f:
        body += f.read()
    print("program read " + name)
span = time.perf_counter_ns() - start
print("span %.3f ms" % (span / 1e6))
if told.get("fail"):
    print("program failed")
    sys.exit(3)
with open(result, "wb") as f:
    f.write(body)
"#;
/// The sources, files of the program beside the tool: two it builds, and one it does not.
const SOURCE_A: &str = "src/a.txt";
const SOURCE_B: &str = "src/b.txt";
const BROKEN: &str = "src/broken.txt";
const SOURCES: [(&str, &str); 3] = [
    (SOURCE_A, "the first source\n"),
    (SOURCE_B, "the second source\n"),
    (BROKEN, "fail: the tool builds nothing of this one\n"),
];
const SKILL: &str = "---
name: build-then-read
description: Builds its outputs from its sources with a stand-in tool, then reads what was built.
---
# Build then read

`tool.py <source> <output>` turns a source into an output the same way every time. `read.py <settings> <result>
<output>...` reads each output and writes them, one after the other, into its result.
";

/// The run's own files, as the command names them, and the outputs the steps declare.
const ROWS: &str = "rows.jsonl";
const SETTINGS: &str = "settings.json";
const RESULT: &str = "made.safetensors";
const OUT_A: &str = "out/a.bin";
const OUT_B: &str = "out/b.bin";
/// Two classes of device a built thing may fit, as a step's platform names them.
const CLASS_A: &str = "class-a";
const CLASS_B: &str = "class-b";
/// The log of the first step that runs in a unit, an output of the run's order.
const LOG: &str = "build-steps/1.log";

/// The lead's rows, one a line.
const LINES: &str = "{\"x\":1,\"y\":1}\n{\"x\":1,\"y\":0}\n";

/// What the lead may do beside its own work: prepare, start and take its runs, and key, look up and store build steps.
const TRAINS: &str = "memory.put_record skills.get train.prepare train.start train.pin_dispatch \
    train.inputs train.take train.read buildcache.key buildcache.lookup buildcache.store";

/// MUST PROVE: a step the cache does not hold runs in the unit of the run's one order, before the program, and is
/// stored; a second start of the same plan is served it: its unit runs no build step, the run's folder holds the same
/// bytes under the step's declared path, and the run's answer says SERVED, under the step's one key.
#[test]
fn two_starts_with_the_same_plan_build_once_and_the_second_is_served_the_same_bytes() {
    apart(
        "two_starts_with_the_same_plan_build_once_and_the_second_is_served_the_same_bytes",
        || {
            let lab = Lab::open();
            let program = lab.program(files());
            let steps = vec![step(&program, SOURCE_A, OUT_A, CLASS_A)];
            let made = built(program.file(SOURCE_A));
            let first = lab.started("first", &program, Some(steps.clone()), &reading());
            let ran = lab.ran(&first);
            assert_eq!(ran.ended, Ok(()), "the first run is kept");
            let args = lab.c.unit.launches().pop().unwrap().request.args;
            assert!(
                args[0] == "/bin/sh" && args.ends_with(&first.plan.argv),
                "{args:?}"
            );
            let said = lab.said(ran.attempts[0]);
            assert!(said.starts_with("build step 1 ended with 0\n"), "{said}");
            timed_apart(&said);
            let built_first = lab.build(&first);
            assert_eq!(built_first.steps[0].made, StepMade::Built);
            assert!(built_first.ran[0].stored, "{built_first:?}");
            assert_eq!(
                lab.output(&ran.order, OUT_A),
                made,
                "it came home under its path"
            );
            assert_eq!(lab.kept(&first), [pin(RESULT, &result(&[&made[..]]))]);

            let second = lab.started("second", &program, Some(steps), &reading());
            let ran = lab.ran(&second);
            assert_eq!(ran.ended, Ok(()), "the second run is kept");
            let launch = lab.c.unit.launches().pop().unwrap().request;
            assert_eq!(
                launch.args, second.plan.argv,
                "the unit runs the program alone"
            );
            let said = lab.said(ran.attempts[0]);
            assert!(!said.contains("build "), "no build step ran: {said}");
            let staged = lab
                .c
                .scope()
                .mirror
                .join(&second.stage)
                .join("run")
                .join(OUT_A);
            assert_eq!(
                fs::read(staged).unwrap(),
                made,
                "the run's folder holds the same bytes"
            );
            let served = lab.build(&second);
            assert_eq!(served.steps[0].key, built_first.steps[0].key, "one key");
            let StepMade::Served { outputs, .. } = &served.steps[0].made else {
                panic!("the step is served: {served:?}")
            };
            assert_eq!(*outputs, [pin(OUT_A, &made)]);
            assert!(served.ran.is_empty(), "{served:?}");
            assert_eq!(lab.kept(&second), [pin(RESULT, &result(&[&made[..]]))]);
        },
    );
}

/// MUST PROVE: a recipe with a step a source changes, by one byte, the key of the step that names that source and of
/// no other: that step is built again in the unit, and the other is served as it was built.
#[test]
fn one_byte_changed_in_one_of_two_sources_builds_that_step_again_and_serves_the_other() {
    apart(
        "one_byte_changed_in_one_of_two_sources_builds_that_step_again_and_serves_the_other",
        || {
            let lab = Lab::open();
            let steps = |program: &Program| {
                let first = step(program, SOURCE_A, OUT_A, CLASS_A);
                vec![first, step(program, SOURCE_B, OUT_B, CLASS_A)]
            };
            let program = lab.program(files());
            let first = lab.started("both", &program, Some(steps(&program)), &reading());
            assert_eq!(lab.ran(&first).ended, Ok(()));
            let before = lab.build(&first);
            let stored = before.ran.iter().filter(|step| step.stored).count();
            assert_eq!(stored, 2, "{before:?}");
            let mut changed = files();
            let source = changed
                .iter_mut()
                .find(|(path, _)| path == SOURCE_A)
                .unwrap();
            source.1[0] ^= 1;
            let program = lab.program(changed);
            let second = lab.started("one changed", &program, Some(steps(&program)), &reading());
            let after = lab.build(&second);
            assert_ne!(
                after.steps[0].key, before.steps[0].key,
                "the step that names it"
            );
            assert_eq!(
                after.steps[1].key, before.steps[1].key,
                "the step that does not"
            );
            assert_eq!(after.steps[0].made, StepMade::Built);
            let b = built(program.file(SOURCE_B));
            let StepMade::Served { outputs, .. } = &after.steps[1].made else {
                panic!("the other step is served: {after:?}")
            };
            assert_eq!(*outputs, [pin(OUT_B, &b)]);
            let ran = lab.ran(&second);
            assert_eq!(ran.ended, Ok(()));
            let said = lab.said(ran.attempts[0]);
            let only_the_first = "build step 1 ended with 0\nbuild phase ";
            assert!(said.starts_with(only_the_first), "{said}");
            let a = built(program.file(SOURCE_A));
            assert_eq!(lab.kept(&second), [pin(RESULT, &result(&[&a[..], &b[..]]))]);
        },
    );
}

/// MUST PROVE: the class of device a step's platform names is in its key: the same sources for another class miss the
/// cache and are built, and the first class is still served its own.
#[test]
fn the_same_sources_for_another_class_of_device_miss_the_cache() {
    apart(
        "the_same_sources_for_another_class_of_device_miss_the_cache",
        || {
            let lab = Lab::open();
            let program = lab.program(files());
            let for_class = |class| Some(vec![step(&program, SOURCE_A, OUT_A, class)]);
            let first = lab.started("class a", &program, for_class(CLASS_A), &reading());
            assert_eq!(lab.ran(&first).ended, Ok(()));
            let a = lab.build(&first).steps.remove(0);
            let other = lab.started("class b", &program, for_class(CLASS_B), &reading());
            let b = lab.build(&other).steps.remove(0);
            assert_ne!(b.key, a.key, "the class of device is in the key");
            assert_eq!(
                b.made,
                StepMade::Built,
                "nothing built for one class is handed to another"
            );
            let ran = lab.ran(&other);
            assert_eq!(ran.ended, Ok(()));
            let said = lab.said(ran.attempts[0]);
            assert!(said.starts_with("build step 1 ended with 0\n"), "{said}");
            let again = lab.started("class a again", &program, for_class(CLASS_A), &reading());
            let served = lab.build(&again).steps.remove(0);
            assert_eq!(served.key, a.key);
            assert!(matches!(served.made, StepMade::Served { .. }), "{served:?}");
        },
    );
}

/// MUST PROVE: a step that ends with another exit than 0 ends the unit there, with that exit, before the program
/// starts; the run's answer names the step and the output its log is read from, and the log is there; nothing is
/// stored under its key, so a second start of the same plan runs the step again.
#[test]
fn a_failing_step_ends_the_unit_before_the_program_names_the_step_and_its_log_and_stores_nothing() {
    apart(
        "a_failing_step_ends_the_unit_before_the_program_names_the_step_and_its_log_and_stores_nothing",
        || {
            let lab = Lab::open();
            let program = lab.program(files());
            let steps = vec![step(&program, BROKEN, OUT_A, CLASS_A)];
            let first = lab.started("broken", &program, Some(steps.clone()), &reading());
            let ran = lab.ran(&first);
            assert_eq!(ran.ended, Err("train.build_failed".to_string()));
            let said = lab.said(ran.attempts[0]);
            let told = concat!(
                "build step 1 failed, so the program does not start: ",
                "its log is the output build-steps/1.log\n",
            );
            assert!(
                said.starts_with("build step 1 ended with 4\n") && said.contains(told),
                "{said}"
            );
            assert!(
                !said.contains("program read") && !said.contains("span "),
                "{said}"
            );
            let seen = lab.seen(&first);
            let build = seen.build.expect("the start pinned its step");
            let failed = StepRan {
                step: 1,
                attempt: 1,
                exit: Some(4),
                log: Some(LOG.into()),
                stored: false,
                refused: None,
            };
            assert_eq!(build.ran, [failed]);
            let log = String::from_utf8(lab.output(&ran.order, LOG)).unwrap();
            assert_eq!(log, format!("tool: cannot build {BROKEN}\n"));
            let evidence = seen.seen.row.receipt.unwrap().take.evidence.unwrap();
            let end = evidence.attempts[0].end.clone().expect("the unit ended");
            assert_eq!(end.exit, Some(4), "with the step's exit");
            let found = lab.looked_up(build.steps[0].key);
            assert!(
                matches!(found, LookupOutput::Missed),
                "nothing is stored: {found:?}"
            );
            assert!(seen.seen.files.is_empty());
            let again = lab.started("broken again", &program, Some(steps), &reading());
            assert_eq!(lab.build(&again).steps[0].made, StepMade::Built);
            let ran = lab.ran(&again);
            assert_eq!(ran.ended, Err("train.build_failed".to_string()));
            let said = lab.said(ran.attempts[0]);
            assert!(
                said.starts_with("build step 1 ended with 4\n"),
                "it ran again: {said}"
            );
        },
    );
}

/// MUST PROVE: a start that names no build step is the start it was before: no build stands beside the run, its spec
/// is made of its plan as before, and its unit runs the plan's command as it was pinned and leaves its files alone.
#[test]
fn a_plan_with_no_build_step_starts_as_before() {
    apart("a_plan_with_no_build_step_starts_as_before", || {
        let lab = Lab::open();
        let program = lab.program(files());
        let run = lab.started("as before", &program, None, &reading());
        let seen = lab.seen(&run);
        assert_eq!(seen.build, None, "a start that names no step has none");
        let pinned = seen
            .seen
            .row
            .receipt
            .unwrap()
            .launch
            .plan
            .expect("the plan is pinned");
        assert_eq!(
            run.spec,
            spec_of_pinned(&run.rows, &pinned, None),
            "made as before"
        );
        let none = lab.started("no step", &program, Some(Vec::new()), &reading());
        let seen = lab.seen(&none);
        assert_eq!(seen.build, None, "nor does one that names an empty list");
        let pinned = seen
            .seen
            .row
            .receipt
            .unwrap()
            .launch
            .plan
            .expect("the plan is pinned");
        assert_eq!(none.spec, spec_of_pinned(&none.rows, &pinned, None));
        let ran = lab.ran(&run);
        assert_eq!(ran.ended, Ok(()));
        let launch = lab.c.unit.launches().pop().unwrap().request;
        assert_eq!(
            launch.args, run.plan.argv,
            "the unit runs the command as it was pinned"
        );
        assert_eq!(
            launch.outputs,
            vec![PathBuf::from(RESULT)],
            "and owes the plan's files alone"
        );
        let said = lab.said(ran.attempts[0]);
        assert!(!said.contains("build "), "{said}");
        assert_eq!(lab.kept(&run), [pin(RESULT, &result(&[]))]);
    });
}

/// MUST PROVE: a step the plan says to build again is built in the unit though the cache holds a result for its key,
/// and what it made is stored.
#[test]
fn build_again_builds_a_step_that_would_have_been_served() {
    apart(
        "build_again_builds_a_step_that_would_have_been_served",
        || {
            let lab = Lab::open();
            let program = lab.program(files());
            let steps = vec![step(&program, SOURCE_A, OUT_A, CLASS_A)];
            let first = lab.started("first", &program, Some(steps.clone()), &reading());
            assert_eq!(lab.ran(&first).ended, Ok(()));
            let key = lab.build(&first).steps[0].key;
            let mut again = steps;
            again[0].build_again = true;
            let second = lab.started("again", &program, Some(again), &reading());
            let build = lab.build(&second);
            assert_eq!(build.steps[0].key, key);
            assert_eq!(
                build.steps[0].made,
                StepMade::Built,
                "built though the cache holds it"
            );
            let ran = lab.ran(&second);
            assert_eq!(ran.ended, Ok(()));
            let said = lab.said(ran.attempts[0]);
            assert!(said.starts_with("build step 1 ended with 0\n"), "{said}");
            assert!(lab.build(&second).ran[0].stored, "and stored");
            let made = built(program.file(SOURCE_A));
            assert_eq!(lab.kept(&second), [pin(RESULT, &result(&[&made[..]]))]);
        },
    );
}

/// MUST PROVE: a step that ended with 0 is stored when the order's outputs can be read, also when the program failed
/// after it, and the next start of the same plan is served it.
#[test]
fn a_build_that_succeeded_is_served_next_time_though_its_program_failed() {
    apart(
        "a_build_that_succeeded_is_served_next_time_though_its_program_failed",
        || {
            let lab = Lab::open();
            let program = lab.program(files());
            let steps = vec![step(&program, SOURCE_A, OUT_A, CLASS_A)];
            let failing = json!({"fail": true});
            let first = lab.started("failing", &program, Some(steps.clone()), &failing);
            let ran = lab.ran(&first);
            let said = lab.said(ran.attempts[0]);
            let failed = said.ends_with("program failed\n");
            assert!(
                said.starts_with("build step 1 ended with 0\n") && failed,
                "{said}"
            );
            assert!(ran.ended.is_err(), "the program failed: {:?}", ran.ended);
            assert_ne!(
                ran.ended,
                Err("train.build_failed".to_string()),
                "and not its step"
            );
            let build = lab.build(&first);
            assert!(
                build.ran[0].exit == Some(0) && build.ran[0].stored,
                "{build:?}"
            );
            let next = lab.started("next", &program, Some(steps), &failing);
            let served = lab.build(&next);
            let StepMade::Served { outputs, .. } = &served.steps[0].made else {
                panic!("the step is served: {served:?}")
            };
            assert_eq!(*outputs, [pin(OUT_A, &built(program.file(SOURCE_A)))]);
            let ran = lab.ran(&next);
            let said = lab.said(ran.attempts[0]);
            assert!(!said.contains("build "), "no build step ran: {said}");
        },
    );
}

/// Runs a test's body in a process of its own: what its home writes on the standard error stays off the test's line.
fn apart(name: &str, body: impl FnOnce()) {
    in_a_home_of_its_own(module_path!(), name, |_| body());
}

/// The company whose lead trains here, with the build cache installed before the training pack (which is given at its
/// install what it asks of the cache's verbs), and the lead's rows.
struct Lab {
    c: Company,
    rows: Vec<Value>,
}

/// A version of the program's skill as the Owner saved it, and its files.
struct Program {
    saved: Saved,
    files: Vec<(String, Vec<u8>)>,
}

/// A run of the lead's that waits for its ticket, its files laid out for the unit.
struct Run {
    id: Id,
    ticket: Value,
    /// The folder `train-stage` laid them out in, as the mirror names it.
    stage: PathBuf,
    plan: StartPlan,
    /// The hash of its training part, and the spec its start made.
    rows: BlobHash,
    spec: Id,
}

/// A run's order once the run is over: the order, the key of each of its attempts, and how the run ended.
struct Ran {
    order: Value,
    attempts: Vec<Id>,
    ended: Result<(), String>,
}

impl Lab {
    fn open() -> Lab {
        let c = Company::open(linked);
        c.ample();
        c.install("skills");
        c.install("buildcache");
        c.install("train");
        c.grant_of(&c.team.lead, TRAINS, json!({}));
        c.unit.runs_entries();
        fs::write(c.file("scope.json"), json!(c.scope()).to_string()).unwrap();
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
        Lab { c, rows }
    }

    /// The Owner saves a version of the program's skill with these files.
    fn program(&self, files: Vec<(String, Vec<u8>)>) -> Program {
        let parts = files
            .iter()
            .map(|(path, bytes)| json!({"path": path, "bytes": bytes}));
        let parts: Vec<Value> = parts.collect();
        let save = json!({"file": SKILL, "files": parts, "protected": false, "shipped_by": null});
        let saved = read(&self.c.owner("skills.save", save));
        Program { saved, files }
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

    /// The lead starts a run of the program at a ticket made for it, with these build steps beside its plan (`None`: a
    /// start that names none, as before), and lays out its files. The plan's command reads each output they declare.
    fn started(
        &self,
        label: &str,
        program: &Program,
        steps: Option<Vec<BuildStep>>,
        settings: &Value,
    ) -> Run {
        let (c, lead) = (&self.c, &self.c.team.lead);
        let cut = self.cut();
        let made = c.ticket(&c.team, label, 60_000, |_, _| ());
        let destination = Destination::Ticket {
            ticket: read(&made["ticket"]),
            request: read(&made["target"]["request"]),
        };
        let declared = steps
            .iter()
            .flatten()
            .flat_map(|step| step.step.declared_outputs.clone());
        let plan = plan(settings, destination, c.scope().machine, declared.collect());
        let (run, skill) = (cut.run, program.saved.skill);
        let start = match steps {
            Some(build_steps) => json!(BuildStart {
                run,
                skill,
                program: None,
                plan: plan.clone(),
                on_disk: OnDisk::default(),
                build_steps,
            }),
            None => json!(SkillStart {
                run,
                skill,
                program: None,
                plan: plan.clone(),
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
            "revision": program.saved.hash,
            "rule": plan.evaluation.harness,
            "verdict_file": RESULT,
            "deliverable": RESULT,
        });
        let mut ticket = with(&made, named);
        ticket["order"]["workload"] = json!(workload);
        let whole = json!({"run": run, "input": null, "range": {"from": 0, "len": 0}});
        let seen: InputsSeen = read(&c.by(lead, "train.inputs", whole));
        let stage = Path::new("train").join(seen.spec.to_hex());
        let laid = c.scope().mirror.join(&stage);
        let run = Run {
            id: run,
            ticket,
            stage,
            plan,
            rows,
            spec: seen.spec,
        };
        assert_eq!(said(self.stages(&run)), format!("{}\n", laid.display()));
        run
    }

    /// `oneiron train-stage` of the lead's, for this run.
    fn stages(&self, run: &Run) -> std::process::Output {
        let scope = self.c.file("scope.json").display().to_string();
        let words = ["train-stage", &run.id.to_hex(), "--local-scope", &scope];
        self.c.run_as(&self.c.team.lead, words)
    }

    /// The lead authorizes the run's ticket and its carrier places the order; the lead takes the run until it is over.
    fn ran(&self, run: &Run) -> Ran {
        let order = self.c.order_of(&self.c.team, &run.ticket);
        let ended = self.ended(run);
        let attempts = self.c.read(&order)["attempts"].as_array().unwrap().clone();
        let attempts = attempts
            .iter()
            .map(|attempt| read(&attempt[1]["key"]))
            .collect();
        Ran {
            order,
            attempts,
            ended,
        }
    }

    /// Takes the run until it is over: kept, or given up and why.
    fn ended(&self, run: &Run) -> Result<(), String> {
        let named = json!({"run": run.id});
        self.c.until("the end of the run", || {
            let taken = self.c.by(&self.c.team.lead, "train.take", named.clone());
            let taken: RunOutcome = read(&taken);
            match taken.state {
                RunState::KeptUnproved => Some(Ok(())),
                RunState::GivenUp { why } => Some(Err(why.as_str().to_string())),
                _ => None,
            }
        })
    }

    /// What the attempt's unit printed.
    fn said(&self, attempt: Id) -> String {
        String::from_utf8(self.c.unit.ran(attempt).expect("the entry ran").stdout).unwrap()
    }

    /// `train.read` of the lead's: the run, and the build steps its start pinned.
    fn seen(&self, run: &Run) -> RunRead {
        read(
            &self
                .c
                .by(&self.c.team.lead, "train.read", json!({"run": run.id})),
        )
    }

    /// The build steps the run's start pinned, each with its key and how it was made, and what became of each that ran.
    fn build(&self, run: &Run) -> BuildSeen {
        self.seen(run).build.expect("the start pinned build steps")
    }

    /// The files the run kept.
    fn kept(&self, run: &Run) -> Vec<FilePin> {
        self.seen(run).seen.files
    }

    /// The output `name` of the order's first attempt, read whole where gpu-jobs kept it.
    fn output(&self, order: &Value, name: &str) -> Vec<u8> {
        let outputs = self.c.read(order)["outputs"].clone();
        let of_it = |output: &&Value| output[0] == 1 && output[1] == name;
        let output = outputs.as_array().unwrap().iter().find(of_it);
        let len = &output.unwrap_or_else(|| panic!("{name} came home: {outputs}"))[2]["bytes"];
        let whole = json!({"order": order, "n": 1, "name": name, "from": 0, "len": len});
        read(&self.c.by(&self.c.team.lead, "gpu.output.read", whole)["bytes"])
    }

    /// What the build cache answers the lead for a key, at the home's place.
    fn looked_up(&self, key: ReapiDigest) -> LookupOutput {
        let ask = LookupArgs {
            key,
            run_tree: None,
            read: None,
            log: None,
        };
        let c = &self.c;
        c.typed(&c.team.lead, &c.place, "buildcache.lookup", &ask)
    }
}

impl Program {
    /// The bytes of one of its files.
    fn file(&self, path: &str) -> &[u8] {
        let named = self.files.iter().find(|(name, _)| name == path);
        &named.expect("a file of the program").1
    }
}

/// The program's files as they are: the tool, the program, and the sources.
fn files() -> Vec<(String, Vec<u8>)> {
    let texts = [(TOOL, TOOL_TEXT), (PROGRAM, PROGRAM_TEXT)]
        .into_iter()
        .chain(SOURCES);
    let file = |(path, text): (&str, &str)| (path.to_string(), text.as_bytes().to_vec());
    texts.map(file).collect()
}

/// The step that builds `output` from the program's `source` with its tool, for this class of device. The tool and
/// the source are its inputs, each a file of the program by its path and the digest of its bytes.
fn step(program: &Program, source: &str, output: &str, class: &str) -> BuildStep {
    let input = |path: &str| NamedInput {
        name: path.to_string(),
        value: InputValue::Digest(ReapiDigest::of(program.file(path))),
    };
    let command = ["python3", "-I", "-B", TOOL, source, output];
    let step = Step {
        argv: command.map(String::from).to_vec(),
        env: vec![("PATH".to_string(), "/usr/bin:/bin".to_string())],
        platform: vec![("device".to_string(), class.to_string())],
        declared_outputs: vec![output.to_string()],
        inputs: vec![input(TOOL), input(source)],
    };
    BuildStep {
        step,
        build_again: false,
    }
}

/// The program that reads these outputs, at this ticket, on this machine.
fn plan(
    settings: &Value,
    destination: Destination,
    machine: Id,
    outputs: Vec<String>,
) -> StartPlan {
    let command = ["python3", "-I", "-B", PROGRAM, SETTINGS, RESULT].map(String::from);
    let probe = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash([0x22; 32]),
    };
    StartPlan {
        argv: command.into_iter().chain(outputs).collect(),
        settings: settings.to_string().into_bytes(),
        base: Base::Scratch,
        layout: Layout {
            nodes: 1,
            processes: 1,
            rows: ROWS.into(),
            settings: SETTINGS.into(),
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
        placement: vec![machine.to_hex()],
        destination,
        evaluation: ProbePlan {
            harness: "build/exact@1".into(),
            settings: Vec::new(),
            cases: vec![probe],
        },
        writes: vec![(FileKind::Weights, RESULT.into())],
    }
}

/// Settings the program reads its outputs by, and does not fail.
fn reading() -> Value {
    json!({})
}

/// What the tool makes of a source.
fn built(source: &[u8]) -> Vec<u8> {
    let mut made = b"built\n".to_vec();
    made.extend(source.iter().rev());
    made
}

/// The result of a program that read these outputs.
fn result(outputs: &[&[u8]]) -> Vec<u8> {
    let mut body = b"result\n".to_vec();
    outputs
        .iter()
        .for_each(|output| body.extend_from_slice(output));
    body
}

fn pin(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

/// The build phase's time stands on a line of its own, after its steps and before the program's, apart from the
/// program's own timed span.
fn timed_apart(said: &str) {
    let lines: Vec<&str> = said.lines().collect();
    let phase = lines.iter().position(|line| {
        let ms = line
            .strip_prefix("build phase ")
            .and_then(|rest| rest.strip_suffix(" ms"));
        ms.is_some_and(|ms| ms.parse::<u64>().is_ok())
    });
    let program = lines
        .iter()
        .position(|line| line.starts_with("program read "));
    let span = lines.iter().position(|line| line.starts_with("span "));
    assert!(
        phase.is_some() && phase < program && program < span,
        "{said}"
    );
}
