//! The one test program of host-home: each file `tests/<stem>.rs` is its module `<stem>`, so the test `x` of
//! `tests/foo.rs` is `foo::x` here. `hosts/home/Cargo.toml` sets `autotests = false`, so `cargo test -p host-home
//! --test all` runs them all without auto-linking every file as its own binary. The package `proofs-home-all`
//! makes the list from the folder at each build: no line here names a file. The files `tests/own_process.txt`
//! names keep a process of their own and are no module of this program.

#[cfg(target_os = "macos")]
mod mac_session;

proofs_home_all::modules!();
