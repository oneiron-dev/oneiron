/// Secret-taint classification of bytes or a stored blob, exposing no secret bytes, ids or handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlobTaint {
    Clean,
    TaintedLive,
    TaintedStale,
}

macro_rules! methods {
    () => {
    /// Need MR-SAID-DROP of the core wave: the first pattern of Secret's scan (N7) that `content` holds, by its
    /// name, read as the Gate reads what an act puts (each field of stored bytes, and the bytes as they are), with
    /// the pattern the act's Setting allows left out; `Ok(None)`: none. A body drops a value shaped like a key
    /// BEFORE it puts it in a row or a kept answer, which the Gate would refuse whole.
    /// It can NOT change what the Gate scans or allows: the act's puts are scanned again at its end, whatever this
    /// answered; it reads nothing of the vault and keeps nothing of `content`. The default body refuses
    /// (`pack.no_secret_scan`).
    fn first_secret_pattern(&self, content: &[u8]) -> Result<Option<Name>, Refusal> {
        let _ = content;
        Err(Refusal::new(
            words::NO_SECRET_SCAN,
            "this core runs no secret scan for a body",
        ))
    }
    /// Classifies an in-memory byte slice for secret taint (`Clean`, `TaintedLive`,
    /// `TaintedStale`), exposing no secret bytes, ids or handles. Default: `pack.no_secret_scan`.
    fn bytes_taint(&self, content: &[u8]) -> Result<BlobTaint, Refusal> {
        let _ = content;
        Err(Refusal::new(
            words::NO_SECRET_SCAN,
            "this core runs no secret scan for a body",
        ))
    }
    /// Classifies the entire stored blob bound to `(row, hash)` inside the core using the act's
    /// narrowed view and blob binding (`gate.no_such_large_bytes` if hidden, unbound, or absent),
    /// without handing bytes to the body. The default body refuses (`pack.no_secret_scan`).
    fn blob_taint(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
    ) -> Result<BlobTaint, Refusal> {
        let _ = (view, row, hash);
        Err(Refusal::new(
            words::NO_SECRET_SCAN,
            "this core runs no secret scan for a body",
        ))
    }
    };
}
pub(super) use methods;
