macro_rules! methods {
    () => {
    /// The outcome of the named send ([`named`]) THIS filler act started before it was held, as
    /// the core kept it for the act's run again: finished with the answer its pack's reader made,
    /// failed before it left, or unknown. `None`: this act started no named send that stands; the
    /// default says so, as does every core that starts none. It STARTS NOTHING and sends nothing.
    /// It can NOT tell of a named send another act started, nor hand the far side's own bytes.
    fn named_outcome(&self) -> Option<named::Outcome> {
        None
    }

    /// The typed outcome of the duplex awaited send ([`duplex`]) THIS act started before it was
    /// held, consumed once on its rerun: terminal, pre-create unavailability, cut after possible
    /// send, cancelled, or unknown. `None`: no duplex send stands, or it was already consumed.
    /// Starts nothing and sends nothing.
    fn duplex_outcome(&self) -> Option<duplex::Outcome> {
        None
    }
    };
}
pub(super) use methods;
