//! [`modules!`] expands into the host-home tests that share the `all` test program.

include!(concat!(env!("OUT_DIR"), "/modules.rs"));
