//! The heal pack through the Gate and the base host, in ONE test binary. `harness` is the rooted vault with `tasks`
//! and this pack installed by the core's verb and one tick; `gate` holds one test per sentence of the pack's gate
//! that the core lets pass, named as the sentence; `owed` what every pack owes; `forms_match` compares the forms of
//! `tasks` this pack spells again with that pack's own, byte for byte.

mod forms_match;
mod gate;
mod harness;
mod owed;
