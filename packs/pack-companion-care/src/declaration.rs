//! The declaration of the care pack: a name, no body, one kind and six keys. No verb, no job, no hook, nothing
//! heard, no port offered or filled, no Grant asked for itself, no role preset (only the person gives the power to
//! read their profile), no words of its own, no file, no outside request.

use crate::{PACK, keys, kinds};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY};
use core_pack_api::rows::store::{DocumentForm, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The core's kind of a person (People's `people.person`; the pack names `core-pack-api` alone, so the name is written
/// here): a DELETE of a person's row takes a profile derived from that row.
const PERSON: Name = Name::new("people.person");

/// One day in milliseconds: the old profile job's period (old `dreamer_runner/maintenance/psych_profile.rs`).
const DAY_MS: i64 = 86_400_000;

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = vec![profile()];
    d.keys = declared_keys();
    d
}

/// The profile: an entity of Memory's with the long reading as its document; it is not indexed (it is found by its
/// person). Its lineage and archive mark go with it. `goes_with(people.person)` acts on a DELETE of the person's row
/// alone: it takes a profile written from that row. An ERASE of the person takes the profile by lineage, not by this
/// line: the erase takes every claim about the person, and every row derived from them (`crate::fields`, the rule for
/// the writer). An entity's key is Memory's id of (kind, origin) and hangs on no person's key, so the `person` field
/// alone takes it nowhere.
// CHOICE[care-sealed]: the pack has no code and decides nothing about a sealed profile. The core seals a row whose
// lineage names an erased source; `KindDecl` can say nothing more today, and the pack builds no rule of its own for
// who opens a sealed profile (no reader rule by a key's prefix; `SubjectAndOwner` is refused at the install).
fn profile() -> KindDecl {
    let mut profile = KindDecl::new(kinds::PROFILE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }).goes_with(&[PERSON]);
    profile.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    profile.both_stand()
}

/// The six keys, every one NORMAL (the brief's ruling (a): a profile stays in the vault and stands before none of the
/// four losses). Each default is the old code's value.
fn declared_keys() -> Vec<KeyDecl> {
    let int = |name: Name, default: i64, rule: CompareRule| KeyDecl::new(name, Value::Int(default), Value::Int(default), rule).at(&[PlaceKind::Vault]);
    vec![
        // CHOICE[CARE-Q1]: reading C. Off at every person's place by default; the Owner's own "on" cannot be said in a
        // declaration (one default per key, no place), so the Owner sets it once at his own place after the install.
        // The person's own row decides (no order: the narrowest row decides), and the key sits at the person's place
        // alone, so no value at the vault switches anybody's profile on.
        KeyDecl::new(keys::ON, Value::Bool(false), Value::Bool(false), CompareRule::NotComparable).at(&[PlaceKind::Person]),
        // A period between two makings: the longer is the stricter.
        int(keys::EVERY, DAY_MS, CompareRule::LargerIsStricter),
        // Where sureness stops rising: neither end is the stricter.
        int(keys::DENSE_AT, 50, CompareRule::NotComparable),
        // The sizes of the three readings in tokens (old `psych_profile_step.rs`, the three token caps): a reading over
        // its size is made again and never cut. The smaller is the stricter.
        int(keys::SIZE_COMPACT, 60, CompareRule::SmallerIsStricter),
        int(keys::SIZE_TEXT, 200, CompareRule::SmallerIsStricter),
        int(keys::SIZE_NARRATIVE, 1200, CompareRule::SmallerIsStricter),
    ]
}
