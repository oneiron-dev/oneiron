//! A call that names a voice with no provider: it is a voice of the provider of the role's FIRST bound offer, able
//! or passed over for whatever this machine says of it, and of no other provider. (The doors of a voice written
//! `<provider>/<voice>` are in `gate`.)

use super::fillers::*;
use pack_model_routing::forms::{CallAsked};

fn speak(voice: &str) -> CallAsked {
    CallAsked { voice: Some(voice.to_string()), ..chat() }
}
