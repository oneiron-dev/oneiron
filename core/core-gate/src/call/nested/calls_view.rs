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

macro_rules! gate_viewer_disclosure_helpers {
    () => {
        /// Active `scope.disclosure_profile` in force at the vault for viewer reads and stream
        /// revalidation (defaults and fails closed to `MeetAllReaders`).
        pub(crate) fn disclosure_profile_in_force(
            &self,
        ) -> core_scope::disclosure::DisclosureProfile {
            view_read::disclosure_profile_for_calls(self)
        }
    };
}
pub(super) use gate_viewer_disclosure_helpers;
