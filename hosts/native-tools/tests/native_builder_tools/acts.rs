//! The program and code-mode routes share a real vault, worktree and fenced process port.
use super::*;
use host_native_tools::next;
use pack_code_mode::forms::{encode, read};
use pack_program::builder::{Act, Asked, Change, Done, Next, Stood, Told, Words};
use proofs_host::seats::id;
use proptest::prelude::*;

struct Desk {
    builder: Builder,
    changes: u32,
}

impl Desk {
    fn new(command: &str) -> Self {
        Self {
            builder: Builder::new(command),
            changes: 0,
        }
    }

    fn act(&mut self, laid: &[u8], stood: &mut Option<Stood>, act: Act) -> Result<Done, Refusal> {
        let mut asked = Asked {
            builder: self.builder.actor.person.into(),
            act,
            stood: stood.take(),
            told: vec![],
        };
        loop {
            let step = next(laid, &encode(&asked)).unwrap();
            let answer = match read(&step).unwrap() {
                Next::Over { stood: left, end } => {
                    *stood = Some(left);
                    return end;
                }
                Next::Call { verb, place, args } => self.call_verb(verb, place, args),
                Next::Run(run) => {
                    self.changes += 1;
                    let request = ProcessRequest {
                        worktree: run.worktree,
                        command: run.command,
                        env: run.env,
                        keep: 5,
                        tree: true,
                        owners: false,
                        fenced: true,
                        admit: String::new(),
                        actor: asked.builder.to_hex(),
                    };
                    Ok(sandbox(&serde_json::to_vec(&request).unwrap()))
                }
            };
            asked.told.push(answer);
        }
    }
}

impl CallerPort for Desk {
    fn is_direct(&self) -> bool {
        true
    }
    fn now(&self) -> Moment {
        self.builder.now()
    }
    fn call_verb(&mut self, verb: Name, place: Place, args: Vec<u8>) -> Told {
        let b = &mut self.builder;
        if verb == program::RUN {
            assert_eq!(place, b.assignment.table_place);
            let run: RunArgs = read(&args).unwrap();
            assert_eq!(run.work, b.assignment.work_key);
            assert_eq!(run.command, b.assignment.done_command);
            assert_eq!(run.expect, b.assignment.done_expect);
            let commit = git(&b.assignment.repo_dir, &["rev-parse", "HEAD"]);
            assert!(run.env.contains(&("CHECKED_COMMIT".into(), commit)));
        } else if verb == program::READ {
            assert_eq!(place, b.assignment.table_place);
            assert_eq!(read::<String>(&args).unwrap(), b.assignment.work_key);
        }
        let answer = b.gate(verb.clone(), place, args);
        if answer.is_ok() {
            if verb == program::READ {
                b.vault.ticks(3);
            } else if ![tasks::GET, program::LANDING].contains(&verb) {
                self.changes += 1;
            }
        }
        answer
    }
}

#[test]
fn program_edits_replay_the_batch_and_deletion_without_running_them_again() {
    let mut desk = Desk::new(GREEN);
    let assignment = &mut desk.builder.assignment;
    assignment.writable_files.push("plums".into());
    assignment.allow_new_files = true;
    assignment.allow_delete_files = true;
    let runner = NativeToolRunner::new(assignment.clone()).unwrap();
    let laid = runner.lay(id("turn"), 1);
    let mut stood = None;
    desk.act(&laid, &mut stood, Act::Claim).unwrap();
    for after in [
        r#"{"op":"edit_batch","changes":[{"op":"create_file","path":"plums","content":"1"}]}"#,
        r#"{"op":"delete_file","path":"src/answer.txt"}"#,
    ] {
        let change = Act::Edit(Change {
            before: String::new(),
            after: after.into(),
        });
        let done = desk.act(&laid, &mut stood, change).unwrap();
        assert_eq!(
            done.commit.unwrap(),
            git(&desk.builder.assignment.repo_dir, &["rev-parse", "HEAD"])
        );
    }
    assert_eq!(desk.changes, 3);
    let a = &desk.builder.assignment;
    assert_eq!(git(&a.repo_dir, &["rev-parse", "HEAD^"]), a.base_commit);
    assert_eq!(git(&a.repo_dir, &["ls-files"]), "plums");
}

#[derive(Debug, Default)]
struct Rules {
    claimed: bool,
    edits: u32,
    checking: bool,
    passed: bool,
    handed: bool,
    ended: bool,
}

impl Rules {
    fn allow(&self, act: &Act) -> bool {
        let edited = self.edits > 0;
        !self.ended
            && match act {
                Act::Claim => !self.claimed,
                Act::Plan(_) => self.claimed,
                Act::Edit(_) => self.claimed && !self.checking && !self.passed,
                Act::Check => edited && !self.checking,
                Act::HandIn(_) => self.passed,
                Act::End(_) => self.passed && self.handed,
            }
    }

    fn done(&mut self, act: &Act) {
        match act {
            Act::Claim => self.claimed = true,
            Act::Plan(_) => (),
            Act::Edit(_) => (self.edits, self.handed) = (self.edits + 1, false),
            Act::Check => (self.checking, self.passed) = (true, false),
            Act::HandIn(_) => self.handed = true,
            Act::End(_) => self.ended = true,
        }
    }

    fn act(&self, number: Option<usize>) -> Act {
        let words = Words {
            text: "as it is".into(),
        };
        let on = [self.claimed, self.edits > 0, self.passed, self.handed];
        let on = [0, 2, 3, 4]
            .into_iter()
            .zip(on)
            .find_map(|(act, done)| (!done).then_some(act));
        match number.or(on).unwrap_or(5) {
            0 => Act::Claim,
            1 => Act::Plan(words),
            2 => Act::Edit(Change {
                before: if self.edits == 0 {
                    "change me".into()
                } else {
                    self.edits.to_string()
                },
                after: (self.edits + 1).to_string(),
            }),
            3 => Act::Check,
            4 => Act::HandIn(words),
            _ => Act::End(words),
        }
    }
}

fn a_program() -> impl Strategy<Value = (Vec<Option<usize>>, bool)> {
    let call = prop_oneof![3 => Just(None), 1 => (0..6_usize).prop_map(Some)];
    (prop::collection::vec(call, 0..6), any::<bool>())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn an_act_is_served_where_the_work_allows_it_and_nowhere_else(
        programs in prop::collection::vec(a_program(), 1..7),
    ) {
        // An ignored input controls the next check without dirtying the commit it checks.
        let mut desk = Desk::new("grep -qx green .check-outcome && echo green");
        let b = &mut desk.builder;
        let status = b.assignment.repo_dir.join(".check-outcome");
        fs::write(b.assignment.repo_dir.join(".gitignore"), "/.check-outcome\n").unwrap();
        b.commit_base();
        let mut runner = NativeToolRunner::new(desk.builder.assignment.clone()).unwrap();
        let (mut rules, mut stood) = (Rules::default(), None);
        for (ask, (calls, green)) in (1..).zip(programs) {
            fs::write(&status, if green { "green" } else { "red" }).unwrap();
            let laid = runner.lay(id("turn"), ask);
            // What an earlier program left is in the vault still, and is not this one's.
            for call in calls {
                let act = rules.act(call);
                let (allowed, before) = (rules.allow(&act), desk.changes);
                let end = desk.act(&laid, &mut stood, act.clone());
                prop_assert_eq!(end.is_ok(), allowed, "{:?}: {:?} of {:?}", end, act, rules);
                if allowed {
                    rules.done(&act);
                } else {
                    prop_assert_eq!(desk.changes, before, "{:?} of {:?}", act, rules);
                }
            }
            runner.take_over(id("turn"), ask, stood.clone()).expect("the work reads");
            let ended = runner.ended();
            prop_assert_eq!(ended.is_some(), rules.ended);
            if let Some((_, checked, handed)) = ended {
                let b = &mut desk.builder;
                let head = git(&b.assignment.repo_dir, &["rev-parse", "HEAD"]);
                let row: LandingSeen = b.vault.owner(program::LANDING, &b.assignment.work_key, b.assignment.table_place);
                prop_assert_eq!(&row.head, &head);
                prop_assert_eq!(handed.commit.as_ref(), Some(&head));
                prop_assert_eq!(checked.commit.as_ref(), Some(&head));
                prop_assert_eq!(checked.check_passed, Some(true));
                break;
            }
            let followed = runner.follow_check(&mut desk);
            prop_assert_eq!(followed.is_some(), rules.checking);
            if let Some(checked) = followed {
                prop_assert_eq!(checked.expect("a run that ended").ok, green);
                (rules.checking, rules.passed) = (false, green);
            }
        }
    }
}
