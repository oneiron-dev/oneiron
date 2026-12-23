macro_rules! methods {
    () => {
        /// The recorded selection of a dispatch child, for authenticated agentdef
        /// reads and save only. No authority travels in these bytes.
        fn fork_context(&self, _child: Id) -> Result<Option<Vec<u8>>, Refusal> {
            Ok(None)
        }

        /// Row agent-saves-a-document-version: true when this act was asked about and goes on because its ask was
        /// answered. What it was asked on may have moved since, so a body that compares what it writes on with what
        /// stands may join the two here and still refuse a call that nobody was asked about. It tells nothing of the
        /// ask or of who answered, and it grants nothing: the act was judged again before the body runs.
        fn settled(&self) -> bool {
            false
        }
    };
}
pub(super) use methods;
