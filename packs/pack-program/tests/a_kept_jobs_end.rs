//! A kept job with no cache inputs: its end wakes the starter in the real `talk` room, even
//! across a stop or when the Owner has to approve the wake.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::pack_holder;
use pack_program::bench::plan_placement;
use pack_program::forms::{JobAsked, RunAsked, RunRead, RunSeen, StartSeen, State};
use pack_program::{HOST, PACK, PATH, body, declaration, verbs};
use pack_talk::forms::{ReadRoomArgs, RoomPage, TurnMark};
use pack_talk::verbs::READ_ROOM;
use proofs_host::{Answer, Build, LetIn, Route, Service, Steered, Steps, Vault, log_place};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

fn completed() -> Vec<u8> {
    let end = serde_json::json!({"exit": 0, "millis": 1, "out": ["done"], "err": []});
    serde_json::to_vec(&end).unwrap()
}

struct Home {
    vault: Vault,
    steps: Steps,
    resident: LetIn,
    room: Id,
    programs: Service,
}

impl Home {
    fn new() -> Home {
        let programs = Service::start(vec![Route::new("POST", PATH, |_| {
            Answer::new(200, completed())
        })]);
        let steps = Steps::default();
        let build = Build::default()
            .with_pack(pack_talk::declaration(), pack_talk::body())
            .with_pack(declaration(), Steered::new(body(), steps.clone()))
            .reaching(HOST, &programs);
        let mut vault = Vault::open(build);
        vault.install(&pack_talk::declaration());
        vault.install(&declaration());
        let resident = vault.let_in("resident", Some(log_place()));
        let room = vault.make_room(log_place(), &[resident.person]);
        Home { vault, steps, resident, room, programs }
    }

    fn start(&mut self) -> StartSeen {
        let asked = RunAsked {
            work: "long".into(),
            worktree: "/wt".into(),
            command: "make".into(),
            expect: String::new(),
            env: Vec::new(),
            job: Some(JobAsked::default()),
        };
        let resident = Some(self.resident.key);
        self.vault
            .done_by(resident, verbs::RUN, &asked, log_place())
    }

    fn read(&mut self) -> (State, Vec<String>) {
        let asked = RunRead { work: "long".into(), output: None };
        let seen: RunSeen = self.vault.done_by(Some(self.resident.key), verbs::READ, &asked, log_place());
        (seen.state, seen.job.unwrap().undone)
    }

    fn wakes(&mut self) -> Vec<Vec<Id>> {
        let asked = ReadRoomArgs {
            room: self.room,
            after: None,
            rows: None,
            order: None,
            limit: None,
        };
        let resident = Some(self.resident.key);
        let page: RoomPage = self.vault.done_by(resident, READ_ROOM, &asked, log_place());
        let ends = page.turns.into_iter().map(|turn| turn.row);
        ends.filter(|row| row.mark == Some(TurnMark::JobEnd))
            .map(|row| row.addressed_to)
            .collect()
    }
}

/// The home stops when the wake is written and the run's end is not kept yet.
#[test]
fn an_end_told_again_after_a_stop_wakes_the_starter_once() {
    let mut home = Home::new();
    home.vault.never_ask_for_reversible_work();
    assert_eq!(home.start().state, State::Running);
    home.steps.next(verbs::OUTCOME, |call| {
        call.answer()?;
        resume_unwind(Box::new("the home stopped"))
    });
    let stopped = catch_unwind(AssertUnwindSafe(|| home.vault.ticks(8)));
    assert_eq!(stopped.unwrap_err().downcast_ref::<&str>(), Some(&"the home stopped"));
    home.vault.reopen();
    let once = [[home.resident.person.0]];
    assert_eq!(home.read().0, State::Running);
    assert_eq!(home.wakes(), once);

    home.vault.ticks(8);
    assert_eq!(home.read(), (State::Ended, Vec::new()));
    assert_eq!(home.wakes(), once);
}

/// Under a rule that asks for the pack's reversible work, the end is kept before the yes.
#[test]
fn what_an_end_asks_the_owner_for_is_done_at_his_yes() {
    let mut home = Home::new();
    home.vault
        .always_ask_for_reversible_work_of(pack_holder(&PACK).id);
    assert_eq!(home.start().state, State::Running);
    home.vault.ticks(8);
    let waits = "program.not_answered: the call waits for the Owner's yes";
    assert_eq!(
        home.read(),
        (State::Ended, vec![format!("not woken: {waits}")])
    );
    assert!(home.wakes().is_empty());

    let (_, refused) = home.vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(home.wakes(), [[home.resident.person.0]]);
}

/// A run that is no kept job is placed by its environment too: what lints in it is in the selection that both its
/// target folder and its placement name.
#[test]
fn bench_cache_a_plain_clippy_run_is_placed_by_the_environment_it_is_asked_with() {
    let mut home = Home::new();
    home.vault.never_ask_for_reversible_work();
    let asked = RunAsked {
        work: "lint".into(),
        worktree: "/wt".into(),
        command: "cargo clippy --no-deps -p pack-a".into(),
        expect: String::new(),
        env: vec![
            ("CARGO_TARGET_DIR".into(), "/tmp/t".into()),
            ("RUSTFLAGS".into(), "-Dwarnings".into()),
        ],
        job: None,
    };
    let resident = Some(home.resident.key);
    let _: StartSeen = home
        .vault
        .done_by(resident, verbs::RUN, &asked, log_place());
    home.vault.ticks(8);
    let sent = &home.programs.seen()[0];
    let sent: serde_json::Value = serde_json::from_slice(&sent.body).expect("a run's request");
    let key = sent["placement"]["clippy_selection_key"].as_str();
    let key = key.expect("one selection");
    assert_eq!(sent["env"][0][1], format!("/tmp/t-clippy/{key}"));
    let without = plan_placement(&asked.command, &[]).clippy_selection_key;
    assert_ne!(without.as_deref(), Some(key));
}

mod build_bench {
    use super::*;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::setting::Value;
    use core_pack_api::rows::memory::MemoryCalls;
    use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View, Want};
    use core_pack_api::{
        ActInput, BoundEnvelope, CompiledBody, ContentHash, CoreCalls, FarAnswer, InnerCall,
        OutcomeTold, OutsideOutcome, PortAnswer, PortCall, RequestFrame, RequestKey,
    };
    use forms_code_verification::Fence;
    use pack_program::forms::Stretch;
    use pack_program::job::{ROOMS, cache};
    use pack_program::{PORT, PORT_DIGEST, PORT_OUTPUT, PORT_RUN, keys};
    use proofs_host::models::{Rows, call_of_a_person, encode, id, stamp};
    use proofs_host::{decode, frame, shows};
    use std::cell::RefCell;

    const MEMORY: i64 = 256 << 20;

    #[derive(Default)]
    struct Bench {
        blink: &'static str,
        clippy_config: Option<&'static str>,
        rows: Rows,
        log: String,
        stored: RefCell<Option<(cache::ReapiDigest, cache::Kept)>>,
        keyed: RefCell<Vec<cache::Step>>,
        sent: RefCell<Vec<serde_json::Value>>,
    }

    fn key(step: &cache::Step) -> cache::ReapiDigest {
        let bytes = encode(step);
        cache::ReapiDigest {
            hash: ContentHash::of(&bytes).0,
            size_bytes: bytes.len() as u64,
        }
    }

    impl CoreCalls for Bench {
        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok(Vec::new())
        }

        fn call_port(
            &self,
            call: &PortCall,
            bytes: &[u8],
            _: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            assert_eq!(call.port, PORT);
            let op = &call.operation;
            if op == &PORT_DIGEST {
                let mut tools = vec![("cargo_blink", self.blink)];
                let config = self.clippy_config;
                tools.extend(config.map(|key| ("clippy_config_key", key)));
                return PortAnswer::Answered(encode(&(tools, vec![([5u8; 32], 42u64)])));
            }
            if op == &PORT_OUTPUT {
                let (run, from, len): (Id, u64, u64) = decode(bytes);
                assert_eq!(run, id("first"));
                assert!(len <= 64 << 10);
                let end = (from + len).min(self.log.len() as u64);
                let piece = &self.log.as_bytes()[from as usize..end as usize];
                return PortAnswer::Answered(encode(&Some((piece, self.log.len() as u64))));
            }
            assert_eq!(op, &PORT_RUN);
            let frame = RequestFrame::read(bytes).unwrap();
            let run: serde_json::Value = serde_json::from_slice(&frame.body).unwrap();
            assert_eq!(run["live"], true);
            assert_eq!(run["admission"]["program.run.memory_bytes"], MEMORY);
            assert!(run.get("program.run.memory_bytes").is_none());
            self.sent.borrow_mut().push(run);
            let act = if self.sent.borrow().len() == 1 { id("first") } else { id("third") };
            PortAnswer::Journalled(RequestKey { act, number: 0 })
        }

        fn call_verb(&self, verb: &Name, bytes: &[u8]) -> InnerCall {
            let frame: ActInput = decode(bytes);
            let args = &frame.args;
            let answer = if verb == &ROOMS {
                encode(&Vec::<Id>::new())
            } else if verb == &cache::KEY {
                let step = decode(args);
                let digest = key(&step);
                self.keyed.borrow_mut().push(step);
                encode(&digest)
            } else if verb == &cache::LOOKUP {
                type Query = (cache::ReapiDigest, Option<Id>, Option<()>, Option<Stretch>);
                let (asked, _, _, log): Query = decode(args);
                let stored = self.stored.borrow();
                let found = match stored.as_ref() {
                    Some((digest, kept)) if *digest == asked => {
                        let mut hit = kept.clone();
                        if log.is_none() {
                            hit.log.clear();
                        }
                        cache::Found::Hit(hit)
                    }
                    _ => cache::Found::Missed,
                };
                encode(&found)
            } else {
                assert_eq!(verb, &cache::STORE);
                type Files = Vec<(String, Vec<u8>)>;
                type Store = (cache::Step, Files, i32, Vec<u8>, Id, Id, Fence);
                let (step, _, exit_code, log, run, run_tree, fence): Store = decode(args);
                assert_eq!(step.inputs[0].0, "Makefile");
                let platform = &step.platform;
                assert!(platform.contains(&("cargo_blink".into(), "0.4.0".into())));
                assert!(platform.contains(&("memory_bytes".into(), MEMORY.to_string())));
                assert_eq!(log, self.log.as_bytes());
                let result = id("result");
                let kept = cache::Kept {
                    result,
                    outputs: vec![],
                    exit_code,
                    log_bytes: log.len() as u64,
                    log,
                    run,
                    run_tree,
                    fence,
                    bytes: None,
                };
                let digest = key(&step);
                self.stored.replace(Some((digest, kept)));
                encode(&(digest, result, 0u32, true))
            };
            InnerCall::Done(answer)
        }

        fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
            None
        }

        fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
            unreachable!()
        }

        fn read_blob(
            &self,
            _: &dyn View,
            _: &RowKey,
            _: &BlobHash,
            _: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            unreachable!()
        }

        fn memory(&self) -> &dyn MemoryCalls {
            unreachable!()
        }
    }

    impl Bench {
        fn call(&mut self, verb: Name, label: &str, args: &impl serde::Serialize) -> Vec<u8> {
            let mut cx = call_of_a_person(log_place(), 1, Default::default());
            cx.act = id(label);
            cx.settings.insert(keys::RUN_MEMORY_BYTES, Value::Int(MEMORY));
            let answer = body().call(&verb, &cx, &self.rows, &frame(encode(args)), self).unwrap();
            for want in answer.batch.wants {
                let Want::Put(draft) = want else { panic!("a run only puts rows") };
                let (key, row) = draft.stamped(&stamp(label));
                self.rows.0.insert(key, row);
            }
            answer.output
        }

        fn start(&mut self, label: &str, args: &RunAsked) -> StartSeen {
            decode(&self.call(verbs::RUN, label, args))
        }

        fn finish(&mut self) {
            let far = FarAnswer { status: 200, body: completed(), ..FarAnswer::default() };
            let told = OutcomeTold {
                act: id("first"), request: 0, port: PORT, outcome: OutsideOutcome::Sent { answer: far.encode() },
            };
            self.call(verbs::OUTCOME, "end", &told);
        }

        fn read_log(&mut self) -> String {
            let mut read = String::new();
            while read.len() < self.log.len() {
                let output = Some(Stretch { from: read.len() as u64, len: 64 << 10 });
                let asked = RunRead { work: "build".into(), output };
                let seen: RunSeen = decode(&self.call(verbs::READ, "read", &asked));
                assert_eq!(seen.state, State::Ended);
                let piece = seen.job.unwrap().output.unwrap();
                assert!(!piece.text.is_empty());
                read.push_str(&piece.text);
                assert_eq!(piece.next, read.len() as u64);
            }
            read
        }
    }

    fn job(command: &str, input: &str, env: &[(String, String)]) -> RunAsked {
        RunAsked {
            work: "build".into(), worktree: "/wt".into(), command: command.into(), expect: "done".into(),
            env: env.to_vec(), job: Some(JobAsked { inputs: vec![input.into()] }),
        }
    }

    #[test]
    fn a_cache_hit_serves_the_complete_log_until_toolchain_or_clippy_config_changes() {
        for (command, config) in [("make clean all", None), ("cargo clippy --no-deps -p pack-a", Some("a0"))] {
            let mut bench = Bench {
                blink: "0.4.0",
                clippy_config: config,
                log: format!("clean\n{}done\n", "compiling\n".repeat(7000)),
                ..Bench::default()
            };
            let run = job(command, "Makefile", &[]);
            let first = bench.start("first", &run);
            assert_eq!(first.state, State::Running);
            assert!(first.job.unwrap().served.is_none());
            assert_eq!(bench.sent.borrow().len(), 1);
            bench.finish();
            assert_eq!(bench.read_log(), bench.log);
            let second = bench.start("second", &run);
            let served = second.job.unwrap().served.unwrap();
            assert_eq!(served.run, id("first"));
            assert_eq!(served.last_lines, bench.log.lines().collect::<Vec<_>>());
            assert_eq!(bench.sent.borrow().len(), 1);
            if config.is_some() {
                bench.clippy_config = Some("a1");
            } else {
                bench.blink = "0.4.1";
            }
            let third = bench.start("third", &run);
            assert_eq!(third.state, State::Running);
            assert!(third.job.unwrap().served.is_none());
            assert_eq!(bench.sent.borrow().len(), 2);
        }
    }

    fn pair(name: &str, value: &str) -> (String, String) {
        (name.to_string(), value.to_string())
    }

    fn kept_runs(commands: &[&str], env: &[(String, String)]) -> (Vec<serde_json::Value>, Vec<cache::Step>) {
        let mut bench = Bench::default();
        for command in commands {
            let run = job(command, "hosts/node/src/lib.rs", env);
            assert_eq!(bench.start(command, &run).state, State::Running);
        }
        assert_eq!(bench.sent.borrow().len(), commands.len());
        assert_eq!(bench.keyed.borrow().len(), commands.len());
        (bench.sent.into_inner(), bench.keyed.into_inner())
    }

    fn distinct(one: &cache::Step, other: &cache::Step) {
        assert_ne!(key(one), key(other));
        let same_words = cache::Step { argv: other.argv.clone(), ..one.clone() };
        assert_ne!(key(&same_words), key(other));
    }

    /// A kept `cargo clippy` of a heavy crate and a kept test of it.
    #[test]
    fn bench_cache_mem_kept_job_step_key_and_process_body_carry_lane_isolated_env_and_placement() {
        let commands = ["cargo clippy -p host-node", "cargo test -p host-node"];
        let (sent, steps) = kept_runs(&commands, &[pair("CARGO_TARGET_DIR", "/tmp/t")]);
        let selection = plan_placement(commands[0], &[]).clippy_selection_key;
        let selection = selection.expect("one selection");
        let of_its_own = format!("/tmp/t-clippy/{selection}");
        shows!(sent[0], {
            "env": [["CARGO_TARGET_DIR", of_its_own]],
            "placement": {
                "memory_class": "heavy",
                "min_ram_gib": 24,
                "target_cache_lane": "clippy",
                "matched_heavy": ["host-node", "hosts/node/"],
                "clippy_selection_key": selection,
                "clippy_clean_target_required": false
            }
        });
        shows!(sent[1], {
            "env": [["CARGO_TARGET_DIR", "/tmp/t"]],
            "placement": {"memory_class": "heavy", "min_ram_gib": 24, "target_cache_lane": "default"}
        });

        let (clippy, test) = (&steps[0], &steps[1]);
        assert_eq!(clippy.env, [pair("CARGO_TARGET_DIR", &of_its_own)]);
        assert_eq!(test.env, [pair("CARGO_TARGET_DIR", "/tmp/t")]);
        for (step, lane) in [(clippy, "clippy"), (test, "default")] {
            for said in [
                pair("target_cache_lane", lane),
                pair("memory_class", "heavy"),
                pair("min_ram_gib", "24"),
            ] {
                assert!(step.platform.contains(&said), "{said:?}");
            }
        }
        assert_eq!(clippy.inputs, test.inputs);
        distinct(clippy, test);
    }

    #[test]
    fn bench_cache_kept_clippy_runs_of_two_packages_share_no_target_dir_no_selection_and_no_step() {
        let of_a = "cargo clippy --no-deps -p pack-a";
        let of_b = "cargo clippy --no-deps -p pack-b";
        let in_turn = format!("{of_a} && {of_b}");
        let env = [pair("CARGO_TARGET_DIR", "/tmp/t"), pair("RUSTFLAGS", "-g")];
        let (sent, steps) = kept_runs(&[of_a, of_b, &in_turn], &env);
        let said = |step: &cache::Step| -> Vec<(String, String)> {
            let platform = step.platform.iter();
            let of_clippy = platform.filter(|(name, _)| name.starts_with("clippy_"));
            of_clippy.cloned().collect()
        };

        for (sent, step) in sent.iter().zip(&steps).take(2) {
            let selection = sent["placement"]["clippy_selection_key"].as_str();
            let selection = selection.expect("one selection");
            let dir = format!("/tmp/t-clippy/{selection}");
            shows!(sent, {
                "env": [["CARGO_TARGET_DIR", dir], ["RUSTFLAGS", "-g"]],
                "placement": {"clippy_clean_target_required": false}
            });
            assert_eq!(step.env[0].1, dir);
            assert_eq!(said(step), [pair("clippy_selection_key", selection)]);
        }
        let placement = &sent[2]["placement"];
        shows!(placement, {"clippy_clean_target_required": true});
        assert!(placement.get("clippy_selection_key").is_none());
        assert!(steps[2].env[0].1.starts_with("/tmp/t-clippy/isolated-"));
        assert_eq!(
            said(&steps[2]),
            [pair("clippy_clean_target_required", "true")]
        );

        for (one, other) in [(0, 1), (0, 2), (1, 2)] {
            let (one, other) = (&steps[one], &steps[other]);
            assert_ne!(one.env[0], other.env[0]);
            assert_ne!(said(one), said(other));
            distinct(one, other);
        }
    }
}
