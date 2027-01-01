//! H0: a metered hold of the issuer carries one create of a provider's box, from the reservation to the invoice, and
//! nothing else makes one leave.

use crate::calling_pack::{CallingBody, caller};
use crate::far::Far;
use crate::payer::{AGREE, NO_HOLD, Payer, UNHELD};
use core_gate::meter::{Admission, End, Mode, Quote, Reading, Stage};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_line::{HeldFor, HoldRequest, HoldStage, IssuerRequest};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::{Moment, Place};
use forms_compute::kit::idem;
use forms_compute::names::{PACK_COMPUTE, data, op, unit};
use forms_compute::rent::{
    LookUp, LookupReply, QuoteAsk, QuoteReply, RentState, RequestCtx, Up, UpOutcome, UpTold,
};
use forms_compute::{
    Arch, BillUnit, BillUnitClass, CodeTrust, ComputeSpec, FundingTier, IsolationTier,
    NetworkEgress, Os, Preemptible, SpecExt, V1, WorkloadKind, encode, read_whole,
};
use pack_provider_standin::forms::{AccountSeen, ConnectArgs};
use pack_provider_standin::{PACK, body, declaration, verbs, wire, words};
use proofs_host::models::id;
use proofs_host::{Build, LineId, Unit, UnitClass, Vault};

const WORKSPACE: &str = "ws-a";
const LOGIN: &[u8] = b"stand-in-key-0001";
const RUN_MS: u64 = 600_000;
const METER_CONFLICT: &str = "gate.meter_conflict";

fn home() -> Place {
    Place::whole_world(id("home"))
}

fn credit() -> Unit {
    Unit::new(UnitClass::Credit, unit::USD_MICRO)
}

/// The vault of the issuer: the payer, another pack that calls the port, the provider and one line of credit.
struct Bench {
    v: Vault,
    far: Far,
    payer: Payer,
    ctx: RequestCtx,
    line: LineId,
}

/// One create under its reservation.
struct Paid {
    answer: CallAnswer,
    admission: Admission,
}

/// The call of a create and the effect it asks for: two ids, and neither stands for the other.
fn ids(name: &str) -> (CallId, Id) {
    (CallId(id(&format!("the call of {name}"))), id(name))
}

fn refused(answer: &CallAnswer) -> Option<&str> {
    match answer {
        CallAnswer::Refused { refusal, .. } => Some(refusal.word.as_str()),
        _ => None,
    }
}

impl Bench {
    fn new() -> Bench {
        let (far, payer, another) = (Far::start(), Payer::new(), CallingBody::another());
        let build = Build::default()
            .with_pack(payer.0.declaration.clone(), payer.clone())
            .with_pack(another.declaration.clone(), another.clone())
            .with_pack(declaration(), body())
            .reaching(wire::HOST, &far.service);
        let mut v = Vault::open(build);
        for pack in [&payer.0.declaration, &another.declaration, &declaration()] {
            v.install(pack);
        }
        for class in [classes::REVERSIBLE_WORK, classes::OUTBOUND_SEND] {
            v.never_ask_for(class);
        }
        let account = body::account_id(WORKSPACE);
        let uses = [verbs::QUOTE, verbs::UP, verbs::LOOK_UP];
        let login = v.keep_login(account, wire::HOST, &uses, LOGIN);
        let connect = ConnectArgs {
            v: V1,
            workspace: WORKSPACE.into(),
            login,
        };
        let seen: AccountSeen = v.owner(verbs::ACCOUNT_CONNECT, &connect, home());
        let ctx = RequestCtx {
            v: V1,
            place: home(),
            provider: PACK,
            account,
            workspace: account,
            project: account,
            binding_commit: seen.binding_commit,
            scope: id("the scope of this vault"),
        };
        let owner = v.owner_person();
        let line = v.open_line_with_cap(owner, credit(), home(), 1_000_000);
        Bench {
            v,
            far,
            payer,
            ctx,
            line,
        }
    }

    fn ticks(&mut self) {
        self.far.held().now = self.v.now();
        self.v.ticks(4);
        self.far.held().now = self.v.now();
    }

    fn ask(&mut self, verb: Name, args: Vec<u8>) -> CallAnswer {
        self.far.held().now = self.v.now();
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        self.v.owner_frame(verb, frame, home())
    }

    fn output(&mut self, operation: Name, args: Vec<u8>) -> Vec<u8> {
        let verb = caller(&PACK_COMPUTE, &operation);
        proofs_host::done(self.ask(verb, args), &operation).0
    }

    /// The exact create of the service's one offer, for the act `effect`, agreed to by the payer.
    fn agreed(&mut self, effect: Id) -> Up {
        let spec = ComputeSpec {
            resources: pack_gpu_jobs::forms::Request {
                threads: 2,
                memory_mib: 2_048,
                disk_mib: 4_096,
                ..Default::default()
            },
            ext: SpecExt {
                isolation_tier: IsolationTier::MicroVm,
                preemptible: Preemptible::Forbidden,
                cold_start_ms_max: None,
                network_egress: NetworkEgress::None,
                workload_kind: WorkloadKind::BatchJob,
                arch: Arch::X86_64,
                os: Os::Linux,
                image: String::new(),
                volume_mounts: Vec::new(),
                scratch_mib: 1_024,
                data_class: data::PUBLIC,
                run_ms: RUN_MS,
                keep_ms: 0,
                ready_by: None,
                deadline: Moment(self.v.now() + 10 * RUN_MS),
            },
        };
        let ask = QuoteAsk {
            v: V1,
            ctx: self.ctx.clone(),
            spec,
            trust: CodeTrust::Own,
            class: String::new(),
            region: String::new(),
            unit: BillUnit {
                class: BillUnitClass::Credit,
                name: unit::USD_MICRO,
            },
            funding: FundingTier::FreeLocal,
            offers_max: 1,
        };
        let reply: QuoteReply = read_whole(&self.output(op::QUOTE, encode(&ask))).unwrap();
        let up = Up {
            v: V1,
            ctx: self.ctx.clone(),
            create_key: idem::create_key(&effect),
            effect,
            offer: reply.offers.into_iter().next().expect("an offer"),
            spec: ask.spec,
            link: Vec::new(),
        };
        proofs_host::done(self.ask(AGREE, encode(&up)), &AGREE);
        up
    }

    /// The frame of the paid act: the line that pays and the most it pays.
    fn paying(&self, ask: &Up) -> ActInput {
        ActInput {
            args: encode(ask),
            payer: Some(self.line.0),
            amount: Some(ask.offer.maximum),
            ..ActInput::default()
        }
    }

    /// The issuer's reservation of the whole maximum, and the act under it.
    fn paid(&mut self, call: CallId, ask: &Up, frame: ActInput) -> Result<Paid, String> {
        self.far.held().now = self.v.now();
        let (line, maximum) = (self.line, ask.offer.maximum);
        self.v.with_gate(|gate, times| {
            let paying = core_line::read_line(&gate.store_snapshot(), &line).unwrap();
            let request = CallReq {
                call,
                verb: caller(&PACK_COMPUTE, &op::UP),
                input: frame.encode(),
                presented: gate.present_signing_key(call, times).unwrap(),
                for_whom: None,
                place: paying.place,
            };
            let quote = Quote {
                request: IssuerRequest {
                    issuer: paying.issuer,
                    generation: paying.generation,
                    hold: HoldRequest {
                        line,
                        amount: maximum,
                        unit: credit(),
                        held_for: HeldFor::Act(call.0),
                    },
                },
                effect: ask.effect,
                client: paying.issuer,
                person: paying.payer,
                provider: PACK.to_string(),
                account: WORKSPACE.into(),
                parents: Vec::new(),
                mode: Mode::Measured,
                quantum_ms: 1_000,
                units: 1,
                restrictions: Vec::new(),
            };
            let admission = gate
                .reserve_metered(&request, &quote, times)
                .map_err(|refusal| refusal.word.to_string())?;
            let answer = gate.call_metered(request, &quote, &admission, times);
            Ok(Paid { answer, admission })
        })
    }

    fn create(&mut self, name: &str) -> (Up, Paid) {
        let (call, effect) = ids(name);
        let ask = self.agreed(effect);
        let paid = self.paid(call, &ask, self.paying(&ask)).unwrap();
        (ask, paid)
    }

    fn reading(&mut self, paid: &Paid) -> Reading {
        let effect = paid.admission.lease.effect;
        let read = self
            .v
            .with_gate(|gate, times| gate.read_metered(effect, times));
        read.unwrap().expect("the meter of the create")
    }

    fn finish(&mut self, paid: &Paid, end: &End) -> Result<Id, String> {
        let lease = &paid.admission.lease;
        let done = self
            .v
            .with_gate(|gate, times| gate.finish_metered(lease, end, times));
        done.map(|receipt| receipt.id.0)
            .map_err(|refusal| refusal.word.to_string())
    }

    fn look_up(&mut self, ask: &Up) -> RentState {
        let ask = LookUp {
            v: V1,
            ctx: self.ctx.clone(),
            create_key: ask.create_key,
            op_id: None,
            resource: None,
            up_told: None,
        };
        let reply: LookupReply = read_whole(&self.output(op::LOOK_UP, encode(&ask))).unwrap();
        reply.state
    }

    fn told(&self) -> Vec<UpTold> {
        self.payer.0.heard.lock().unwrap().ups.clone()
    }

    /// Creates that arrived, and creates that were taken.
    fn creates(&self) -> (usize, usize) {
        (self.far.creates_asked(), self.far.held().made.len())
    }
}

/// The ends of a create that both name one exact invoice.
fn invoice(name: &str, amount: u64) -> End {
    End::Invoiced {
        evidence: id(name),
        amount,
    }
}

#[test]
fn a_metered_hold_makes_one_box_and_pays_its_exact_invoice() {
    let mut b = Bench::new();
    let (ask, paid) = b.create("a paid create");
    let maximum = ask.offer.maximum;
    assert_eq!(maximum, 17_442);
    let (output, _) = proofs_host::done(paid.answer.clone(), &op::UP);
    assert_eq!(state_said(&output), RentState::Requested);
    // Journalled with the act, and not sent inside it.
    assert_eq!(b.creates(), (0, 0));
    let intended = b.reading(&paid);
    assert_eq!(
        (intended.stage, intended.intents.len()),
        (Stage::Intended, 1)
    );
    assert_eq!((intended.count.held, intended.count.spent), (maximum, 0));

    b.ticks();
    assert_eq!(b.creates(), (1, 1));
    let told = b.told();
    assert_eq!(told.len(), 1);
    assert_eq!(
        (told[0].effect, told[0].create_key, told[0].outcome),
        (ask.effect, ask.create_key, UpOutcome::Sent)
    );
    assert_eq!(told[0].resource.as_ref().unwrap().id, "box-0");
    assert_eq!(b.reading(&paid).stage, Stage::Accepted);

    // More than was held is no invoice of it; the exact one is paid and the rest of the hold is free again.
    let over = b.finish(&paid, &invoice("too much", maximum + 1));
    assert_eq!(over, Err("gate.meter_invalid_end".into()));
    let end = invoice("the invoice", 1_234);
    let receipt = b.finish(&paid, &end).unwrap();
    let closed = b.reading(&paid);
    assert_eq!(
        (closed.stage, closed.hold.stage, closed.hold.charged),
        (Stage::Settled, HoldStage::Spent, 1_234)
    );
    assert_eq!((closed.count.held, closed.count.spent), (0, 1_234));

    // The same end again is the same end, and another one is none.
    assert_eq!(b.finish(&paid, &end), Ok(receipt));
    let other = b.finish(&paid, &invoice("another invoice", 1_235));
    assert_eq!(other, Err(METER_CONFLICT.into()));
    b.ticks();
    assert_eq!(b.reading(&paid).count, closed.count);
    assert_eq!(b.creates(), (1, 1));
}

fn state_said(output: &[u8]) -> RentState {
    forms_compute::read_exact(output).unwrap()
}

#[test]
fn a_create_with_no_metered_hold_never_leaves() {
    let mut b = Bench::new();
    let ask = b.agreed(id("a raw call"));
    let up = caller(&PACK_COMPUTE, &op::UP);

    // With no frame of money, and with a frame that makes an ordinary hold: neither is metered.
    let bare = b.ask(up.clone(), encode(&ask));
    assert_eq!(refused(&bare), Some("pack.input_frame"), "{bare:?}");
    let frame = b.paying(&ask);
    let ordinary = b.v.owner_frame(up, frame, home());
    assert_eq!(refused(&ordinary), Some(NO_HOLD.as_str()), "{ordinary:?}");

    // A reservation that the act's own frame does not say: another unit's line, another line, another amount.
    let owner = b.v.owner_person();
    let cents = Unit::new(UnitClass::Credit, Name::new("compute.credit.other"));
    let (line, kept) = (
        b.v.open_line_with_cap(owner, cents, home(), 1_000_000),
        b.line,
    );
    for (name, reserve_on, frame_on, less, word) in [
        ("wrong unit", line, line, 0, "gate.meter_unavailable"),
        ("wrong line", kept, line, 0, METER_CONFLICT),
        ("wrong amount", kept, kept, 1, METER_CONFLICT),
    ] {
        let (call, effect) = ids(name);
        let ask = b.agreed(effect);
        let mut frame = b.paying(&ask);
        frame.payer = Some(frame_on.0);
        frame.amount = Some(ask.offer.maximum - less);
        b.line = reserve_on;
        let paid = b.paid(call, &ask, frame);
        b.line = kept;
        let stopped = paid.map_or_else(Some, |paid| refused(&paid.answer).map(str::to_owned));
        assert_eq!(stopped.as_deref(), Some(word), "{name}");
    }
    b.ticks();
    assert_eq!(b.creates(), (0, 0));
    assert!(b.told().is_empty());
}

/// The control of the proofs above: the same create, journalled by an act that no hold stands for. It waits in the
/// journal as a paid one does, and the send itself stops it.
#[test]
fn a_journalled_create_that_no_hold_stands_for_stops_at_its_send() {
    let mut b = Bench::new();
    let ask = b.agreed(id("an unheld create"));
    let (output, _) = proofs_host::done(b.ask(UNHELD, encode(&ask)), &UNHELD);
    assert_eq!(state_said(&output), RentState::Requested);
    assert!(b.told().is_empty());
    b.ticks();
    assert_eq!(b.creates(), (0, 0));
    let told = b.told();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        (told[0].effect, told[0].outcome),
        (ask.effect, UpOutcome::DefinitelyUnsent)
    );
    assert_eq!(b.look_up(&ask), RentState::NeverCreated);
    let none =
        b.v.with_gate(|gate, times| gate.read_metered(ask.effect, times));
    assert!(none.unwrap().is_none());
}

#[test]
fn a_create_bound_to_a_row_that_changed_does_not_leave() {
    let mut b = Bench::new();
    let (ask, paid) = b.create("a create taken back");
    proofs_host::done(paid.answer.clone(), &op::UP);
    // The payer writes the row again before the request left: what was agreed is not what stands.
    proofs_host::done(b.ask(AGREE, encode(&ask)), &AGREE);
    b.ticks();
    assert_eq!(b.creates(), (0, 0));
    let evidence = id("nothing left");
    b.finish(&paid, &End::NotSent { evidence }).unwrap();
    let returned = b.reading(&paid);
    assert_eq!(
        (returned.stage, returned.count.held, returned.count.spent),
        (Stage::Returned, 0, 0)
    );
}

#[test]
fn a_create_whose_reply_is_lost_keeps_its_hold_until_one_invoice() {
    let mut b = Bench::new();
    let call = "a create with no reply";
    {
        let mut far = b.far.held();
        (far.lose_reply, far.silent) = (true, true);
    }
    let (ask, paid) = b.create(call);
    proofs_host::done(paid.answer.clone(), &op::UP);
    for _ in 0..3 {
        b.ticks();
        b.v.machine.later(120_000);
    }
    assert_eq!(b.creates(), (1, 1));
    let doubt = b.reading(&paid);
    assert_eq!(
        (doubt.stage, doubt.hold.stage),
        (Stage::Unknown, HoldStage::Held)
    );
    assert_eq!(doubt.count.held, ask.offer.maximum);
    // While the core still asks, nobody is told anything of it; the provider's own list names the box.
    assert_eq!(b.told(), []);
    let RentState::Up { resource, .. } = b.look_up(&ask) else {
        panic!("the box of the create stands");
    };
    assert_eq!(
        (resource.id.as_str(), resource.create_key),
        ("box-0", ask.create_key)
    );
    assert_eq!(resource.original_effect, ask.effect);

    let end = invoice("the invoice of the lost one", 900);
    let receipt = b.finish(&paid, &end).unwrap();
    assert_eq!(b.finish(&paid, &end), Ok(receipt));
    let other = b.finish(&paid, &End::NotSent { evidence: id("no") });
    assert_eq!(other, Err(METER_CONFLICT.into()));
    // The invoice ends the asking. Its one word is that nobody can tell, and a later tick adds none.
    for _ in 0..2 {
        b.ticks();
        let told = b.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(
            (told[0].effect, told[0].create_key, told[0].outcome),
            (ask.effect, ask.create_key, UpOutcome::NotConfirmed)
        );
    }
    let closed = b.reading(&paid);
    assert_eq!(
        (closed.stage, closed.count.held, closed.count.spent),
        (Stage::Settled, 0, 900)
    );
    assert_eq!(b.creates(), (1, 1));
}

#[test]
fn another_calling_pack_and_another_account_make_nothing() {
    let mut b = Bench::new();
    let ask = b.agreed(id("a create of another pack"));
    let verb = caller(&Name::new("another"), &op::UP);
    let swapped = b.ask(verb, encode(&ask));
    assert_eq!(refused(&swapped), Some(words::NOT_THE_SCHEDULER.as_str()));

    // Under a good hold: an account nobody connected, and an enrolment that is not the account's.
    for (name, word) in [
        ("another account", words::NO_SUCH_ACCOUNT),
        ("another enrolment", words::WRONG_ACCOUNT),
    ] {
        let (call, effect) = ids(name);
        let mut ask = b.agreed(effect);
        match word == words::NO_SUCH_ACCOUNT {
            true => ask.ctx.account = body::account_id("ws-b"),
            false => ask.ctx.binding_commit = id("an older enrolment"),
        }
        let paid = b.paid(call, &ask, b.paying(&ask)).unwrap();
        assert_eq!(refused(&paid.answer), Some(word.as_str()), "{name}");
        b.ticks();
        assert_eq!(b.creates(), (0, 0));
        // Nothing left, so the whole hold goes back.
        let evidence = id(&format!("{name} was refused"));
        b.finish(&paid, &End::NotSent { evidence }).unwrap();
        assert_eq!(b.reading(&paid).count.held, 0);
    }
}
