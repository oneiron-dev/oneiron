//! A run is its starter's and the Owner's: each of the eight verbs on another person's run opens by a key of its own.
//! And a start or a discard that waits for a yes in the middle goes on by that yes only while it still may.

#[allow(dead_code)]
#[rustfmt::skip]
#[path = "model_training/base.rs"]
mod base;
#[allow(dead_code)]
#[rustfmt::skip]
#[path = "model_training/connector.rs"]
mod connector;
#[rustfmt::skip]
#[path = "model_training/harness.rs"]
mod harness;

use connector::{Faults, connector};
use core_gate::core_body::part_b::grant;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, owner_open_key, powers, roles};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{BlobHash, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin,
};
use core_vault::log::log_place;
use harness::home;
use pack_model_training::forms::{self, *};
use pack_model_training::{TrainBody, body, declaration, gpu as orders, verbs, words};
use proofs_host::openings::{Openings, at, plain};
use proofs_host::{Build, LetIn, Vault, calling_pack, decode, refused, setting_key_power};
use std::cell::OnceCell;
use std::rc::Rc;

/// What a person's start, take, give-up and discard reach beside the verbs themselves.
const BESIDE: [Name; 8] = [
    verbs::READ,
    verbs::PIN_DISPATCH,
    verbs::MARK_DISCARDING,
    powers::READ,
    powers::DELETE,
    orders::WORKLOAD_PIN,
    orders::ORDER_READ,
    orders::ORDER_CANCEL,
];

/// The person who starts the runs, the rows they are cut from, and the base they start from.
struct Runs {
    starter: LetIn,
    rows: Vec<RowKey>,
    base: CheckpointPin,
}

impl Runs {
    fn new(v: &mut Vault, starter: LetIn) -> Runs {
        let rows = (0..12).map(|i| harness::note(v, Some(starter.key), &format!("line {i}")));
        Runs {
            starter,
            rows: rows.collect(),
            base: base::kept_base(v),
        }
    }

    fn prepared(&self, v: &mut Vault) -> Id {
        let prepare = PrepareArgs {
            seat: Seat::Role {
                role: "chat".into(),
            },
            rows: self.rows.clone(),
            held_out_permille: 300,
        };
        let key = Some(self.starter.key);
        v.done_by::<_, Prepared>(key, verbs::PREPARE, &prepare, home())
            .run
    }

    fn writes(&self) -> Vec<(FileKind, String)> {
        vec![
            (FileKind::Weights, "model.safetensors".into()),
            (FileKind::Tokenizer, "tokenizer.json".into()),
        ]
    }

    fn here(&self, run: Id) -> StartArgs {
        StartArgs {
            run,
            base: self.base.clone(),
            recipe: "small".into(),
            request: gpu::Request {
                threads: 1,
                memory_mib: 512,
                disk_mib: 100,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            writes: self.writes(),
        }
    }

    fn outside(&self, run: Id) -> StartOutsideArgs {
        let case = ProbeCase {
            id: "probe-1".into(),
            input: BlobHash::of(b"probe"),
        };
        StartOutsideArgs {
            run,
            base: self.base.clone(),
            recipe: "small".into(),
            filler: connector::PACK,
            probes: ProbePlan {
                harness: "probe@1".into(),
                settings: vec![],
                cases: vec![case],
            },
            writes: self.writes(),
        }
    }
}

/// The run's state as the Owner reads it; `None` when it is gone.
fn state(v: &mut Vault, run: Id) -> Option<RunState> {
    match v.owner_answer(verbs::READ, &RunRef { run }, home()) {
        CallAnswer::Done { output, .. } => Some(decode::<RunSeen>(&output).row.state),
        gone => {
            assert_eq!(refused(gone).word, words::NO_SUCH_RUN);
            None
        }
    }
}

#[test]
fn owner_key_training() {
    let runs = Rc::new(OnceCell::<Runs>::new());
    let of = |make: fn(&Runs, &mut Vault) -> ActInput| {
        let runs = runs.clone();
        move |v: &mut Vault, _: u32| make(runs.get().unwrap(), v)
    };
    let prepared = |runs: &Runs, v: &mut Vault| {
        let run = runs.prepared(v);
        plain(&RunRef { run })
    };
    let ended = |state: RunState| {
        move |v: &mut Vault, frame: &ActInput, output: &[u8]| {
            let ended: RunOutcome = decode(output);
            assert_eq!(ended.state, state);
            let RunRef { run } = decode(&frame.args);
            let gone = state == RunState::Discarded;
            assert_eq!(self::state(v, run), (!gone).then(|| state.clone()));
        }
    };
    let made = runs.clone();
    let (shop, service) = connector(Faults {
        refused_after_train: true,
        ..Faults::default()
    });
    Openings::of(declaration(), body())
        .beside(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .beside(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .beside(shop, service)
        .prepared(move |v| {
            v.never_ask_for(classes::OUTBOUND_SEND);
            v.never_ask_for(classes::DELETE_ITEMS);
            // the starter may place no order: their start here stops when it is pinned
            let starter = v.let_in("Cedar", None);
            let own = [
                proofs_test_client::verbs::PUT,
                verbs::PREPARE,
                verbs::START,
                verbs::START_OUTSIDE,
                verbs::PIN_DISPATCH,
                orders::WORKLOAD_PIN,
                powers::READ,
            ];
            v.give(Holder::person(starter.person), None, &own, Reach::Vault);
            assert!(made.set(Runs::new(v, starter)).is_ok());
        })
        .ordinary(&BESIDE, home())
        .verb(verbs::READ, words::NO_SUCH_RUN, of(prepared))
        .open(|_, frame, output| {
            let seen: RunSeen = decode(output);
            assert_eq!(seen.run, decode::<RunRef>(&frame.args).run);
        })
        .reads(
            verbs::LIST,
            of(|runs, v| {
                runs.prepared(v);
                plain(&())
            }),
            |_, _, output| assert!(decode::<forms::Runs>(output).runs.is_empty()),
        )
        .open(|_, _, output| assert!(!decode::<forms::Runs>(output).runs.is_empty()))
        .verb(
            verbs::START,
            words::NO_SUCH_RUN,
            of(|runs, v| {
                let run = runs.prepared(v);
                plain(&runs.here(run))
            }),
        )
        // an order at gpu-jobs is under its placer's name, so a start here is the starter's alone
        .refused_past_it(words::DISPATCH_NOT_SETTLED)
        .verb(
            verbs::START_OUTSIDE,
            words::NO_SUCH_RUN,
            // the service took the run and the line dropped: sent again, it is settled, whoever sends it
            of(|runs, v| {
                let args = runs.outside(runs.prepared(v));
                refused(v.owner_answer(verbs::START_OUTSIDE, &args, home()));
                plain(&args)
            }),
        )
        .open(|_, frame, output| {
            let key = decode::<StartOutsideArgs>(&frame.args).run;
            assert_eq!(
                decode::<RunOutcome>(output).state,
                RunState::SentOut { key }
            );
        })
        .verb(verbs::CANCEL, words::NO_SUCH_RUN, of(prepared))
        .open(ended(RunState::Cancelled))
        .verb(
            verbs::TAKE,
            words::NO_SUCH_RUN,
            of(|runs, v| {
                let run = runs.prepared(v);
                let args = runs.outside(run);
                refused(v.owner_answer(verbs::START_OUTSIDE, &args, home()));
                let _: RunOutcome = v.owner(verbs::START_OUTSIDE, &args, home());
                plain(&RunRef { run })
            }),
        )
        .open(ended(RunState::KeptUnproved))
        .verb(
            verbs::GIVE_UP,
            words::NO_SUCH_RUN,
            of(|runs, v| {
                let run = runs.prepared(v);
                let key = Some(runs.starter.key);
                let stopped = v.call(key, verbs::START, plain(&runs.here(run)), home());
                assert_eq!(refused(stopped).word, words::ORDER_REFUSED);
                assert!(matches!(state(v, run), Some(RunState::Dispatching { .. })));
                plain(&RunRef { run })
            }),
        )
        .open(ended(RunState::GivenUp {
            why: words::GIVEN_UP,
        }))
        .verb(verbs::DISCARD, words::NO_SUCH_RUN, of(prepared))
        .open(ended(RunState::Discarded))
        .hold();
}

/// The pack's body, which tries at each inner step what is not its step: another person, place or run, and the
/// same step a second time.
struct Tried(TrainBody);

impl CompiledBody for Tried {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn select_power(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        pick: &dyn core_pack_api::PowerSelect,
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        self.0.select_power(name, cx, view, input, pick)
    }
    fn reads_input(&self, name: &Name, input: &[u8]) -> bool {
        self.0.reads_input(name, input)
    }
    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(name, cx, view, point)
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let inner = [verbs::PIN_DISPATCH, verbs::MARK_DISCARDING].contains(name);
        let ours = inner && core.calling_pack() == Some(pack_model_training::PACK);
        let not_it = |cx: &ActContext, input: &[u8]| {
            let answer = self.0.call(name, cx, view, input, core);
            assert_eq!(answer.unwrap_err().word, words::NO_SUCH_RUN);
        };
        if ours {
            let other = harness::elsewhere().world;
            let person = Holder::person(other);
            not_it(
                &ActContext {
                    actor: person,
                    ..cx.clone()
                },
                input,
            );
            not_it(
                &ActContext {
                    place: harness::elsewhere(),
                    ..cx.clone()
                },
                input,
            );
            // the run is the first word of either step's arguments
            let mut frame: ActInput = decode(input);
            let run = plain(&RunRef { run: other }).args;
            frame.args[..run.len()].copy_from_slice(&run);
            not_it(cx, &frame.encode());
        }
        let answer = self.0.call(name, cx, view, input, core);
        if ours && answer.is_ok() {
            not_it(cx, input);
        }
        answer
    }
}

/// A vault that asks before each inner step of a start or a discard: the runs, and a person whom nothing is opened to.
fn asking() -> (Vault, Runs, LetIn) {
    let (relay, relay_body) =
        calling_pack::calling_any([verbs::PIN_DISPATCH, verbs::MARK_DISCARDING]);
    let (shop, service) = connector(Faults::default());
    let client = proofs_test_client::declaration();
    let mut v = Vault::open(
        Build::default()
            .with_pack(client.clone(), proofs_test_client::body())
            .with_pack(declaration(), Tried(body()))
            .with_pack(shop.clone(), service)
            .with_pack(relay.clone(), relay_body),
    );
    for pack in [client, declaration(), shop, relay] {
        v.install(&pack);
    }
    v.never_ask_for(classes::OUTBOUND_SEND);
    v.never_ask_for(classes::DELETE_ITEMS);
    let [starter, delegate] = ["Linden", "Birch"].map(|name| {
        let person = v.let_in(name, None);
        let holder = Holder::person(person.person);
        // a role's reversible work goes with no ask; the inner steps stand on no role, and wait
        let outer = [
            proofs_test_client::verbs::PUT,
            verbs::PREPARE,
            verbs::START_OUTSIDE,
            verbs::DISCARD,
            powers::READ,
            powers::DELETE,
        ];
        v.give(holder, Some(roles::MEMBER), &outer, Reach::Vault);
        let inner = [verbs::PIN_DISPATCH, verbs::MARK_DISCARDING];
        v.give(holder, None, &inner, Reach::Vault);
        person
    });
    let runs = Runs::new(&mut v, starter);
    (v, runs, delegate)
}

/// `who` starts or discards `run`, which waits before anything is written; then the vault is opened again: nothing
/// of the wait is kept in the program.
fn waits(v: &mut Vault, runs: &Runs, who: LetIn, verb: &Name, run: Id) {
    let frame = if *verb == verbs::DISCARD {
        plain(&RunRef { run })
    } else {
        plain(&runs.outside(run))
    };
    let answer = v.call(Some(who.key), verb.clone(), frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    assert_eq!(state(v, run), Some(RunState::Prepared));
    v.reopen();
}

/// Every yes, and the yeses that those lead to: what the act came to.
fn all_said_yes(v: &mut Vault, run: Id) -> Option<RunState> {
    for _ in 0..2 {
        assert_eq!(v.confirm_every_open_ask().1, []);
    }
    state(v, run)
}

fn make_owner(v: &mut Vault, person: LetIn) {
    let holder = Holder::person(person.person);
    let made = v.owner_answer(grant::MAKE_OWNER, &holder, log_place());
    v.done_or_confirmed(made, &grant::MAKE_OWNER);
}

#[test]
fn held_mark_discarding_succeeds_for_starter_owner_and_delegates_across_reopen() {
    let (mut v, runs, delegate) = asking();
    let (discard, key) = (
        verbs::DISCARD,
        core_pack_api::act_power_name(verbs::DISCARD.as_str()).unwrap(),
    );
    let run = runs.prepared(&mut v);
    waits(&mut v, &runs, runs.starter, &discard, run);
    assert_eq!(all_said_yes(&mut v, run), None);
    let run = runs.prepared(&mut v);
    let holder = Holder::person(delegate.person);
    let opening = [key.clone()];
    let grant = v.grant(holder, None, &opening, Reach::Vault);
    waits(&mut v, &runs, delegate, &discard, run);
    assert_eq!(all_said_yes(&mut v, run), None);
    // Under PE-3, a non-owner-grade key enrolled before `make_owner` never becomes owner-grade, so
    // taking back its explicit opening mid-wait refuses on resume; an owner-grade second Owner's
    // wait still succeeds when its explicit opening is taken back mid-wait.
    let run = runs.prepared(&mut v);
    waits(&mut v, &runs, delegate, &discard, run);
    make_owner(&mut v, delegate);
    v.take_back(grant);
    let (_, refusals) = v.confirm_every_open_ask();
    assert!(
        refusals
            .iter()
            .any(|r| r.word == core_grant::words::MISSING_POWER || r.word == words::NO_SUCH_RUN),
        "{refusals:?}"
    );
    assert_eq!(state(&mut v, run), Some(RunState::Prepared));

    let owner = v.let_in_owner("Alder");
    v.always_ask_for_reversible_work_of(owner.person);
    let owner_grant = v.grant(Holder::person(owner.person), None, &opening, Reach::Vault);
    let run = runs.prepared(&mut v);
    waits(&mut v, &runs, owner, &discard, run);
    v.take_back(owner_grant);
    assert_eq!(all_said_yes(&mut v, run), None);
}

/// A start reads the parts of the set, which are sealed from everyone but the starter and the Owners.
#[test]
fn held_pin_dispatch_succeeds_for_owner_delegates_and_child_process_restart() {
    let (mut v, runs, _) = asking();
    let owner = v.let_in_owner("Alder");
    v.always_ask_for_reversible_work_of(owner.person);
    for who in [runs.starter, owner] {
        let run = runs.prepared(&mut v);
        waits(&mut v, &runs, who, &verbs::START_OUTSIDE, run);
        let sent = RunState::SentOut { key: run };
        assert_eq!(all_said_yes(&mut v, run), Some(sent));
    }
}

#[test]
fn held_continuation_refuses_when_opening_revoked_or_part_gone_mid_hold() {
    let (mut v, runs, delegate) = asking();
    let ends = |v: &mut Vault, run, word| {
        let (_, refusals) = v.confirm_every_open_ask();
        assert!(refusals.iter().any(|r| r.word == word), "{refusals:?}");
        assert_eq!(state(v, run), Some(RunState::Prepared));
    };
    let verb = verbs::DISCARD;
    let power = core_pack_api::act_power_name(verb.as_str()).unwrap();
    let run = runs.prepared(&mut v);
    let opening = [power.clone()];
    let holder = Holder::person(delegate.person);
    let grant = v.grant(holder, None, &opening, Reach::Vault);
    waits(&mut v, &runs, delegate, &verb, run);
    v.take_back(grant);
    ends(&mut v, run, core_grant::words::MISSING_POWER);
    // Role-level grant.set_power turned on and then off mid-hold:
    v.grant(holder, Some(roles::MEMBER), &[], Reach::Vault);
    v.set_role_power(&verb, roles::MEMBER, Reach::Vault, true);
    waits(&mut v, &runs, delegate, &verb, run);
    v.set_role_power(&verb, roles::MEMBER, Reach::Vault, false);
    ends(&mut v, run, core_grant::words::MISSING_POWER);
    // a part of the set is deleted under the starter's wait: the Owner discards the rest
    let run = runs.prepared(&mut v);
    let seen: RunSeen = v.owner(verbs::READ, &RunRef { run }, home());
    waits(&mut v, &runs, runs.starter, &verbs::DISCARD, run);
    let part = record_key(RecordId(seen.row.sets[0]));
    let deleted = v.owner_frame(powers::DELETE, at(home(), &part), home());
    v.done_or_confirmed(deleted, &powers::DELETE);
    ends(&mut v, run, words::PART_GONE);
    let _: RunOutcome = v.owner(verbs::DISCARD, &RunRef { run }, home());
    assert_eq!(state(&mut v, run), None);
}

#[test]
fn multiple_held_continuations_and_security_boundaries() {
    let (mut v, runs, _) = asking();
    let (sent, gone) = (runs.prepared(&mut v), runs.prepared(&mut v));
    let starter = runs.starter;
    waits(&mut v, &runs, starter, &verbs::START_OUTSIDE, sent);
    waits(&mut v, &runs, starter, &verbs::DISCARD, gone);
    // an inner step is no verb of anybody's: not called directly, not through another pack
    let step = plain(&RunRef { run: gone });
    let direct = v.owner_frame(verbs::MARK_DISCARDING, step.clone(), home());
    assert_eq!(refused(direct).word, words::NO_SUCH_ENTRY);
    let relayed = plain(&());
    let relayed = ActInput {
        args: calling_pack::args_for(&verbs::MARK_DISCARDING, &step),
        ..relayed
    };
    let relayed = v.owner_frame(calling_pack::CALL, relayed, home());
    let called: calling_pack::Called = decode(&v.settled(relayed).unwrap().0);
    assert_eq!(called.refused.as_deref(), Some(words::NO_SUCH_RUN.as_str()));
    assert_eq!(state(&mut v, gone), Some(RunState::Prepared));
    // each yes goes to its own
    let (_, refusals) = v.confirm_every_open_ask();
    assert_eq!(refusals, []);
    assert_eq!(state(&mut v, sent), Some(RunState::SentOut { key: sent }));
    assert_eq!(state(&mut v, gone), None);
}
