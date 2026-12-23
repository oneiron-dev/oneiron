//! The pack's tests through the Gate and the base host, in ONE test binary. `harness` is the vault with the slate
//! pack beside this one and a server's description file; `sentences` holds one test per sentence of the gate that
//! the core as it is lets through, each named as the sentence or as the half of it that is proved; `module_port`
//! is the port `tools.module` with a pack that fills it; `slate_names` compares the names of the slate's verbs
//! spelled here with the slate pack's own; `fail_closed` holds the doors of what the pack refuses because it cannot honour it yet (an
//! asking mode, a data ceiling, a write's outcome), with a bound login, and the doors of the class rule and the screen.
//! `bound_login_rows` holds the doors of the pack's read rows at the bound login's destination.

mod bound_login_rows;
mod data_ceiling;
mod fail_closed;
mod harness;
mod module_port;
mod qualification;
mod screen_rules;
mod sentences;
mod server_rows;
mod slate_names;
