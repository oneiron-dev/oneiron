macro_rules! methods {
    () => {
        /// The recorded selection of a dispatch child, for authenticated agentdef
        /// reads and save only. No authority travels in these bytes.
        fn fork_context(&self, _child: Id) -> Result<Option<Vec<u8>>, Refusal> {
            Ok(None)
        }
    };
}
pub(super) use methods;
