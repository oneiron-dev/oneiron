//! The owner's ruling ERASE-WAIT (2 Dec 2026): with two or more Owners an erase or a vault's delete goes on its
//! ordinary confirm; the wait is the Setting `checkin.veto_window_ms`, off by default.

use super::*;

/// The default of the key, as its declaration gives it to every vault.
fn default_window() -> u64 {
    let decl = setting_keys().into_iter().find(|k| k.name == keys::VETO_WINDOW_MS).expect("Check-in declares the window");
    u64::try_from(decl.default.as_int().expect("a length")).expect("not below 0")
}
