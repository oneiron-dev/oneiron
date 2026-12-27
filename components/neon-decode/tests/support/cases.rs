// SPDX-License-Identifier: Apache-2.0
// Keep helpers private to each module, but register its tests at the crate
// root so existing libtest names (including --exact filters) stay unchanged.
// Each case is a pub(super) function returning () or the suite's Result<()>.
macro_rules! cases {
    ($module:ident, $path:literal, $($(#[$attr:meta])* $case:ident,)+) => {
        #[path = $path]
        mod $module;
        $(
            $(#[$attr])*
            #[test]
            fn $case() -> impl std::process::Termination {
                $module::$case()
            }
        )+
    };
}
