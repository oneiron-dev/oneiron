macro_rules! slot_act_random {
    () => {
        // Needs HEALTH-RANDOM and ESIGN-LINK: the n-th draw of the act's seed, for this pack.
        fn act_random(&self) -> Result<[u8; 32], Refusal> {
            let (seed, next) = &self.random;
            let n = next.get();
            next.set(n.saturating_add(1));
            Ok(*core_base::fingerprint::Id::of(
                super::PURPOSE_ACT_RANDOM,
                &[seed, self.pack.as_str().as_bytes(), &n.to_le_bytes()],
            )
            .as_bytes())
        }
    };
}
pub(super) use slot_act_random;

macro_rules! slot_act_spent_micros {
    () => {
    // Need RANK-N2: measured on the host's steady clock since the body was handed its act, rounded down to whole
    // milliseconds: a finer grain would let a body time a read or an inner call.
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        let now = self
            .gate
            .try_borrow()
            .ok()
            .and_then(|gate| gate.ports.steady_micros());
        match (self.started, now) {
            (Some(started), Some(now)) => Ok(now.saturating_sub(started) / 1_000 * 1_000),
            _ => Err(Refusal::new(
                core_pack_api::words::NO_ACT_TIME,
                "the host handed this vault no steady clock, so the time of an act is not measured",
            )),
        }
    }
    };
}
pub(super) use slot_act_spent_micros;

macro_rules! slot_reads_end_by {
    () => {
        // The other half of need RANK-N2: the act's own view holds the end, on the clock `act_spent_micros` reads and
        // from the same moment, and asks it within every read of Memory's the body makes from here on.
        fn reads_end_by(&self, deadline_ms: Option<u64>) -> Option<u64> {
            let ms = [deadline_ms, self.deadline_ms]
                .into_iter()
                .flatten()
                .min()?;
            let clock = self.gate.try_borrow().ok()?.ports.step_clock()?;
            let end = self.started?.saturating_add(ms.saturating_mul(1_000));
            self.header.memory.act_view().end_reads_at(clock, end);
            Some(ms)
        }
    };
}
pub(super) use slot_reads_end_by;

macro_rules! slot_guest_span {
    () => {
        fn guest_span(&self, phase: core_rows::time::GuestPhase) -> core_rows::time::GuestSpan {
            self.gate
                .try_borrow()
                .ok()
                .and_then(|gate| {
                    gate.steps_now
                        .as_ref()
                        .map(|(_, steps)| steps.guest_span(phase))
                })
                .unwrap_or_else(core_rows::time::GuestSpan::off)
        }
    };
}
pub(super) use slot_guest_span;
