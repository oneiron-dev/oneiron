//! The tests of core-gate's `call` that lean on G1 or the walk, under the module path they had there.

pub(crate) use core_gate::call::*;
#[allow(unused_imports)]
use crate::commit::{self, KeptCall};
#[allow(unused_imports)]
use crate::effect::{Carried, CarriedRow, JournalFacts};
#[allow(unused_imports)]
use crate::judge::{self, FirstProof, Judged, Money, ProvedActor, Waits};
#[allow(unused_imports)]
use crate::life::{ActMove, ActState, GATE_LIFE};
#[allow(unused_imports)]
use crate::types::{
    ActHeader, CallAnswer, CallId, CallReq, CommitDone, CommitPlan, CoreFacts, HeldId, Origin, ReadState, Receipt,
    ReceiptEnd, Times,
};
#[allow(unused_imports)]
use crate::verbs::{VerbBody, VerbRow};
#[allow(unused_imports)]
use crate::Gate;
#[allow(unused_imports)]
use core_base::fingerprint::Id;
#[allow(unused_imports)]
use core_base::register::{Name, Refusal};
#[allow(unused_imports)]
use core_checkin::port::sureness_question;
#[allow(unused_imports)]
use core_checkin::{GoBasis, GuardedEffect, Here};
#[allow(unused_imports)]
use core_decls::grant::{Holder, HolderKind};
#[allow(unused_imports)]
use core_grant::Allowed;
#[allow(unused_imports)]
use core_line::{CallerHoldAnswer, HeldFor, HoldAnswer, HoldId, HoldRequest, NotHappened, ThisMachine, Unit};
#[allow(unused_imports)]
use core_machine::MachineId;
#[allow(unused_imports)]
use core_pack_api::{AnswerNotAtHand, AskedToRead};
#[allow(unused_imports)]
use core_people::Challenge;
#[allow(unused_imports)]
use core_rows::scope::Place;
#[allow(unused_imports)]
use core_rows::store::{Batch, Expected, Marker, RowKey, View};
#[allow(unused_imports)]
use core_setting::SettingPlace;
#[allow(unused_imports)]
use core_vault::SignedAct;
#[allow(unused_imports)]
use std::collections::BTreeSet;

#[cfg(test)]
mod act_seed_tests;
#[cfg(test)]
pub(crate) mod bytes_tests;
#[cfg(test)]
mod staged_on_disk_tests;
#[cfg(test)]
mod fill_tests;
#[cfg(test)]
mod hook_enqueue_tests;
#[cfg(test)]
mod hook_narrower_tests;
#[cfg(test)]
mod hook_own_tests;
#[cfg(test)]
mod hook_reach_tests;
#[cfg(test)]
mod hook_rewrite_tests;
#[cfg(test)]
mod logged_read_tests;
#[cfg(test)]
pub(crate) mod secret_scan_tests;
