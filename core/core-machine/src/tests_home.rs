//! Card T13: "the machine that made the vault is the home until the home moves". The one answer is
//! [`MachinePart::effective_home`]; a machine that is put out stops being the home at once.

use crate::acts::*;
use crate::pairing::LinkAnswer;
use crate::tests::{PLAIN, World};
use crate::*;
use core_grant::Reach;
use core_people::ActDraft;
