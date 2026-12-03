//! The pack's tests through the Gate and the base host, in ONE test binary: every change of the core reaches these
//! tests, and each test target is one more link of the Gate and the host. `harness` is the vault and the
//! controlled mail service they share; `gate_g2` holds one test per sentence of gate G2; `real_vault` what every
//! pack owes and the send's rules; `fetch_rules` the rules of the copy.

mod fetch_callers;
mod fetch_rules;
mod gate_g2;
mod harness;
mod outgoing_heard;
mod parts;
mod real_vault;
