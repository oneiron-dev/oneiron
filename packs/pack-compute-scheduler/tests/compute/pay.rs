//! The issuer of the lines, as far as these tests need one: it holds the money of a chosen attempt, runs the paid act
//! under that hold, and closes the hold. The host's own issuer does the same with every check this one leaves out.

use crate::bench::{Bench, STANDIN};
use core_gate::meter::{Admission, End, Mode, Quote, Restriction, Scope};
use core_gate::types::{CallAnswer, CallId, CallReq};
use core_gate::{Gate, Times};
use core_line::{HeldFor, HoldRequest, IssuerRequest};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_compute_scheduler::forms::seen::{RentCashArgs, RentCreditArgs};
use pack_compute_scheduler::forms::{PermitRow, Revision, V1, encode, kit::idem, stored};
use pack_compute_scheduler::ledger::account_name;
use pack_compute_scheduler::names::verb;
use proofs_host::LineId;
use proofs_host::models::id;

/// A paid act, as it is held for and then called.
#[derive(Clone)]
pub struct Paying {
    pub verb: Name,
    pub args: RentCreditArgs,
    pub amount: u64,
    pub account: String,
    pub provider: Name,
    pub line: LineId,
    /// The Owner's yes it uses up, where it pays in cash.
    pub yes: Option<Revision>,
    /// The rows the hold is made under.
    pub restrictions: Vec<Restriction>,
}

/// The hold stands for as long as this row does, as it is now.
pub fn restriction(row: &Revision) -> Restriction {
    Restriction {
        scope: Scope::Account,
        row: row.row.clone(),
        version: row.version,
        cap: u64::MAX,
    }
}

impl Paying {
    /// The act that pays for the attempt exactly as it was chosen.
    pub fn of(b: &mut Bench, permit: &PermitRow) -> Paying {
        let offer = permit.plan.as_ref().expect("an offer was chosen");
        let args = RentCreditArgs {
            v: V1,
            key: permit.key,
            round: permit.round,
            effect: permit.effect.expect("its effect"),
            offer_digest: idem::offer_digest(offer),
            permit_rev: b.revision(stored::permit(&permit.key)),
        };
        Paying {
            verb: verb::LEASE_RENT_CREDIT_USD,
            args,
            amount: offer.maximum,
            account: account_name(&offer.account),
            provider: STANDIN,
            line: LineId(offer.pay.as_ref().expect("its line").line),
            yes: None,
            restrictions: permit.approved.iter().map(restriction).collect(),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let a = self.args.clone();
        match self.yes.clone() {
            None => encode(&a),
            Some(yes_rev) => encode(&RentCashArgs {
                v: a.v,
                key: a.key,
                round: a.round,
                effect: a.effect,
                offer_digest: a.offer_digest,
                permit_rev: a.permit_rev,
                yes_rev,
            }),
        }
    }

    /// The request and its quote, proved for this moment.
    fn parts(&self, gate: &Gate, times: Times) -> (CallReq, Quote) {
        let line = core_line::read_line(&gate.store_snapshot(), &self.line).unwrap();
        let args = self.bytes();
        let of = idem::call_id(&self.verb, &self.args.effect, &args);
        let call = CallId::of(&[&of.to_stored()]);
        let input = ActInput {
            payer: Some(self.line.0),
            amount: Some(self.amount),
            args,
            ..ActInput::default()
        };
        let request = CallReq {
            call,
            verb: self.verb.clone(),
            input: encode(&input),
            presented: gate.present_signing_key(call, times).unwrap(),
            for_whom: None,
            place: self.args.key.place,
        };
        let hold = HoldRequest {
            line: self.line,
            amount: self.amount,
            unit: line.unit,
            held_for: HeldFor::Act(call.0),
        };
        let quote = Quote {
            request: IssuerRequest {
                issuer: line.issuer,
                generation: line.generation,
                hold,
            },
            effect: self.args.effect,
            client: line.issuer,
            person: line.payer,
            provider: self.provider.to_string(),
            account: self.account.clone(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions: self.restrictions.clone(),
        };
        (request, quote)
    }

    pub fn hold(&self, b: &mut Bench) -> Result<Admission, Name> {
        let held = b.v.with_gate(|gate, times| {
            let (request, quote) = self.parts(gate, times);
            gate.reserve_metered(&request, &quote, times)
        });
        held.map_err(|refusal| refusal.word)
    }

    /// Runs the act under its hold.
    pub fn call(&self, b: &mut Bench, held: &Admission) -> Result<Vec<u8>, Name> {
        let answer = b.v.with_gate(|gate, times| {
            let (request, quote) = self.parts(gate, times);
            gate.call_metered(request, &quote, held, times)
        });
        match answer {
            CallAnswer::Done { output, .. } => Ok(output),
            CallAnswer::Refused { refusal, .. } => Err(refusal.word),
            other => panic!("the paid act waits: {other:?}"),
        }
    }

    pub fn pay(&self, b: &mut Bench) -> Result<Vec<u8>, Name> {
        let held = self.hold(b)?;
        self.call(b, &held)
    }
}

impl Bench {
    /// Closes the hold of an effect.
    pub fn close(&mut self, effect: Id, end: End) -> Result<(), Name> {
        self.v.with_gate(|gate, times| {
            let held = gate
                .read_metered(effect, times)
                .unwrap()
                .expect("a hold stands");
            let closed = gate.finish_metered(&held.admission.lease, &end, times);
            closed.map(drop).map_err(|refusal| refusal.word)
        })
    }

    pub fn give_back(&mut self, effect: Id) {
        let evidence = id(&format!("nothing was sent for {}", effect.to_hex()));
        self.close(effect, End::NotSent { evidence })
            .expect("the hold is given back");
    }
}
