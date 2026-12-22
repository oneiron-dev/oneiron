macro_rules! methods {
    () => {
    /// Calls one operation of a port, the ONE way a body reaches a port (card T12). The answer is one of three, by
    /// the reach the operation declares: answered while the body runs (an operation inside the vault's machines, or a
    /// read outside, which the Gate sends inside the act and records as leaving before it leaves); journalled with
    /// the act, for an effect outside, whose outcome reaches the pack later under the key answered here, at the
    /// entry the verb names in `on_outcome`; or refused. An operation the verb did not list in `VerbDecl::ports` is
    /// refused with a word that names the missing line. An effect to people carries the envelope it was admitted
    /// with (`bound`), and the Gate compares that envelope again before the request leaves.
    ///
    /// An operation inside the vault's machines is filled by ONE pack, which the call names
    /// ([`PortCall::filled_by`]; need G1). The Gate runs that pack's entry for the operation (`VerbDecl::fills`)
    /// as an act of its own inside this one, and answers with the entry's output, or that it is held
    /// ([`PortAnswer::Held`]). The entry is handed: its own name, which says the operation; `request`, as the
    /// arguments of an input frame the Gate makes (no place, audience, payer, amount or recipient of the caller's
    /// reaches the frame); and an [`ActContext`] of its own act at the caller's place, with the filler's Settings.
    /// It can NOT reach: the caller pack's rows or Settings (its view is its own, narrowed by the Gate for its own
    /// act), the caller's view, or any port operation or verb beyond what its own declaration lists. Its writes
    /// are its own act's batch. Every holder on the way of the caller's act stays a holder of the entry's act and the
    /// filler is added: the entry's power is asked of the filler pack's own Grant alone (the declared port line is
    /// the leave to reach this ONE entry, so a filler gives its entry's power to no role), the sights of every
    /// holder and of the caller's audience narrow the entry's view, and each onward call of the entry is judged
    /// under all of them. A pack on the way that holds a Grant must hold one that reaches the act's place: a caller
    /// limited to one place cannot have a filler act at another. One call of an operation in one act is bound to
    /// the first filler and request that landed in it: asked again with another, it is refused
    /// (`gate.fill_changed`). An entry that writes is done once per call of the caller's act. An entry that only READS
    /// keeps no answer: it runs again whenever the caller's body runs again (after a hold, a refusal, a reopen), so
    /// a read entry must be safe to run twice.
    /// A pack that is named and does not fill the operation, is not installed, is switched off or was removed is
    /// refused with a word that says what is missing; no other filler answers in its place.
    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer;
    /// Need MR-8 of the fan-out: the outcome of the fill THIS act already started for the operation and the filler
    /// `call` names, as [`CoreCalls::call_port`] answers it when the act runs again: answered, held, done with its
    /// answer not at hand, or refused (`gate.fill_changed` when that fill was bound to another filler). The fill
    /// asked for is the one the NEXT `call_port` of that operation in this run would find (before any call of it:
    /// the first). `None`: this act started none that stands; a refused fill, and a fill whose entry only reads,
    /// leave none. It STARTS NOTHING and takes no number: the next `call_port` finds the same fill.
    /// Need MR-9: a kept answer of a fill whose entry read rows is judged as `call_port` judges it on a run again (the
    /// caller judged again, every row the fill read given by today's view, every source proved), for the request the
    /// fill was STARTED with, so a body whose request would read otherwise now (a row it was made from changed in a
    /// hold) is handed the answer of its own fill.
    /// It can NOT tell of a fill another act started, the request a fill was started with, or the answer of a fill
    /// the act's own rules would withhold from `call_port`; it runs no entry and opens no ask. No default body: a
    /// core that answered `None` without looking would hand a pack a fill it may start a second time.
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer>;
    };
}
pub(super) use methods;
