//! The core's postcard and raw-byte forms. When verbs from different modules
//! share a form name, the module that owns its prefix registers it once.

use crate::core_body::{part_a, part_b};
use core_pack_api::forms::FormWalker;

/// Walks every form a verb of the core names, once each.
pub fn all(w: &mut impl FormWalker) {
    part_a::memory::forms(w);
    part_a::scope::forms(w);
    part_a::setting::forms(w);
    part_a::pack::forms(w);
    part_a::project::forms(w);
    part_a::schedule::forms(w);
    part_b::people::forms(w);
    part_b::grant::forms(w);
    part_b::grant_pact_resign::forms(w);
    part_b::grant_pact_scoped::forms(w);
    part_b::grant_hosted_guests::forms(w);
    part_b::grant_pact_disconnect::forms(w);
    part_b::act_switch::forms(w);
    part_b::machine::forms(w);
    part_b::secret::forms(w);
    part_b::line::forms(w);
    part_b::checkin::forms(w);
    part_b::oauth::forms(w);
    part_b::replica::forms(w);
    part_b::replica_versions::forms(w);
    part_b::vault::forms(w);
    part_b::pack_tap::forms(w);
}
