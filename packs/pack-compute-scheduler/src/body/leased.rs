//! One create with everything that says how it stands: what it may have made, the attempt it was made for, and its
//! lease while nobody erased it. What is learned of it goes through here, whoever learned it, and is written once.

use super::{Cut, Entry};
use crate::forms::kit::{label, whole};
use crate::forms::rent::{LookupReply, RentState, ResourceKind, ResourceRef, UpOutcome};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AccountRow, AttemptPhase, BoxUsageRow, Closed, FundingPolicyRow, LeaseStateRow, PermitRow,
};
use crate::names::words;
use crate::permit::{self, Move};
use crate::{meter, offer};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Row};

/// The longest id of a thing at a provider.
const ID_MAX: usize = 255;

/// The whole state of one create, as it was read and as it is now.
pub(super) struct Leased {
    rows: (Row, Row, Option<Row>),
    was: (BoxUsageRow, PermitRow, Option<LeaseStateRow>),
    pub made: BoxUsageRow,
    pub permit: PermitRow,
    pub state: Option<LeaseStateRow>,
    /// Writes the create's row although nothing of it changed: an act outside its place wakes the guard of a row
    /// that it writes, and of no other.
    pub touched: bool,
}

impl Leased {
    pub fn of(entry: &Entry<'_>, create_key: &Id) -> Option<Leased> {
        let (made_row, made) =
            entry.find::<BoxUsageRow>(&stored::box_usage(create_key), Cut::All)?;
        let (permit_row, permit) = entry.find::<PermitRow>(&stored::permit(&made.key), Cut::All)?;
        let state = entry.find::<LeaseStateRow>(&stored::lease_state(&made.lease), Cut::All);
        let (state_row, state) = state.unzip();
        Some(Leased {
            rows: (made_row, permit_row, state_row),
            was: (made.clone(), permit.clone(), state.clone()),
            made,
            permit,
            state,
            touched: false,
        })
    }

    /// Every row that changed, over the version that was read.
    pub fn writes(&self) -> Batch {
        let mut batch = Batch::new();
        if self.touched || self.made != self.was.0 {
            batch = batch.and(self.made.over(self.rows.0.place, Some(&self.rows.0)));
        }
        if self.permit != self.was.1 {
            batch = batch.and(self.permit.over(self.rows.1.place, Some(&self.rows.1)));
        }
        if let (Some(state), Some(row)) = (&self.state, &self.rows.2)
            && Some(state) != self.was.2.as_ref()
        {
            batch = batch.and(state.over(row.place, Some(row)));
        }
        batch
    }

    pub fn is_changed(&self) -> bool {
        (&self.made, &self.permit, &self.state) != (&self.was.0, &self.was.1, &self.was.2)
    }

    /// The attempt is still in the round this create was made for.
    pub fn is_its_round(&self) -> bool {
        self.permit.effect == Some(self.made.effect)
    }

    /// Its hold was given back, since nothing had been made.
    pub fn is_given_back(&self) -> bool {
        matches!(self.made.closed, Some(Closed::Returned { .. }))
    }

    /// Nothing stands of it, for all that anybody said.
    pub fn is_gone(&self) -> bool {
        self.made.gone_at.is_some() || (self.is_given_back() && self.made.resource.is_none())
    }

    /// Moves the attempt, when it can go there and is still about this create.
    pub fn moved(&mut self, what: Move, now: Moment) {
        if self.is_its_round()
            && let Ok(next) = permit::step(&self.permit, what, now)
        {
            self.permit = next;
        }
    }

    pub fn saw(&mut self, state: RentState) {
        if let Some(row) = &mut self.state {
            if let RentState::Up { started_at, .. } = &state {
                row.started_at.get_or_insert(*started_at);
            }
            row.state = state;
        }
    }

    /// The thing is the box of this create, under the vault's tag, and the one that was seen before.
    pub fn is_its_box(&self, it: &ResourceRef) -> bool {
        let scope = stored::vault_scope(&self.made.key.place);
        it.kind == ResourceKind::Box
            && (it.create_key, it.original_effect) == (self.made.create_key, self.made.effect)
            && it.owner_tag == label::vault_tag(&scope, &self.made.account)
            && whole::resource_id(&it.id, ID_MAX).is_some()
            && it.incarnation.len() <= ID_MAX
            && self.made.resource.as_ref().is_none_or(|known| known == it)
    }

    /// Nothing stands of it any more, by the provider's own proof.
    pub fn gone(&mut self, at: Moment, billed_ms: Option<u64>, evidence: Id, now: Moment) {
        self.made.gone_at = Some(at);
        self.made.billed_ms = billed_ms;
        if let Some(offer) = self.permit.plan.as_ref().filter(|_| self.is_its_round()) {
            let asked = meter::by_tariff(offer, self.made.made_at, at, billed_ms, evidence);
            self.made.invoice = asked.or(self.made.invoice);
        }
        self.moved(Move::Gone, now);
    }

    /// Takes the provider's answer to what became of the create. A word for what is wrong with it, when something is.
    pub fn answered(&mut self, reply: &LookupReply, now: Moment) -> Option<Name> {
        let stands = match &reply.state {
            RentState::Starting { resource }
            | RentState::Up { resource, .. }
            | RentState::Stopping { resource }
            | RentState::Stopped { resource, .. } => Some(resource),
            _ => None,
        };
        if let Some(resource) = stands {
            if !self.is_its_box(resource) {
                return Some(words::UNKNOWN_RESOURCE);
            }
            self.made.resource = Some(resource.clone());
            self.moved(Move::Stands, now);
            self.saw(reply.state.clone());
            return self.is_given_back().then_some(words::EXCESS);
        }
        let evidence = reply.evidence;
        match &reply.state {
            RentState::Gone { at, billed_ms } => {
                // The clock of a provider may run ahead of this one's.
                let at = (*at).min(now);
                self.gone(at, *billed_ms, evidence, now);
                self.saw(reply.state.clone());
            }
            RentState::TakenAway { resource, at } if self.is_its_box(resource) => {
                self.made.resource = Some(resource.clone());
                self.gone((*at).min(now), None, evidence, now);
                self.saw(reply.state.clone());
            }
            // Something was there: that nothing was ever made is no answer to that.
            RentState::NeverCreated if self.made.resource.is_some() => {
                return Some(words::IN_DOUBT);
            }
            RentState::NeverCreated if reply.whole => {
                self.gone(now, Some(0), evidence, now);
                self.made.invoice = None;
                self.saw(RentState::NeverCreated);
            }
            RentState::Requested => {}
            RentState::TakenAway { .. } => return Some(words::UNKNOWN_RESOURCE),
            RentState::Refused { word } | RentState::CannotTell { word } => {
                if self.permit.phase == AttemptPhase::Requested {
                    self.moved(Move::Told(UpOutcome::NotConfirmed), now);
                    self.saw(RentState::CannotTell { word: word.clone() });
                }
                return Some(words::IN_DOUBT);
            }
            _ => return Some(words::PARTIAL_READING),
        }
        None
    }
}

impl Entry<'_> {
    pub(super) fn account_of(&self, provider: &Name, account: &Id) -> Option<(Row, AccountRow)> {
        self.find(&stored::account(provider, account), Cut::All)
    }

    /// The bounds a box was made under, which no later policy loosens.
    pub(super) fn policy_of(&self, made: &BoxUsageRow) -> Option<FundingPolicyRow> {
        let found = self.find::<FundingPolicyRow>(&made.policy.row, Cut::All);
        found.map(|(_, policy)| policy)
    }

    /// Asks the provider what became of a create.
    pub(super) fn look_up(&self, it: &Leased) -> Result<LookupReply, Name> {
        use crate::forms::rent::LookUp;
        let made = &it.made;
        let account = self.account_of(&made.provider, &made.account);
        let (_, account) = account.ok_or(words::NOT_BOUND)?;
        let told = it.state.as_ref().and_then(|state| match &state.state {
            RentState::NeverCreated => Some(UpOutcome::DefinitelyUnsent),
            RentState::Refused { .. } => Some(UpOutcome::RejectedFinal),
            RentState::CannotTell { .. } => Some(UpOutcome::NotConfirmed),
            RentState::Requested => None,
            _ => Some(UpOutcome::Sent),
        });
        let ask = LookUp {
            v: crate::forms::V1,
            ctx: offer::ctx(&made.key.place, &account),
            create_key: made.create_key,
            op_id: None,
            resource: made.resource.clone(),
            up_told: told,
        };
        let said = self.ask_provider(
            crate::names::op::LOOK_UP,
            &made.provider,
            &made.key.place,
            &ask,
        );
        let bytes = said.map_err(|refusal| refusal.word)?;
        crate::forms::read_whole::<LookupReply>(&bytes).ok_or(words::BAD_FORM)
    }
}
