//! A pack's role preset on the second machine of a vault, after the receive that brought the pack in (the
//! fan-out's need SKILL-N3), through two base hosts: the `library` pack gives a member its writes and reads.

use super::home;
use super::library::{self, PageArgs, verbs};
use core_pack_api::base::fingerprint::Id;
use proofs_host::{Build, Vault, done};
