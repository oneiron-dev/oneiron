//! A kept job with no cache inputs: its end wakes the starter in the real `talk` room, even
//! across a stop or when the Owner has to approve the wake.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::pack_holder;
use pack_program::forms::{JobAsked, ProcessAnswer, RunAsked, RunRead, RunSeen, StartSeen, State};
use pack_program::{HOST, PACK, PATH, body, declaration, verbs};
use pack_talk::forms::{ReadRoomArgs, RoomPage, TurnMark};
use pack_talk::verbs::READ_ROOM;
use proofs_host::{Answer, Build, LetIn, Route, Service, Steered, Steps, Vault, log_place};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

/// A resident in its room, on a machine where every program ends at once with exit 0.
struct Home {
    vault: Vault,
    steps: Steps,
    resident: LetIn,
    room: Id,
    _programs: Service,
}

impl Home {
    fn new() -> Home {
        let programs = Service::start(vec![Route::new("POST", PATH, |_| {
            let ended = ProcessAnswer {
                exit: Some(0),
                millis: 1,
                out: vec!["done".into()],
                err: Vec::new(),
                tree: None,
                fence: None,
                refused: None,
                admitted: None,
                fence_proved: false,
            };
            Answer::new(200, serde_json::to_vec(&ended).expect("plain data"))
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
        Home {
            vault,
            steps,
            resident,
            room,
            _programs: programs,
        }
    }

    fn start(&mut self, work: &str) -> StartSeen {
        let asked = RunAsked {
            work: work.into(),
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

    /// How the run stands, and what its end could not do.
    fn read(&mut self, work: &str) -> (State, Vec<String>) {
        let asked = RunRead {
            work: work.into(),
            output: None,
        };
        let resident = Some(self.resident.key);
        let seen: RunSeen = self
            .vault
            .done_by(resident, verbs::READ, &asked, log_place());
        (seen.state, seen.job.expect("a kept job").undone)
    }

    /// Whom each job end in the room wakes, the first first.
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
    home.start("long");
    home.steps.next(verbs::OUTCOME, |call| {
        call.answer()?;
        resume_unwind(Box::new("the home stopped"))
    });
    let stopped = catch_unwind(AssertUnwindSafe(|| home.vault.ticks(8)));
    assert!(stopped.is_err());
    home.vault.reopen();
    let once = [[home.resident.person.0]];
    assert_eq!(home.read("long").0, State::Running);
    assert_eq!(home.wakes(), once);

    home.vault.ticks(8);
    assert_eq!(home.read("long"), (State::Ended, Vec::new()));
    assert_eq!(home.wakes(), once);
}

/// Under a rule that asks for the pack's reversible work, the end is kept before the yes.
#[test]
fn what_an_end_asks_the_owner_for_is_done_at_his_yes() {
    let mut home = Home::new();
    home.vault
        .always_ask_for_reversible_work_of(pack_holder(&PACK).id);
    home.start("long");
    home.vault.ticks(8);
    let waits = "program.not_answered: the call waits for the Owner's yes";
    assert_eq!(
        home.read("long"),
        (State::Ended, vec![format!("not woken: {waits}")])
    );
    assert!(home.wakes().is_empty());

    let (_, refused) = home.vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    assert_eq!(home.wakes(), [[home.resident.person.0]]);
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
    use std::cell::{Cell, RefCell};

    const MEMORY: i64 = 256 << 20;

    #[derive(Default)]
    struct Bench {
        blink: Cell<&'static str>,
        spawns: Cell<u32>,
        log: String,
        stored: RefCell<Option<(cache::ReapiDigest, cache::Kept)>>,
        /// The steps whose key was asked for, and the requests the host was sent, the first first.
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
                let tools = vec![("cargo_blink", self.blink.get())];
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
            self.spawns.set(self.spawns.get() + 1);
            PortAnswer::Journalled(RequestKey {
                act: if self.spawns.get() == 1 {
                    id("first")
                } else {
                    id("third")
                },
                number: 0,
            })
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
                let (asked, _, _, log): (
                    cache::ReapiDigest,
                    Option<Id>,
                    Option<()>,
                    Option<Stretch>,
                ) = decode(args);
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

    #[test]
    fn build_bench_c4_kept_job_caches_full_log_serves_second_run_and_invalidates_on_toolchain_change()
     {
        let bench = Bench {
            blink: Cell::new("0.4.0"),
            spawns: Cell::new(0),
            log: format!("clean\n{}done\n", "compiling\n".repeat(7000)),
            stored: RefCell::default(),
            ..Bench::default()
        };
        let mut rows = Rows::default();
        let mut call = |verb: Name, label: &str, args| {
            let mut cx = call_of_a_person(log_place(), 1, Default::default());
            cx.act = id(label);
            cx.settings
                .insert(keys::RUN_MEMORY_BYTES, Value::Int(MEMORY));
            let answer = body()
                .call(&verb, &cx, &rows, &frame(args), &bench)
                .unwrap();
            for want in answer.batch.wants {
                let Want::Put(draft) = want else {
                    panic!("a run only puts rows")
                };
                let (key, row) = draft.stamped(&stamp(label));
                rows.0.insert(key, row);
            }
            answer.output
        };
        let run = RunAsked {
            work: "build".into(),
            worktree: "/wt".into(),
            command: "make clean all".into(),
            expect: "done".into(),
            env: vec![],
            job: Some(JobAsked {
                inputs: vec!["Makefile".into()],
            }),
        };
        let first: StartSeen = decode(&call(verbs::RUN, "first", encode(&run)));
        assert_eq!(first.state, State::Running);
        assert_eq!(bench.spawns.get(), 1);
        let end = serde_json::json!({"exit": 0, "millis": 1, "out": ["done"], "err": []});
        let far = FarAnswer {
            status: 200,
            body: serde_json::to_vec(&end).unwrap(),
            ..FarAnswer::default()
        };
        let outcome = OutcomeTold {
            act: id("first"),
            request: 0,
            port: PORT,
            outcome: OutsideOutcome::Sent {
                answer: far.encode(),
            },
        };
        call(verbs::OUTCOME, "end", encode(&outcome));
        let mut read = String::new();
        while read.len() < bench.log.len() {
            let asked = RunRead {
                work: run.work.clone(),
                output: Some(Stretch {
                    from: read.len() as u64,
                    len: 64 << 10,
                }),
            };
            let seen: RunSeen = decode(&call(verbs::READ, "read", encode(&asked)));
            assert_eq!(seen.state, State::Ended);
            let piece = seen.job.unwrap().output.unwrap();
            assert!(!piece.text.is_empty());
            read.push_str(&piece.text);
            assert_eq!(piece.next, read.len() as u64);
        }
        assert_eq!(read, bench.log);
        let second: StartSeen = decode(&call(verbs::RUN, "second", encode(&run)));
        let served = second.job.unwrap().served.unwrap();
        assert_eq!(served.run, id("first"));
        assert_eq!(served.last_lines, bench.log.lines().collect::<Vec<_>>());
        assert_eq!(bench.spawns.get(), 1);
        bench.blink.set("0.4.1");
        let third: StartSeen = decode(&call(verbs::RUN, "third", encode(&run)));
        assert_eq!(third.state, State::Running);
        assert_eq!(bench.spawns.get(), 2);
    }

    /// A kept `cargo clippy` of a heavy crate and a kept test of it, asked over the same inputs in the same environment.
    #[test]
    fn bench_cache_mem_kept_job_step_key_and_process_body_carry_lane_isolated_env_and_placement() {
        let bench = Bench::default();
        for command in ["cargo clippy -p host-node", "cargo test -p host-node"] {
            let run = RunAsked {
                work: "build".into(),
                worktree: "/wt".into(),
                command: command.into(),
                expect: String::new(),
                env: vec![("CARGO_TARGET_DIR".into(), "/tmp/t".into())],
                job: Some(JobAsked {
                    inputs: vec!["hosts/node/src/lib.rs".into()],
                }),
            };
            let mut cx = call_of_a_person(log_place(), 1, Default::default());
            cx.settings
                .insert(keys::RUN_MEMORY_BYTES, Value::Int(MEMORY));
            let asked = frame(encode(&run));
            body()
                .call(&verbs::RUN, &cx, &Rows::default(), &asked, &bench)
                .unwrap();
        }

        let sent = bench.sent.take();
        shows!(sent[0], {
            "env": [["CARGO_TARGET_DIR", "/tmp/t-clippy"]],
            "placement": {
                "memory_class": "heavy",
                "min_ram_gib": 24,
                "target_cache_lane": "clippy",
                "matched_heavy": ["host-node", "hosts/node/"]
            }
        });
        shows!(sent[1], {
            "env": [["CARGO_TARGET_DIR", "/tmp/t"]],
            "placement": {"memory_class": "heavy", "min_ram_gib": 24, "target_cache_lane": "default"}
        });

        let steps = bench.keyed.take();
        let (clippy, test) = (&steps[0], &steps[1]);
        let pair = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(clippy.env, [pair("CARGO_TARGET_DIR", "/tmp/t-clippy")]);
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
        assert_ne!(key(clippy), key(test));
        // Not by the words of their commands alone.
        let same_words = cache::Step {
            argv: test.argv.clone(),
            ..clippy.clone()
        };
        assert_ne!(key(&same_words), key(test));
    }
}
