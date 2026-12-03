//! The pack's tests through the Gate and the base host, in ONE test binary. `harness` is the vault with the slate
//! pack beside this one and a server's description file; `sentences` holds one test per sentence of the gate that
//! the core as it is lets through, each named as the sentence or as the half of it that is proved; `module_port`
//! is the port `tools.module` with a pack that fills it; `slate_names` compares the slate forms spelled here with
//! the slate pack's own.

mod data_ceiling;
mod harness;
mod module_port;
mod qualification;
mod screen_rules;
mod sentences;
mod server_rows;
mod slate_names;
