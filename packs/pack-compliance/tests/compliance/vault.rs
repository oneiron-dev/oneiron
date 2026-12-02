//! The set-up: one vault with the pack installed by the core's own verb, at a moment the shipped rows are fresh.

use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Place;
use core_secret::KeyHandle;
use pack_compliance::forms::{JudgeArgs, PlaceObservation, PublicationFacts, ReceiverFacts, RuleRow, SenderFacts, Verdict, Verdicts};
use pack_compliance::{body, declaration, seed, verbs};
use proofs_host::{Build, Vault, decode, done};
use serde::Serialize;

const TEST: Purpose = Purpose::new("test.compliance");

pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// The shipped rows, as a person or an agent lands them through `compliance.rules.tighten` (G93 waits).
pub fn seed_rows() -> Vec<RuleRow> {
    seed::seed_rows().expect("the shipped seed reads")
}

/// A moment, in ms, at which every shipped row is fresh.
pub fn fresh_ms() -> u64 {
    (seed_rows().iter().map(|r| r.verified_at).max().unwrap() + 1_000) * 1_000
}

pub struct Compliance {
    pub vault: Vault,
}

impl Compliance {
    /// A rooted vault, the pack installed with the core's verb and one tick, the clock at a fresh moment.
    pub fn installed() -> Compliance {
        let mut vault = Vault::open(Build::default().with_pack(pack_mail::declaration(), pack_mail::body()).with_pack(declaration(), body()));
        vault.install(&declaration());
        let now = vault.now();
        vault.machine.later(fresh_ms().saturating_sub(now));
        Compliance { vault }
    }

    pub fn call<T: Serialize>(&mut self, who: Option<&KeyHandle>, verb: Name, args: &T, place: Place) -> CallAnswer {
        let frame = ActInput { args: postcard::to_allocvec(args).unwrap(), ..ActInput::default() };
        match who {
            None => self.vault.owner_frame(verb, frame, place),
            Some(key) => self.vault.call(Some(key.clone()), verb, frame, place),
        }
    }

    pub fn judge_at(&mut self, place: Place, receivers: Vec<ReceiverFacts>, sender: SenderFacts, channel: &str) -> Vec<Verdict> {
        let args = JudgeArgs { channel: channel.into(), sender, receivers };
        let (out, _) = done(self.call(None, verbs::JUDGE, &args, place), &verbs::JUDGE);
        decode::<Verdicts>(&out).verdicts
    }

    pub fn judge(&mut self, receivers: Vec<ReceiverFacts>, sender: SenderFacts, channel: &str) -> Vec<Verdict> {
        self.judge_at(home(), receivers, sender, channel)
    }
}

/// Facts that satisfy every shipped place; a test spoils one axis.
pub fn receiver(place: Option<&str>) -> ReceiverFacts {
    ReceiverFacts {
        places: place.map(|p| vec![PlaceObservation { place: p.into(), observed_at: 1, per_mille: 1000 }]).unwrap_or_default(),
        legal_form: Some("corporate".into()),
        list_source: Some("double_opt_in".into()),
        publication: Some(PublicationFacts { published_by_receiver: true, in_course_of_business: true, no_marketing_statement_attached: true }),
        basis: pack_compliance::forms::BasisFacts { recorded: true, explicit_opt_in: true, ..Default::default() },
    }
}

pub fn sender() -> SenderFacts {
    SenderFacts { sender_identity_present: true, physical_address_present: true, optout_mechanism_present: true, commercial_marking_present: true }
}
