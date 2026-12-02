//! The pack's tests through the Gate and the base host, in ONE test binary. `fillers` is two small packs that fill
//! the port `model.slot` (as `model-wire` and `local-inference` will) and the vault they share; `gate` holds one
//! test per sentence of the pack's gate that the core can carry; `owed` what every pack owes.

mod fillers;
mod gate;
mod owed;
mod held_first_caller;
