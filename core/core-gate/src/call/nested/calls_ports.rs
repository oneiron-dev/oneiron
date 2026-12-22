macro_rules! slot_call_port {
    () => {
        fn call_port(
            &self,
            call: &PortCall,
            request: &[u8],
            bound: Option<&BoundEnvelope>,
        ) -> PortAnswer {
            match self
                .no_carried_answer_held()
                .and_then(|()| self.port_call(call, request, bound))
            {
                Ok(answer) => answer,
                Err(refusal) => PortAnswer::Refused(refusal),
            }
        }
    };
}
pub(super) use slot_call_port;

macro_rules! slot_fill_outcome {
    () => {
        // Need MR-8 of the fan-out: the fill this act already started, read and never started.
        fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
            self.fill_outcome_read(call)
                .unwrap_or_else(|refusal| Some(PortAnswer::Refused(refusal)))
        }
    };
}
pub(super) use slot_fill_outcome;
