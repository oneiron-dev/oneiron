macro_rules! slot_read_as_viewer {
    () => {
        fn read_as_viewer(
            &self,
            verb: &Name,
            input: &[u8],
        ) -> Result<core_pack_api::ViewRead, Refusal> {
            view_read::read(self, verb, input)
        }
    };
}
pub(super) use slot_read_as_viewer;
