use crate::base;
use crate::connector::{Reply, connector};
use crate::harness::{self, home};
use core_gate::core_body::part_b::grant;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActContext, ActInput, CompiledBody};
use core_vault::log::log_place;
use pack_model_training::forms::{self, *};
use pack_model_training::{body, declaration, gpu as orders, verbs, words};
use proofs_host::openings::{Openings, at, overlaid, plain};
use proofs_host::{LetIn, Vault, calling_pack, decode, refused};
use std::cell::OnceCell;
use std::rc::Rc;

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

struct Runs {
    starter: LetIn,
    rows: Vec<RowKey>,
    base: CheckpointPin,
}

impl Runs {
    fn new(v: &mut Vault, starter: LetIn) -> Runs {
        harness::confirm_rights(v);
        let rows = (0..12).map(|i| harness::note(v, Some(starter.key), &format!("line {i}")));
        Runs { starter, rows: rows.collect(), base: base::kept_base(v) }
    }

    fn prepared(&self, v: &mut Vault) -> Id {
        let prepare = harness::cut_of(self.rows.clone(), 300);
        let key = Some(self.starter.key);
        v.done_by::<_, Prepared>(key, verbs::PREPARE, &prepare, home()).run
    }

    fn here(&self, run: Id) -> StartArgs {
        StartArgs {
            run,
            base: self.base.clone(),
            recipe: "small".into(),
            request: gpu::Request { threads: 1, memory_mib: 512, disk_mib: 100, ..gpu::Request::default() },
            writes: crate::take::service_writes(),
        }
    }

    fn outside(&self, run: Id) -> StartOutsideArgs {
        crate::take::outside(run, &self.base)
    }
}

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
    let (shop, service) = connector(Reply::LostAcknowledgement);
    Openings::of(declaration(), body())
        .beside(proofs_test_client::declaration(), proofs_test_client::body())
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
            assert_eq!(decode::<RunOutcome>(output).state, RunState::SentOut { key });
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
        .open(ended(RunState::GivenUp { why: words::GIVEN_UP }))
        .verb(verbs::DISCARD, words::NO_SUCH_RUN, of(prepared))
        .open(ended(RunState::Discarded))
        .hold();
}

fn asking() -> (Vault, Runs, LetIn) {
    let (relay, relay_body) = calling_pack::calling_any([verbs::PIN_DISPATCH, verbs::MARK_DISCARDING]);
    let (shop, service) = connector(Reply::Normal);
    let train = overlaid(&declaration(), body(), |training, name, cx, view, input, core| {
        if ![verbs::PIN_DISPATCH, verbs::MARK_DISCARDING].contains(name)
            || core.calling_pack() != Some(pack_model_training::PACK)
        {
            return None;
        }
        let denied = |cx: &ActContext, input: &[u8]| {
            let answer = training.call(name, cx, view, input, core);
            assert_eq!(answer.unwrap_err().word, words::NO_SUCH_RUN);
        };
        let other = harness::elsewhere().world;
        let person = Holder::person(other);
        denied(&ActContext { actor: person, ..cx.clone() }, input);
        denied(&ActContext { for_whom: person, ..cx.clone() }, input);
        denied(&ActContext { place: harness::elsewhere(), ..cx.clone() }, input);
        // Both continuation forms start with the run id.
        let mut frame: ActInput = decode(input);
        let run = plain(&RunRef { run: other }).args;
        frame.args[..run.len()].copy_from_slice(&run);
        denied(cx, &frame.encode());
        let answer = training.call(name, cx, view, input, core);
        if answer.is_ok() {
            denied(cx, input);
        }
        Some(answer)
    });
    let build = harness::with_jobs()
        .with_pack(declaration(), train)
        .with_pack(shop, service)
        .with_pack(relay, relay_body);
    let mut v = harness::installed(build);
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

fn waits(v: &mut Vault, runs: &Runs, who: LetIn, verb: &Name, run: Id) {
    let frame = if *verb == verbs::DISCARD { plain(&RunRef { run }) } else { plain(&runs.outside(run)) };
    let answer = v.call(Some(who.key), verb.clone(), frame, home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "{answer:?}");
    assert_eq!(state(v, run), Some(RunState::Prepared));
    v.reopen();
}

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
    let (discard, key) = (verbs::DISCARD, core_pack_api::act_power_name(verbs::DISCARD.as_str()).unwrap());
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
        refusals.iter().any(|r| r.word == core_grant::words::MISSING_POWER || r.word == words::NO_SUCH_RUN),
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
    let relayed = ActInput { args: calling_pack::args_for(&verbs::MARK_DISCARDING, &step), ..relayed };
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
