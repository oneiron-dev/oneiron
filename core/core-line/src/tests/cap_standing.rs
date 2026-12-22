//! The cap read through Setting's standing (card T30 and the read's worst standing): a row of the chain that Setting
//! cannot vouch for makes the line read zero, whichever place holds it and whatever a healthy row elsewhere says; the
//! largest number is a finite cap.

use super::*;
use core_setting::{SettingPlace};

/// The two places of the chain of a line's cap: the line's item and the vault.
fn places(line: &LineId) -> [SettingPlace; 2] {
    [cap_place(line), SettingPlace::Vault]
}
