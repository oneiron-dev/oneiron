use super::*;

impl PassState<'_> {
    pub(super) fn evaluate(&self, job: &Waiting, probe: bool) -> Result<FitOutcome, Refusal> {
        let blocked = job.before_fit(self.call, &self.caps, &self.capped);
        if !blocked.is_empty() {
            return Ok(FitOutcome::Blocked(blocked));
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
        let offers: Vec<_> = self
            .offers
            .iter()
            .map(|(m, offer)| (*m, self.warm.meets(self.call, job.id, &job.order, offer)))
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
        // Looking ahead must never ask a decider. Only the actual turn may do so.
        let default_only = probe || resident || job.order.limits.machines.len() == 1;
        if let Some(chosen) = choice::choose(
            self.call,
            job.id,
            &job.order,
            &candidates,
            self.options.1,
            default_only,
        ) {
            return Ok(FitOutcome::Ready(chosen));
        }
        Ok(self.no_fit(job, per_machine, resident))
    }
}
