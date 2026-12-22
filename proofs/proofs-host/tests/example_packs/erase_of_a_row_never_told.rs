//! An ERASE is told to a pack that hears the row's kind whether or not the pack was told of the row before (the
//! packs' need VOL-HEARD-ERASE), from a pack's seat: a note from before the pack's install, erased after it. A
//! plain delete of such a row stays untold.

use super::heard_change::{build, heard_in, put};
use super::library::{self, BareArgs, verbs};
use super::{home, labels, shelf_watch};
use core_pack_api::decls::grant::HolderKind;
use proofs_host::{Build, Vault};
