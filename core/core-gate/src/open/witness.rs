//! Card T27, the witness at the door: `open` hands the Store's one writer the keystore's witness key.

use crate::open::{OpenArgs, Start, StoreAt};
use crate::types::{Ports, Times};
use crate::Gate;
use core_base::fingerprint::Id;
use core_rows::scope::Moment;
