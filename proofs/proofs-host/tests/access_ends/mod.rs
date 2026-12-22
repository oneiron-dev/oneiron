//! How long a Grant lasts, through the Gate's door on a rooted vault (the design's chapter on handing someone
//! access, row S19 of the re-check): a Delegate's end is the one its giver writes, with no ceiling of the core's,
//! and that end binds; a Delegate may have no end; a person's ordinary Grant may carry an end, and it binds.

use crate::vault_place;
use core_gate::types::CallAnswer;
use core_grant::fold::Give;
use core_grant::{EndChoice, GrantKind, Reach};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::scope::Moment;
use proofs_host::{Build, Vault};
use std::collections::BTreeSet;

const DAY_MS: u64 = core_pack_api::decls::schedule::DAY_MS;
const GIVE: Name = Name::new("grant.give");
const SHOW: Name = Name::new("grant.show");
