//! Tests of the core wave's third run: the device class a joining host declares is inside its proof
//! of possession, and the kinds that end a machine's standing named one by one.

use crate::acts::*;
use crate::pairing::*;
use crate::settings::{allows_removing_last_full_copy, setting_keys};
use crate::tests::{PLAIN, World, word};
use crate::*;
use core_grant::Reach;
use core_people::{ActDraft, PersonKind};
use core_rows::act::FoldRule;
use core_setting::{ActProofs, Actor, Doubt, KeyTable, SettingActPayload, SettingFold, SettingHanded, SettingPart, SettingPlace, SlotId, SlotWrite};
use core_decls::setting::Value;
use core_vault::SignedAct;
use std::collections::BTreeSet;
