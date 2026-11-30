// PORTED FROM crates/oneiron-derive/src/lib.rs @ fc850abbb26
//! The proc macro of `core-base`. The derive's trait, the documentation of its rule and its
//! examples live in `core_base::register`, which re-exports the derive; the code the derive
//! writes names that crate. No crate but `core-base` names this one.
//!
//! - `Words` (module `words`): `core_base::register::Words`, a closed list of names declared once.

use proc_macro::TokenStream;

mod words;

/// Derives `core_base::register::Words` for an enum of unit variants, one row each, and an
/// inherent `const fn as_str(self)` at the enum's visibility. The enum states the Register's name
/// in `#[register("lower.dotted")]`; each row's name is the one serde writes. The examples, and
/// the six cases it refuses at compile time, are on `core_base::register::Words`.
///
/// The code it writes names `::core_base`. A crate that reaches `core-base` only through another crate says
/// where, as serde's derive does: `#[words(crate = "core_pack_api::base")]` in a pack.
// CHOICE[derive-examples-on-the-trait]: the old derive crate ran its examples against the trait's
// crate through a dev-dependency. Here they are on the trait, so this crate names nothing above it.
#[proc_macro_derive(Words, attributes(register, words))]
pub fn derive_words(input: TokenStream) -> TokenStream {
    let input = syn::parse_macro_input!(input as syn::DeriveInput);
    words::expand(&input)
        .unwrap_or_else(syn::Error::into_compile_error)
        .into()
}
