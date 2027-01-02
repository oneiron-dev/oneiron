//! Exercise the real meter against the test vault without running the host and Gate concurrently.

use crate::laboratory::{bytes, frame, key_of};
use crate::seats::{Job, Seats, place};
use core_gate::meter::{Admission, MachineId, Mode, Quote};
use core_gate::open::{OpenArgs, Start, StoreAt};
use core_gate::types::{CallId, CallReq, Times};
use core_gate::{Gate, meter::End as MeterEnd, types::Receipt};
use core_line::{HeldFor, HoldRequest, IssuerRequest, LineId, Unit, UnitClass};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::{Moment, Place};
use core_secret::Keystore;
use pack_gpu_jobs::{
    forms::{ChargeRef, EndEvidence, PassReport},
    jobs,
};
use proofs_host::{Vault, done};

pub const SECONDS: Name = Name::new("gpu.compute_seconds");

pub fn on_raw_gate<R>(v: &mut Vault, act: impl FnOnce(&mut Gate, Times) -> R) -> R {
    let now = Moment(v.now());
    let times = Times {
        recording: now,
        authority: now,
    };
    v.close();
    let keys = Keystore::open(&v.machine.keys()).unwrap();
    let args = OpenArgs::new(StoreAt::Folder(v.machine.data()), keys, times)
        .compiled(v.build.compiled.clone())
        .bodies(v.build.bodies.clone())
        .start(Start::OwnersKey);
    let mut gate = Gate::open_existing(args.into()).unwrap();
    let out = act(&mut gate, times);
    drop(gate);
    v.reopen();
    out
}

pub fn quote(request: IssuerRequest, effect: Id, person: Id) -> Quote {
    Quote {
        client: request.issuer,
        request,
        effect,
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

pub enum Booking {
    Probe,
    Lead(Vec<u8>),
    Owner(Vec<u8>),
}

/// A probe reserves real funds but never submits the act.
pub fn reserve(
    s: &mut Seats,
    line: LineId,
    verb: Name,
    effect: Id,
    seconds: u64,
    act: Booking,
) -> Result<Admission, Refusal> {
    let call = CallId::of(&[verb.as_str().as_bytes(), &effect.to_stored()]);
    let request = IssuerRequest {
        issuer: MachineId(s.v.this_machine().id),
        generation: 1,
        hold: HoldRequest {
            line,
            amount: seconds,
            unit: Unit::new(UnitClass::ComputeSeconds, SECONDS),
            held_for: HeldFor::Act(call.0),
        },
    };
    let (lead, device) = (s.lead, s.v.device_keys());
    let (owner, args) = match act {
        Booking::Owner(args) => (true, Some(args)),
        Booking::Lead(args) => (false, Some(args)),
        Booking::Probe => (false, None),
    };
    let payer = if owner {
        s.v.owner_person()
    } else {
        lead.person
    };
    let quote = quote(request, effect, payer.0);
    on_raw_gate(&mut s.v, |gate, times| {
        let presented = if owner {
            gate.present_signing_key(call, times)
                .expect("the owner key")
        } else {
            device.proof(&lead.key, &gate.challenge_for(call, times).message())
        };
        let start = args.is_some();
        let req = CallReq {
            call,
            verb: verb.clone(),
            input: frame(args.unwrap_or_default()).encode(),
            presented,
            for_whom: None,
            place: place(),
        };
        let admission = gate.reserve_metered(&req, &quote, times)?;
        if start {
            done(gate.call_metered(req, &quote, &admission, times), &verb);
        }
        Ok(admission)
    })
}

pub fn lead_line(s: &mut Seats, at: Place, cap: i64) -> LineId {
    let unit = Unit::new(UnitClass::ComputeSeconds, SECONDS);
    s.v.open_line_with_cap(s.lead.person, unit, at, cap)
}

/// Stop between placement and launch so the reservation names the real attempt.
pub fn placed(s: &mut Seats, tag: &str) -> (Job, Id, Id) {
    let (job, order) = s.ordered(tag);
    for pass in [jobs::LOOP_SERVE, jobs::LOOP_PLACE] {
        let _: PassReport = s.v.owner(pass, &(), place());
    }
    (job, order, key_of(&s.seen(order), 1))
}

pub fn metered(s: &mut Seats, line: LineId, effect: Id, seconds: u64) -> Admission {
    let note = pack_notes::forms::CreateArgs {
        kind: "observation".into(),
        title: "the metered start".into(),
        text: "one attempt".into(),
        tags: vec![],
        about: vec![],
        overrides: Default::default(),
        source: Some(Source::UserStated),
        written_from: vec![],
        origin: None,
    };
    reserve(
        s,
        line,
        pack_notes::verbs::CREATE,
        effect,
        seconds,
        Booking::Lead(bytes(&note)),
    )
    .unwrap()
}

pub fn settled(s: &mut Seats, held: &Admission, told: &EndEvidence) -> ChargeRef {
    let end = MeterEnd::Measured {
        evidence: told.evidence,
        start: told.start,
        empty: told.empty,
    };
    let receipt: Receipt = on_raw_gate(&mut s.v, |gate, times| {
        gate.finish_metered(&held.lease, &end, times)
    })
    .unwrap();
    ChargeRef {
        line: held.lease.line.0,
        generation: held.lease.generation,
        hold: held.lease.hold.0,
        take: held.lease.take,
        effect: held.lease.effect,
        receipt: receipt.id.0,
        unit: SECONDS.to_string(),
    }
}
