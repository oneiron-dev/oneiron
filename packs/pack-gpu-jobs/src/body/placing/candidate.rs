use super::*;
use choice::ChoiceOutcome;

impl From<ChoiceOutcome> for FitOutcome {
    fn from(outcome: ChoiceOutcome) -> Self {
        match outcome {
            ChoiceOutcome::Picked(chosen) => Self::Ready(chosen),
            // It waits as for a retry, and the reason names the Setting that says how long.
            ChoiceOutcome::Wait { reask_at, .. } => Self::Blocked(vec![Blocker {
                key: Some(keys::DECIDE_PLACE_WAIT_REASK_MS),
                clears_at: Some(reask_at),
                ..blocker::because(words::RETRY_NOT_BEFORE, None)
            }]),
        }
    }
}

impl PassState<'_> {
    /// The attempt a box was paid for goes to that box alone, once it is proved up and is paired; until then no
    /// home takes it, however long that lasts.
    fn on_its_box(&self, job: &Waiting, rental: &Rental) -> Result<FitOutcome, Refusal> {
        // A run that would be stopped only after the box ends is not started there, and the box is not paid for again.
        let stops = window::cutoff_at(job.terms.as_ref(), &job.order, self.now);
        if stops.is_some_and(|at| at > rental.offer.ends_at) {
            return Ok(FitOutcome::GiveUp(words::WAIT_OVER));
        }
        let Some(machine) = claim::paired(self.call, rental, &self.offers) else {
            let waits = blocker::because(words::BOX_STANDS, None);
            return Ok(FitOutcome::Blocked(vec![waits]));
        };
        let (_, offer) = self
            .offers
            .iter()
            .find(|(offered, _)| *offered == machine)
            .expect("the paired machine offers itself");
        let Some(pinned) = self
            .call
            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, job.order.workload))
        else {
            return Ok(FitOutcome::Skip);
        };
        let offer = self.met(job, offer);
        let blocked = super::place_exit::blockers(
            self.call,
            &self.book,
            job.id,
            &job.order,
            job.terms.as_ref(),
            &pinned,
            machine,
            &offer,
            None,
        )?;
        if !blocked.is_empty() {
            return Ok(FitOutcome::Blocked(blocked));
        }
        let only = [(machine, &*offer)];
        Ok(
            choice::choose(self.call, job.id, &job.order, &only, self.options.1, true)
                .map_or(FitOutcome::Skip, FitOutcome::from),
        )
    }

    pub(super) fn evaluate(&self, job: &Waiting, probe: bool) -> Result<FitOutcome, Refusal> {
        let blocked = job.before_fit(self.call, &self.caps, &self.capped);
        if !blocked.is_empty() {
            return Ok(FitOutcome::Blocked(blocked));
        }
        if let Some(rental) = claim::rental(self.call, job.id, job.next) {
            return self.on_its_box(job, &rental);
        }
        let Some(pinned) = self
            .call
            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, job.order.workload))
        else {
            return Ok(FitOutcome::Skip);
        };
        let resident = pinned.pin.scope_form == crate::fleet::wake::RESIDENT;
        if resident && !super::orders::wake::current(self.call, job.id, &job.order) {
            return Ok(FitOutcome::Blocked(vec![blocker::because(
                words::INVALID_BINDING,
                None,
            )]));
        }
        // A box a claim paid for is no home: it runs the attempt it was paid for and nothing else.
        let offers: Vec<_> = self
            .offers
            .iter()
            .filter(|(_, offer)| !claim::is_paid_box(offer))
            .map(|(m, offer)| (*m, self.met(job, offer)))
            .collect();
        let per_machine: Vec<Vec<Blocker>> = offers
            .iter()
            .map(|(machine, offer)| {
                super::place_exit::blockers(
                    self.call,
                    &self.book,
                    job.id,
                    &job.order,
                    job.terms.as_ref(),
                    &pinned,
                    *machine,
                    offer,
                    None,
                )
            })
            .collect::<Result<_, _>>()?;
        let candidates: Vec<(Id, &OfferRow)> = offers
            .iter()
            .zip(&per_machine)
            .filter(|(_, reasons)| reasons.is_empty())
            .map(|((machine, offer), _)| (*machine, &**offer))
            .collect();
        if candidates.is_empty() {
            return Ok(self.no_fit(job, per_machine, resident));
        }
        // Looking ahead must never ask a decider. Only the actual turn may do so.
        let default_only = probe || resident || job.order.limits.machines.len() == 1;
        let outcome = choice::choose(
            self.call,
            job.id,
            &job.order,
            &candidates,
            self.options.1,
            default_only,
        );
        Ok(outcome.map_or(FitOutcome::Skip, FitOutcome::from))
    }
}
