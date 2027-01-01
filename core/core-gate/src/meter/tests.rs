use super::*;
use crate::call::tests::{
    at, done,
    rooted::{Caller, Vault, open_args},
};
use crate::core_body::{
    part_a::setting::{SET, SlotValue},
    part_b::line::OPEN,
};
use crate::effect::{LookUp, OutsidePort, RequestFrame, SendOutcome};
use crate::walk::verbs::{Call, verbs};
use core_base::fingerprint::Purpose;
use core_line::{HoldRequest, LineRow, LineSpec, Unit};
use core_pack_api::gate_facts::{self, MeterShortageAnswer, MeterShortageRequest};
use core_pack_api::{
    ActInput, Answer, BodyForm, CompiledBody, Declaration, EffectDecl, PortAnswer, PortCall,
    PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, read_input,
};
use core_rows::scope::Axis;
use core_rows::store::{KindDecl, Shape};
use proofs_host::openings::plain;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const HOST: Name = Name::new("alpha.host");
const LAUNCH: Name = Name::new("alpha.host.launch");
const TEST_P: Purpose = Purpose::new("test.gate.meter.probe_shortage");

fn tid(tag: &str) -> Id {
    Id::of(TEST_P, &[tag.as_bytes()])
}

fn place(tag: &str) -> Place {
    Place {
        relationship: Axis::One(tid(tag)),
        ..core_vault::log::log_place()
    }
}

#[derive(Clone, Copy)]
enum Access {
    Provider,
    Client,
    Neither,
}

#[derive(Clone, Copy)]
struct Pack(&'static str, Access);

const ALPHA: Pack = Pack("alpha", Access::Provider);
const BETA: Pack = Pack("beta", Access::Neither);
const GAMMA: Pack = Pack("gamma", Access::Client);

impl Pack {
    fn item(self, suffix: &str) -> Name {
        Name::parse(&format!("{}.{suffix}", self.0)).unwrap()
    }

    fn declaration(self) -> Declaration {
        let mut d = Declaration::new(Name::new(self.0), Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.kinds.push(KindDecl::new(
            self.item("row"),
            self.item("row"),
            Shape::Table,
        ));
        let effect = self.item("effect");
        d.effects.push(EffectDecl {
            name: effect.clone(),
            guarded: false,
        });
        let form = self.item("form");
        let verb = |name: &str, undo| {
            VerbDecl::write(
                self.item(name),
                form.clone(),
                form.clone(),
                core_checkin::classes::REVERSIBLE_WORK,
                undo,
                std::slice::from_ref(&effect),
            )
        };
        let mut write = verb(
            "write",
            Undo::ByVerb {
                verb: self.item("undo"),
            },
        );
        if matches!(self.1, Access::Provider) {
            d.ports_offered
                .push(
                    PortDecl::new(HOST, form.clone(), form.clone()).with(PortOperation::new(
                        LAUNCH,
                        Reach::EffectOutside,
                        form.clone(),
                        form.clone(),
                    )),
                );
        }
        if !matches!(self.1, Access::Neither) {
            write = write.calling(HOST, LAUNCH);
        }
        d.verbs = vec![
            write,
            verb(
                "undo",
                Undo::ByVerb {
                    verb: self.item("write"),
                },
            ),
            verb("inspect", Undo::Unstated).calling(gate_facts::PORT, gate_facts::METER_SHORTAGE),
        ];
        d
    }
    fn compiled(self) -> Arc<dyn CompiledBody + Send + Sync> {
        let decl = self.declaration();
        Arc::new(verbs(
            decl.pin(),
            move |Call {
                      verb: name,
                      context: cx,
                      input,
                      core,
                      ..
                  }| {
                let verb = decl.verbs.iter().find(|v| &v.name == name).unwrap();
                let args = read_input(verb, &cx.place, input)?.args;
                if *name == self.item("inspect") {
                    let port = PortCall::new(gate_facts::PORT, gate_facts::METER_SHORTAGE);
                    let output = match core.call_port(&port, &args, None) {
                        PortAnswer::Answered(bytes) => bytes,
                        PortAnswer::Refused(r) => return Err(r),
                        other => panic!("meter shortage returned {other:?}"),
                    };
                    return Ok(Answer {
                        output,
                        ..Answer::default()
                    });
                }
                let key = RowKey::by_id(self.item("row"), Id::of(TEST_P, &[&args]));
                let row = Draft::of(key, self.item("row"), cx.place, &args);
                Ok(Answer {
                    batch: Batch::new().put(row),
                    ..Answer::default()
                })
            },
        ))
    }
}

impl Quote {
    pub(crate) fn for_call(
        line: LineRow,
        call: CallId,
        person: Id,
        effect: Id,
        amount: u64,
    ) -> Quote {
        Quote {
            request: IssuerRequest {
                issuer: line.issuer,
                generation: line.generation,
                hold: HoldRequest {
                    line: line.line,
                    amount,
                    unit: line.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect,
            client: line.issuer,
            person,
            provider: "home".into(),
            account: "local".into(),
            parents: vec![],
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: vec![],
        }
    }
}

#[derive(Default)]
struct ProbePort {
    lines: Mutex<BTreeMap<Place, LineId>>,
    quotes: AtomicUsize,
}

impl OutsidePort for ProbePort {
    fn send(&self, _: Id, _: &[u8]) -> SendOutcome {
        panic!("a probe cannot send")
    }
    fn look_up(&self, _: Id, _: &[u8]) -> LookUp {
        panic!("a probe cannot look up a send")
    }
    fn meters_operation(&self, op: Option<&Name>) -> bool {
        op == Some(&LAUNCH)
    }

    fn meter_quote(
        &self,
        read: &crate::ReadState,
        call: CallId,
        person: Id,
        place: Place,
        _: Option<&Name>,
        request: &[u8],
        _: Moment,
    ) -> Result<Quote, Refusal> {
        self.quotes.fetch_add(1, Ordering::SeqCst);
        let frame = RequestFrame::read(request).ok_or_else(unavailable)?;
        if frame.body.is_empty() {
            return Err(unavailable());
        }
        let id = *self
            .lines
            .lock()
            .unwrap()
            .get(&place)
            .ok_or_else(unavailable)?;
        let line = core_line::read_line(&read.snapshot, &id).ok_or_else(unavailable)?;
        Ok(Quote::for_call(
            line,
            call,
            person,
            Id::of(TEST_P, &[&frame.body]),
            80,
        ))
    }
}

struct Probe {
    vault: Vault,
    port: Arc<ProbePort>,
}

impl Probe {
    fn open(packs: &[Pack]) -> Self {
        let port = Arc::new(ProbePort::default());
        let mut args = open_args(
            packs.iter().map(|p| p.declaration()).collect(),
            packs.iter().map(|p| p.compiled()).collect(),
        );
        args.ports.outside.insert(HOST, port.clone());
        Self {
            vault: Vault::installed(args),
            port,
        }
    }

    fn call(&mut self, verb: Name, args: Vec<u8>, place: Place) -> Vec<u8> {
        let input = ActInput {
            args,
            ..Default::default()
        };
        done(self.vault.call_at(verb, input, place)).0
    }

    fn ticket(&mut self, pack: Pack, place: Place) -> RowKey {
        let tag = self.vault.seq.to_le_bytes();
        self.call(pack.item("write"), tag.to_vec(), place);
        RowKey::by_id(pack.item("row"), Id::of(TEST_P, &[&tag]))
    }

    fn cap(&mut self, place: Place) {
        let spec = LineSpec {
            payer: self.vault.owner.0,
            issuer: Some(MachineId(self.vault.gate.machine)),
            unit: Unit::new(UnitClass::ComputeSeconds, Name::new("alpha.seconds")),
            place,
        };
        let bytes = done(self.vault.call_at(OPEN, plain(&spec), place)).0;
        let line = postcard::from_bytes(&bytes).unwrap();
        let cap = SlotValue {
            key: core_line::KEY_CAP,
            place: core_line::cap_place(&line),
            value: core_setting::Value::Int(50),
        };
        done(self.vault.call(SET, &cap));
        self.port.lines.lock().unwrap().insert(place, line);
    }

    fn reserve(&mut self, place: Place, tag: &str, amount: u64) -> Result<Admission, Refusal> {
        let now = self.vault.next_time();
        let call = CallId::of(&[b"probe", &self.vault.seq.to_le_bytes()]);
        let gate = &mut self.vault.gate;
        let mut req = Caller::Owner.request(
            gate,
            call,
            ALPHA.item("write"),
            ActInput::default().encode(),
            now,
        );
        req.place = place;
        let id = self.port.lines.lock().unwrap()[&place];
        let line = core_line::read_line(&gate.store.snapshot(), &id).unwrap();
        let q = Quote::for_call(line, call, self.vault.owner.0, tid(tag), amount);
        gate.reserve_metered(&req, &q, now)
    }

    fn short(
        &mut self,
        pack: Pack,
        ticket: &RowKey,
        place: Place,
        tag: &str,
        payload: Option<&str>,
    ) -> bool {
        let request = MeterShortageRequest {
            effect: tid(tag),
            ticket_key: ticket.clone(),
            operation: LAUNCH,
            frame: payload.map(live_frame).unwrap_or_default(),
        };
        let bytes = self.call(pack.item("inspect"), request.encode(), place);
        MeterShortageAnswer::read(&bytes).unwrap().short
    }
}

fn live_frame(tag: &str) -> RequestFrame {
    RequestFrame {
        host: HOST.as_str().into(),
        method: "POST".into(),
        path: "/launch".into(),
        body: tag.as_bytes().to_vec(),
        ..RequestFrame::default()
    }
}

#[test]
fn probe_shortage_enforces_ownership_and_binds_refused_fact_to_pack_and_place() {
    let mut v = Probe::open(&[ALPHA, BETA]);
    let (a, b) = (place("a"), place("b"));
    let aa = v.ticket(ALPHA, a);
    let ab = v.ticket(ALPHA, b);
    let ba = v.ticket(BETA, a);
    let bb = v.ticket(BETA, b);
    let missing = RowKey::by_id(ALPHA.item("row"), tid("missing"));
    v.cap(a);
    assert_eq!(
        v.reserve(a, "blocked", 80).unwrap_err().word,
        no_room().word
    );
    for (pack, ticket, at) in [
        (ALPHA, &aa, a),
        (BETA, &aa, a),
        (BETA, &missing, a),
        (BETA, &ba, a),
        (ALPHA, &aa, b),
        (ALPHA, &ab, b),
        (BETA, &bb, b),
    ] {
        let owner = matches!(pack.1, Access::Provider) && ticket == &aa && at == a;
        for (tag, payload, expected) in [
            ("blocked", None, owner),
            ("blocked", Some("live"), owner),
            ("live", Some("live"), owner),
            ("mismatch", Some("live"), false),
            ("live", None, false),
        ] {
            assert_eq!(
                v.short(pack, ticket, at, tag, payload),
                expected,
                "{} at {at:?} with {ticket:?}, {tag} and {payload:?}",
                pack.0
            );
        }
    }
}

#[test]
fn probe_shortage_fails_closed_when_no_active_pack_declares_outside_op() {
    let a = place("a");
    let silent = Pack("alpha", Access::Neither);
    let mut v = Probe::open(&[silent, BETA]);
    let aa = v.ticket(silent, a);
    let ba = v.ticket(BETA, a);
    v.cap(a);
    for (pack, ticket) in [(silent, aa), (BETA, ba)] {
        assert!(!v.short(pack, &ticket, a, "live", Some("live")));
    }
    assert_eq!(v.port.quotes.load(Ordering::SeqCst), 0);

    let mut v = Probe::open(&[ALPHA]);
    let aa = v.ticket(ALPHA, a);
    v.cap(a);
    v.call(
        core_pack::verbs::SWITCH_OFF,
        postcard::to_allocvec(&Name::new(ALPHA.0)).unwrap(),
        core_vault::log::log_place(),
    );
    v.vault.tick();
    // A stale caller cannot reach the provider once its pack is switched off.
    // No live pack verb can issue the call in this state.
    assert!(
        !probe_shortage(
            &v.vault.gate,
            &Name::new(ALPHA.0),
            tid("live"),
            &aa,
            a,
            &LAUNCH,
            &live_frame("live"),
            at(v.vault.seq + 10)
        )
        .unwrap()
    );
    assert_eq!(v.port.quotes.load(Ordering::SeqCst), 0);
}

#[test]
fn probe_shortage_has_no_cross_pack_or_cross_place_oracle_and_checks_quote_effect() {
    let mut v = Probe::open(&[ALPHA, GAMMA]);
    let (a, b) = (place("a"), place("b"));
    let aa = v.ticket(ALPHA, a);
    let ab = v.ticket(ALPHA, b);
    let ga = v.ticket(GAMMA, a);
    let gb = v.ticket(GAMMA, b);
    v.cap(a);
    v.cap(b);
    v.reserve(a, "booked", 10).unwrap();
    assert_eq!(
        v.reserve(a, "blocked", 80).unwrap_err().word,
        no_room().word
    );
    assert!(!v.short(ALPHA, &aa, a, "booked", Some("booked")));
    assert!(v.short(ALPHA, &aa, a, "blocked", None));
    for (pack, ticket, at) in [(GAMMA, ga.clone(), a), (ALPHA, ab, b), (GAMMA, gb, b)] {
        for tag in ["blocked", "booked", "fresh"] {
            assert!(
                v.short(pack, &ticket, at, tag, Some(tag)),
                "{} {tag}",
                pack.0
            );
            assert!(!v.short(pack, &ticket, at, tag, None), "{} {tag}", pack.0);
        }
    }
    assert!(!v.short(GAMMA, &ga, a, "fresh", Some("different-effect")));
}
