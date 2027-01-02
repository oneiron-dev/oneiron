//! Code as documents in the vault (ARCH-0050, ARCH-0068 Phase B): one text document for each edited file, a tree of
//! them pinned at a tested frontier, and real stock Git on both sides of it.
//!
//! - [`weave`]: the file documents. Every letter is an operation of Memory's own document law
//!   (`core_memory::text_ops`), kept in a Store; this module keeps no second copy of that law.
//! - [`roundtrip`]: a frontier written as Git objects, and a stock `git push` read back into operations.
//! - [`read_stack`]: the checkout-free reads of a pinned snapshot, L0 to L3.
//! - [`overlap_wake`]: who is woken when two writers' spans meet. Advice beside the symbol holds, never in their place.
//!
//! - [`cli`]: all of it as `code-weave <verb>` of the host program, over a closed vault, or for reading beside a host.
//!
//! WHAT IT IS NOT YET: no verb of the Gate reaches this module. It writes through the Store's write handle it is given,
//! so whoever opens it has judged the act first; opened with none ([`weave::CodeWeave::open_read_only`]) it only reads.

pub mod cli;
pub mod git_object;
pub mod overlap_wake;
pub mod read_stack;
pub mod roundtrip;
pub mod weave;

#[cfg(test)]
mod weave_tests;
