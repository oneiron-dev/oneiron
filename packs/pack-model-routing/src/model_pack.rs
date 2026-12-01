//! The reader of a pack of model values: data only.
//!
//! PORT of old `crates/oneiron/src/skill_hub/pack_catalog/model_pack.rs` and `crates/oneiron/src/llm/model_pack.rs`.
//! Kept: a pack of the kind `model` carries data only (roles, variants, changelog, bench evidence, in
//! `knowledge/model-pack.json`); a pack that names one of the ten fields of runtime power is refused; the pack it
//! replaced is kept, so the way back works. Replaced: the install and its receipt (the hub's), the map of admitted
//! packs (not carried): the values land through `model.season.put`, and the way back is a value of `model.season`.

use crate::forms::{Model, Season};
use std::collections::BTreeMap;

/// The one file of a model pack that this reader reads.
pub const MODEL_PACK_FILE: &str = "knowledge/model-pack.json";

/// The fields of a pack's text that declare runtime powers: a model pack is data and declares none of them (the old
/// numbered fix 5365 is a case of the property test).
pub const RUNTIME_FIELDS: [&str; 10] = ["predicates", "kinds", "grants", "effects", "wakes", "hooks", "organs", "lenses", "migrations", "setup"];

/// The most bytes of a model pack's file this reader takes.
pub const LONGEST_FILE_BYTES: usize = 1 << 20;

/// What a model pack brings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPack {
    pub name: String,
    pub version: String,
    /// Role to an ordered list of offers.
    pub roles: BTreeMap<String, Vec<String>>,
    /// The model facts it brings.
    pub models: Vec<Model>,
    /// One line for each change, the newest first.
    pub changelog: Vec<String>,
}

/// Why a model pack is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackFault {
    TooLong,
    NotJson,
    /// It names a field of runtime power.
    NamesRuntimePower(&'static str),
    /// A field is missing, of the wrong type or over a bound; the text names it.
    Field(String),
}

/// Reads `knowledge/model-pack.json` (old `read_source_model_pack`). `declared_fields` are the field names of the
/// pack's own text: one of [`RUNTIME_FIELDS`] among them refuses the pack.
pub fn read(file: &[u8], declared_fields: &[&str]) -> Result<ModelPack, PackFault> {
    let _ = (file, declared_fields);
    todo!("port of old skill_hub/pack_catalog/model_pack.rs: read_source_model_pack; llm/model_pack.rs: the forms")
}

/// The season a pack brings, with the season it replaces named as the way back (old `keep_replaced_model_pack`,
/// `ModelPackChange`).
pub fn season_of(pack: &ModelPack, replaces: Option<&str>) -> Season {
    let _ = (pack, replaces);
    todo!("port of old llm/model_pack.rs: ModelPackChange, season_is_pinnable, pack_is_pinnable")
}

/// The key of a role in a model pack (old `model_pack_role_key`, `MODEL_PACK_COMPACTION_KEY`).
pub fn role_key(role: &str) -> String {
    let _ = role;
    todo!("port of old llm/model_pack.rs: model_pack_role_key")
}
