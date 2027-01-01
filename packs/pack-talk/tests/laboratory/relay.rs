//! The Delegate grant and binding common to Talk and third-party relays.
use crate::laboratory::*;
use core_gate::types::CallAnswer;
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use pack_talk::forms::{RelayBindArgs, RelayBound};
use pack_talk::verbs;

pub fn relay_seats() -> (Lab, LetIn, LetIn) {
    let mut lab = Lab::open();
    let lead = lab.lead("lead");
    let relay = lab.agent("relay", &[]);
    (lab, lead, relay)
}

/// The refusal every closed door of the relay gives: it tells nothing and changes no row.
pub fn denied(answer: CallAnswer) {
    let (refusal, receipt) = proofs_host::refused_with_receipt(answer);
    let told = (refusal.word, refusal.why.as_str());
    assert_eq!(
        told,
        (pack_talk::words::RELAY_DENIED, "relay access denied")
    );
    assert!(receipt.is_none_or(|receipt| receipt.changed.is_empty()));
}

impl Lab {
    /// A Delegate's Grant of these powers at the room's place for ten minutes.
    pub fn delegate(&mut self, relay: LetIn, powers: &[Name]) -> Id {
        self.delegate_for(relay, powers, 600_000)
    }

    pub fn delegate_for(&mut self, relay: LetIn, powers: &[Name], ms: u64) -> Id {
        let ends = Moment(self.vault.now() + ms);
        let reach = Reach::At(self.room.place);
        let kind = GrantKind::Delegate { ends };
        self.vault
            .give_of_kind(Holder::person(relay.person), None, powers, reach, kind)
            .0
    }

    pub fn take_back(&mut self, grant: Id) {
        self.vault.take_back(proofs_host::GrantId(grant));
    }

    pub fn bind_args(&self, grant: Id, lead: LetIn, route: &str) -> RelayBindArgs {
        RelayBindArgs {
            grant,
            room: self.room.id,
            lead: lead.person.0,
            route: route.into(),
        }
    }

    pub fn bind(&mut self, grant: Id, lead: LetIn, route: &str) -> Id {
        let args = self.bind_args(grant, lead, route);
        let bound: RelayBound = self.done(None, verbs::RELAY_BIND, &args);
        bound.binding
    }
}
