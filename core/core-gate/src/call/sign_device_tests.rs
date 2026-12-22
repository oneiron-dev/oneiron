//! The door of "sign this first" for an act of a use that writes a dual record (the outside reading of the
//! signatures' second run, call/sign.rs:283): what a caller's own device hands in is judged by that device key's
//! trusted pins, for the use the frame was asked for.

use super::*;
use core_rows::scope::Moment;
use core_secret::{Keystore, SignatureUse, SignerKeys};
use core_setting::{SettingActPayload, SettingPlace, SlotWrite};
