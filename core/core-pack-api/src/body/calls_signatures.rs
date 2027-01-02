macro_rules! methods {
    () => {
        /// Whether an Ed25519 signature (`signature`, 64 bytes) of public key `key` (32 bytes)
        /// stands over `message` under strict RFC 8032 verification.
        /// Returns `None` when this core does not expose signature verification.
        ///
        /// `Some(false)` also for a key or a signature of another length, a weak or a non-canonical one. It reads
        /// nothing of the vault and says nothing of WHOSE the key is: the caller compares it with one it was told to trust.
        fn signature_stands(
            &self,
            _key: &[u8],
            _message: &[u8],
            _signature: &[u8],
        ) -> Option<bool> {
            None
        }
    };
}
pub(super) use methods;
