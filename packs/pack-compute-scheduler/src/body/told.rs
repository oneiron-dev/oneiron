//! What a provider's pack says of a create or a command it sent: taken from the pack that was asked, in its own act,
//! about exactly what it was asked for. It moves the attempt and the lease, and frees no money.

use super::leased::Leased;
use super::{Cut, Entry, answer, refuse};
use crate::forms::kit::idem;
use crate::forms::rent::{Ack, ExecState, ExecTold, RentState, RequestCtx, UpOutcome, UpTold};
use crate::forms::stored::{self, Kept};
use crate::forms::{
    AttemptPhase, BoxUsageRow, DomainRow, DomainStatus, ExecRow, LeaseRow, NoticeRow, V1,
};
use crate::leak;
use crate::names::{verb, words};
use crate::permit::Move;
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::Batch;

fn not_its_own() -> Refusal {
    let why = "the word is not about what this provider was asked for";
    refuse(words::NOT_THE_PROVIDER, why)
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
        let mut it = Leased::of(self, &a.create_key).ok_or_else(not_its_own)?;
        if a.effect != it.made.effect || !self.said_about(&a.ctx, teller, &it.made) {
            return Err(not_its_own());
        }
        if a.resource.as_ref().is_some_and(|one| !it.is_its_box(one)) {
            return Err(refuse(words::BAD_FORM, "the box is not that of the create"));
        }
        let (stands, now) = (a.outcome == UpOutcome::Sent, self.cx.at);
        let guard = it.made.row_key();
        if it.is_given_back() {
            // Its hold was given back because nothing was made, and now something was. Nothing pays for it: nothing
            // new starts on the balance until the Owner looked, and the box is ended.
            if !stands || it.made.resource.is_some() {
                return Ok(ack(false, Batch::new()));
            }
            it.made.resource = a.resource.clone();
            let batch = it
                .writes()
                .and(self.quarantined([it.made.billing_domain]))
                .and(self.noticed(&it.made, words::EXCESS, &it.made.key.place));
            return Ok(ack(true, batch).arming(verb::LEASE_EXPIRE, guard, now));
        }
        let digest = it.permit.plan.as_ref().map(idem::offer_digest);
        if !it.is_its_round() || digest != Some(a.offer_digest) {
            return Err(not_its_own());
        }
        if it.made.gone_at.is_some() {
            return Ok(ack(false, Batch::new()));
        }
        it.moved(
            match it.permit.phase {
                // It was told as not taken, and is there after all.
                AttemptPhase::AwaitInvoice if stands => Move::Stands,
                _ => Move::Told(a.outcome),
            },
            now,
        );
        if it.made.resource.is_none() {
            it.made.resource = a.resource.clone();
        }
        if let Some(state) = it.state.as_ref().map(|one| state_told(&a, &one.state)) {
            it.saw(state);
        }
        if !it.is_changed() {
            return Ok(ack(false, Batch::new()));
        }
        let said = ack(true, it.writes());
        // What was taken back while nobody knew of it is ended now that it is known to stand.
        Ok(if stands && it.permit.cancel.is_some() {
            said.arming(verb::LEASE_EXPIRE, guard, now)
        } else {
            said
        })
    }

    /// Nothing new draws on these balances until the Owner enrols their accounts again.
    pub(super) fn quarantined(&self, domains: impl IntoIterator<Item = Id>) -> Batch {
        let mut batch = Batch::new();
        for domain in domains {
            let found = self.find::<DomainRow>(&stored::domain(&domain), Cut::All);
            let Some((row, one)) = found else { continue };
            // One on which every lease ends is not to end fewer.
            if matches!(one.status, DomainStatus::Open | DomainStatus::StopNew) {
                let shut = DomainRow {
                    status: DomainStatus::Quarantined,
                    epoch: one.epoch.saturating_add(1),
                    ..one
                };
                batch = batch.and(shut.over(row.place, Some(&row)));
            }
        }
        batch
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
        let mut it = Leased::of(self, &lease.create_key).ok_or_else(not_its_own)?;
        let run = self.find::<ExecRow>(&stored::exec(&lease.lease, &a.exec_id), Cut::All);
        let (row, run) = run.ok_or_else(not_its_own)?;
        if !self.said_about(&a.ctx, teller, &it.made) {
            return Err(not_its_own());
        }
        let new = ExecRow {
            state: a.state,
            exit: a.exit,
            took_ms: a.took_ms,
            out_len: a.out_len.max(run.out_len),
            ..run.clone()
        };
        // The first end that is told stands.
        if leak::is_over(run.state) || a.state == ExecState::Asked || new == run {
            return Ok(ack(false, Batch::new()));
        }
        // The box was in use until now.
        if let Some(state) = &mut it.state {
            state.last_used = state.last_used.max(self.cx.at);
        }
        Ok(ack(true, new.over(row.place, Some(&row)).and(it.writes())))
    }
}

fn ack(recorded: bool, batch: Batch) -> Answer {
    answer(&Ack { v: V1, recorded }, batch)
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
