//! The pack's tests through the Gate and the base host, in ONE test binary. `harness`: the vault with the notes
//! pack (the rows a set is cut from) and this pack; `gate`: one test per sentence of the brief's section 6 that can
//! pass on the core as it is; `owed`: the four tests every pack owes.

mod gate;
mod harness;
mod owed;
