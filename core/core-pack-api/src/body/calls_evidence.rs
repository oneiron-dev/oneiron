macro_rules! methods {
    () => {
    /// Reads one page of eligible receipt-grouped typed run evidence inside `ask`, gated by the
    /// explicit `gate.read_run_evidence` power (`core_decls::grant::powers::READ_RUN_EVIDENCE`).
    /// Kept separate from `run_of_act` and personal model consent (`models_of_persons_acts`).
    /// Closed default refuses with `pack.no_receipt_read` (`words::NO_RECEIPT_READ`).
    fn run_evidence(&self, ask: &RunWindow) -> Result<RunPage, Refusal> {
        let _ = ask;
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core reads no run evidence for a body",
        ))
    }
    /// Binds derived rows at `anchor` to the opaque backing sources named by `refs` so an erase
    /// of those sources reaches the anchor. Closed default refuses with `pack.no_receipt_read`
    /// (`words::NO_RECEIPT_READ`) and grants no permission by default.
    fn bind_run_source(&self, anchor: &RowKey, refs: &[EvidenceRef]) -> Result<Batch, Refusal> {
        let _ = (anchor, refs);
        Err(Refusal::new(
            words::NO_RECEIPT_READ,
            "this core binds no run evidence source for a body",
        ))
    }
    };
}
pub(super) use methods;
