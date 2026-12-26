//! The modules of host-home's one test program `all` (`hosts/home/tests/all/main.rs`), made from the folder
//! `hosts/home/tests` at each build by this package's `build.rs`: `all` is `proofs_home_all::modules!();` and names
//! no file itself.

include!(concat!(env!("OUT_DIR"), "/modules.rs"));
