macro_rules! methods {
    () => {
    /// Write-side typed run observation emitted by a producer body (`ProducerFact::Task`,
    /// `::Start`, `::Finish`, `::Plan`). The core binds it to the current act's receipt, proved
    /// actor, place, and moment. Default is a no-op on hosts that record no measurements.
    fn note_run_fact(&self, fact: ProducerFact) {
        let _ = fact;
    }
    };
}
pub(super) use methods;
