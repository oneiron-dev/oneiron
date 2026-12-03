//! The pack's tests through the Gate and the base host, in ONE test binary. `harness` is the vault with the slate
//! pack beside this one and a server's description file; `sentences` holds one test per sentence of the gate that
//! the core as it is lets through, each named as the sentence or as the half of it that is proved; `module_port`
//! is the port `tools.module` with a pack that fills it.

mod harness;
mod module_port;
mod sentences;
