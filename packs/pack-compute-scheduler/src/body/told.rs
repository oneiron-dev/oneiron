//! What a provider's pack says of a create or a command it sent: taken from the pack that was asked, in its own act,
//! about exactly what it was asked for. It moves the attempt and the lease, and frees no money.

use super::{Cut, Entry, answer, not_found, refuse};
use crate::forms::kit::{idem, label, whole};
use crate::forms::rent::{
    Ack, ExecState, ExecTold, RentState, RequestCtx, ResourceKind, ResourceRef, UpOutcome, UpTold,
};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AttemptPhase, BoxUsageRow, Closed, DomainRow, DomainStatus, ExecRow, LeaseRow, LeaseStateRow,
    NoticeRow, PermitRow, V1,
};
use crate::names::{verb, words};
use crate::permit::{self, Move};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row};

/// The longest id of a thing at a provider.
const ID_MAX: usize = 255;

fn not_its_own() -> Refusal {
    let why = "the word is not about what this provider was asked for";
    refuse(words::NOT_THE_PROVIDER, why)
}

/// The thing is the box of this create, under the vault's tag.
pub(super) fn is_its_box(made: &BoxUsageRow, ctx: &RequestCtx, it: &ResourceRef) -> bool {
    it.kind == ResourceKind::Box
        && (it.create_key, it.original_effect) == (made.create_key, made.effect)
        && it.owner_tag == label::vault_tag(&ctx.scope, &ctx.account)
        && whole::resource_id(&it.id, ID_MAX).is_some()
        && it.incarnation.len() <= ID_MAX
}

impl Entry<'_> {
    /// The word is about this account of the provider that says it, at the place the create was made for.
    fn said_about(&self, ctx: &RequestCtx, teller: Option<Name>, made: &BoxUsageRow) -> bool {
        teller.as_ref() == Some(&made.provider)
            && (&ctx.provider, &ctx.account) == (&made.provider, &made.account)
            && ctx.place == made.key.place
            && ctx.scope == stored::vault_scope(&made.key.place)
    }

    pub(super) fn rent_told(&self, teller: Option<Name>) -> Result<Answer, Refusal> {
        let a: UpTold = self.args()?;
        // A provider learns nothing of a create it was not asked for.
        let found = self.find::<BoxUsageRow>(&stored::box_usage(&a.create_key), Cut::All);
        let (made_row, made) = found.ok_or_else(not_its_own)?;
        if a.effect != made.effect || !self.said_about(&a.ctx, teller, &made) {
            return Err(not_its_own());
        }
        if a.resource
            .as_ref()
            .is_some_and(|it| !is_its_box(&made, &a.ctx, it))
        {
            return Err(refuse(words::BAD_FORM, "the box is not that of the create"));
        }
        let stands = a.outcome == UpOutcome::Sent;
        let known = Ack {
            v: V1,
            recorded: false,
        };
        let recorded = Ack {
            v: V1,
            recorded: true,
        };
        if matches!(made.closed, Some(Closed::Returned { .. })) {
            // Its hold was given back because nothing was made, and now something was.
            if !stands || made.resource.is_some() {
                return Ok(answer(&known, Batch::new()));
            }
            return Ok(self.stands_after_all(&a, &made_row, &made, recorded));
        }
        let found = self.find::<PermitRow>(&stored::permit(&made.key), Cut::All);
        let (permit_row, permit) = found.ok_or_else(|| not_found("attempt"))?;
        let of_it = permit.effect == Some(made.effect)
            && permit.plan.as_ref().map(idem::offer_digest) == Some(a.offer_digest);
        if !of_it {
            return Err(not_its_own());
        }
        let what = match (permit.phase, made.gone_at) {
            // It was told as not taken, and is there after all.
            (AttemptPhase::AwaitInvoice, None) if stands => Move::Stands,
            _ => Move::Told(a.outcome),
        };
        let next = permit::step(&permit, what, self.cx.at).unwrap_or_else(|_| permit.clone());
        let named = a.resource.is_some() && made.resource.is_none() && made.gone_at.is_none();
        if next == permit && !named {
            return Ok(answer(&known, Batch::new()));
        }
        let mut batch = Batch::new();
        if next != permit {
            batch = batch.and(next.over(permit_row.place, Some(&permit_row)));
        }
        if named {
            let made = BoxUsageRow {
                resource: a.resource.clone(),
                ..made.clone()
            };
            batch = batch.and(made.over(made_row.place, Some(&made_row)));
        }
        let at = stored::lease_state(&made.lease);
        if let Some((row, state)) = self.find::<LeaseStateRow>(&at, Cut::All) {
            let new = LeaseStateRow {
                state: state_told(&a, &state.state),
                ..state.clone()
            };
            if new != state {
                batch = batch.and(new.over(row.place, Some(&row)));
            }
        }
        let said = answer(&recorded, batch);
        // What was taken back while nobody knew of it is ended now that it is known to stand.
        Ok(if stands && permit.cancel.is_some() {
            said.arming(verb::LEASE_EXPIRE, stored::lease(&made.lease), self.cx.at)
        } else {
            said
        })
    }

    /// A box of a create whose hold was given back. Nothing pays for it: nothing new starts on the balance until the
    /// Owner looked, and the box is ended.
    fn stands_after_all(
        &self,
        told: &UpTold,
        row: &Row,
        made: &BoxUsageRow,
        recorded: Ack,
    ) -> Answer {
        let made = BoxUsageRow {
            resource: told.resource.clone(),
            ..made.clone()
        };
        let batch = made
            .over(row.place, Some(row))
            .and(self.quarantined(&made.billing_domain))
            .and(self.noticed(&made, words::EXCESS, &made.key.place));
        answer(&recorded, batch).arming(verb::LEASE_EXPIRE, stored::lease(&made.lease), self.cx.at)
    }

    /// Nothing new draws on the balance until the Owner enrols it again.
    pub(super) fn quarantined(&self, domain: &Id) -> Batch {
        let found = self.find::<DomainRow>(&stored::domain(domain), Cut::All);
        let open = found.filter(|(_, one)| {
            !matches!(
                one.status,
                DomainStatus::Quarantined | DomainStatus::Retired
            )
        });
        open.map_or_else(Batch::new, |(row, one)| {
            DomainRow {
                status: DomainStatus::Quarantined,
                epoch: one.epoch.saturating_add(1),
                ..one
            }
            .over(row.place, Some(&row))
        })
    }

    /// One notice of a thing and a word: told again, it is the same one.
    pub(super) fn noticed(&self, made: &BoxUsageRow, word: Name, place: &Place) -> Batch {
        self.notice(NoticeRow {
            about: made.lease,
            place: *place,
            word,
            provider: Some(made.provider.clone()),
            account: Some(made.account),
            first_at: self.cx.at,
            last_at: self.cx.at,
        })
    }

    pub(super) fn notice(&self, new: NoticeRow) -> Batch {
        let old = self.find::<NoticeRow>(&new.row_key(), Cut::All);
        let first_at = old.as_ref().map_or(new.first_at, |(_, old)| old.first_at);
        let place = new.place;
        NoticeRow { first_at, ..new }.over(place, old.as_ref().map(|(row, _)| row))
    }

    pub(super) fn exec_told(&self, teller: Option<Name>) -> Result<Answer, Refusal> {
        let a: ExecTold = self.args()?;
        let lease = self.find::<LeaseRow>(&a.lease_key, Cut::All);
        let (_, lease) = lease.ok_or_else(not_its_own)?;
        let made = self.find::<BoxUsageRow>(&stored::box_usage(&lease.create_key), Cut::All);
        let (_, made) = made.ok_or_else(not_its_own)?;
        let run = self.find::<ExecRow>(&stored::exec(&lease.lease, &a.exec_id), Cut::All);
        let (row, run) = run.ok_or_else(not_its_own)?;
        if !self.said_about(&a.ctx, teller, &made) {
            return Err(not_its_own());
        }
        let over = |state| {
            use ExecState as E;
            matches!(state, E::Exited | E::TimedOut | E::Refused)
        };
        let new = ExecRow {
            state: a.state,
            exit: a.exit,
            took_ms: a.took_ms,
            out_len: a.out_len.max(run.out_len),
            ..run.clone()
        };
        // The first end that is told stands. Running after "nobody can tell" is news, and so is the other way round.
        if over(run.state) || a.state == ExecState::Asked || new == run {
            let known = Ack {
                v: V1,
                recorded: false,
            };
            return Ok(answer(&known, Batch::new()));
        }
        let mut batch = new.over(row.place, Some(&row));
        // The box was in use until now.
        let state = self.find::<LeaseStateRow>(&stored::lease_state(&lease.lease), Cut::All);
        if let Some((row, state)) = state.filter(|(_, one)| one.last_used < self.cx.at) {
            let used = LeaseStateRow {
                last_used: self.cx.at,
                ..state
            };
            batch = batch.and(used.over(row.place, Some(&row)));
        }
        let recorded = Ack {
            v: V1,
            recorded: true,
        };
        Ok(answer(&recorded, batch))
    }
}

/// The state of a lease after the word on its create. What was seen since is not taken back by a late word.
fn state_told(told: &UpTold, before: &RentState) -> RentState {
    let unknown = matches!(
        before,
        RentState::Requested
            | RentState::CannotTell { .. }
            | RentState::NeverCreated
            | RentState::Refused { .. }
    );
    if !unknown {
        return before.clone();
    }
    let word = |usual: Name| told.word.clone().unwrap_or(usual);
    match (told.outcome, &told.resource) {
        (UpOutcome::Sent, Some(resource)) => RentState::Starting {
            resource: resource.clone(),
        },
        (UpOutcome::Sent, None) => RentState::Requested,
        (UpOutcome::NotConfirmed, _) => RentState::CannotTell {
            word: word(words::NOT_CONFIRMED),
        },
        (UpOutcome::DefinitelyUnsent, _) => RentState::NeverCreated,
        (UpOutcome::RejectedFinal, _) => RentState::Refused {
            word: word(words::DENIED_BY_PROVIDER),
        },
    }
}
