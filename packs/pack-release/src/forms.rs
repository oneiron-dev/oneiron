//! The forms the three verbs name. Each Rust type stands beside the rules that read it; this file only names them.
//! All deny unknown fields at the door, and all are postcard inside, fields in the order written there.

use crate::admission::Pair;
use crate::filing::Filing;
use crate::inspection::{Inspection, Lookup};
use core_pack_api::FormWalker;

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;

    /// The input of `release.file`: a manifest and the checker's verdict.
    pub const FILING: Name = Name::new("release.form.filing");
    /// A request and one revision of it: the output of `release.file`, and both sides of `release.publish`.
    pub const PAIR: Name = Name::new("release.form.pair");
    /// The input of `release.read`.
    pub const LOOKUP: Name = Name::new("release.form.lookup");
    /// The output of `release.read`.
    pub const INSPECTION: Name = Name::new("release.form.inspection");
}

/// Walks every form the declaration names, once each.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<Filing>(names::FILING);
    w.form::<Pair>(names::PAIR);
    w.form::<Lookup>(names::LOOKUP);
    w.form::<Inspection>(names::INSPECTION);
}
