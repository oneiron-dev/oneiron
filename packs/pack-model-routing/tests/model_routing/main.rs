//! The pack's tests through the Gate and the base host, in ONE test binary. `fillers` is two small packs that fill
//! the port `model.slot` (as `model-wire` and `local-inference` will) and the vault they share; `gate` holds one
//! test per sentence of the pack's gate that the core can carry; `owed` what every pack owes; `held_fill` a filler that asks a person first; `outside_agent` an offer no walk hands a call to; `provider_host` the doors of where a provider is reached; `voice` whose offers a call that names a voice is handed to.

mod bound_row;
mod fillers;
mod gate;
mod held_fill;
mod outside_agent;
mod owed;
mod held_first_caller;
mod provider_host;
mod voice;
