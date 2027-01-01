// PORTED FROM crates/oneiron-derive/src/lib.rs @ fc850abbb26
//! The `Words` derive, re-exported with its trait by `core_base::register`.

use proc_macro::TokenStream;

mod words;

/// Derives `core_base::register::Words` for an enum of unit variants, one row each, and an
/// inherent `const fn as_str(self)` at the enum's visibility. The enum states the Register's name
/// in `#[register("lower.dotted")]`; each row's name is the one serde writes. The examples, and
/// the compile-time refusals, are on `core_base::register::Words`.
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
