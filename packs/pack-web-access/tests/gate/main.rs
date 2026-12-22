//! The pack in a real, rooted vault through the Gate and the base host, in ONE test binary. `harness` is the vault
//! and a renderer pack standing in for a browser that fills `web.render`; `sentences` holds the sentences of the
//! gate that can be proved on the core as it is; `paid_search` a search at a provider that charges for it; `owed` what
//! every pack owes.

mod answers;
mod harness;
mod host_exit;
mod one_floor;
mod owed;
mod paid_search;
mod private_text;
mod sentences;
