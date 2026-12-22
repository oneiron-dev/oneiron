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
    };
}
pub(super) use methods;
