macro_rules! slot_fork_context {
    () => {
        fn fork_context(
            &self,
            child: core_base::fingerprint::Id,
        ) -> Result<Option<Vec<u8>>, Refusal> {
            self.recorded_fork(child)
        }
        fn settled(&self) -> bool {
            self.settled
        }
    };
}
pub(super) use slot_fork_context;
