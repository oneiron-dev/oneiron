//! The forms of the core's own verbs, walked for the door (the FormWalker seam, `core_pack_api::forms`).
//!
//! Each notion's file lists the forms its verbs name, once each, in `forms`: the Rust type a form's bytes are the
//! postcard bytes of, or that the form is bytes taken as they come. [`all`] walks them all, part A then part B. A form
//! name two notions share is listed by the notion whose prefix it carries.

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
