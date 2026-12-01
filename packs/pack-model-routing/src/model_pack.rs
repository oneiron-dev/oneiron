// PORTED FROM crates/oneiron/src/skill_hub/pack_catalog/model_pack.rs (with crates/oneiron/src/llm/model_pack.rs, crates/oneiron-store/src/settings/model_pack.rs) @ fc850abbb26
//! The reader of a pack of model values: data only.
//!
//! PORT of old `crates/oneiron/src/skill_hub/pack_catalog/model_pack.rs` and `crates/oneiron/src/llm/model_pack.rs`.
//! Kept: a pack of the kind `model` carries data only (roles, variants, changelog, bench evidence, in
//! `knowledge/model-pack.json`); a pack that names one of the ten fields of runtime power is refused; the pack it
//! replaced is kept, so the way back works. Replaced: the install and its receipt (the hub's), the map of admitted
//! packs (not carried): the values land through `model.season.put`, and the way back is a value of `model.season`.

use crate::forms::{Model, Season, bounds};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};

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

/// The `knowledge/model-pack.json` format this reader reads: a pack in any other format is refused, never read loosely
/// (old `MODEL_PACK_FORMAT_VERSION`).
pub const FORMAT: u32 = 1;

/// The key of the compaction model among a pack's roles (old `MODEL_PACK_COMPACTION_KEY`, FIX 20042).
pub const COMPACTION_ROLE: &str = "compaction";

/// The file's shape (old `ModelPackDocument`): no unknown field.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    format: u32,
    name: String,
    version: String,
    roles: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    models: Vec<Model>,
    #[serde(default)]
    changelog: Vec<String>,
}

fn field(what: impl Into<String>) -> PackFault {
    PackFault::Field(what.into())
}

/// A pack's name under the hub's rules (old `ModelPackId::new`): lowercase parts joined by dots, at least two, each
/// starting with a letter, of letters, digits, `_` and `-`, at most [`bounds::NAME_BYTES`].
fn pack_name(name: &str) -> bool {
    name.len() <= bounds::NAME_BYTES
        && name.contains('.')
        && name.split('.').all(|part| part.as_bytes().first().is_some_and(u8::is_ascii_lowercase) && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')))
}

/// True when a text says nothing (old `BlankText`).
fn blank(text: &str) -> bool {
    text.trim().is_empty()
}

/// Reads `knowledge/model-pack.json` (old `read_source_model_pack`). `declared_fields` are the field names of the
/// pack's own text: one of [`RUNTIME_FIELDS`] among them refuses the pack.
///
/// In order: a field of runtime power; the file's length; its JSON; its format; its name and version (the name and
/// version together name its season, at most [`bounds::NAME_BYTES`]); at least one role, each a trimmed name with at
/// least one offer and no offer twice, at most [`bounds::LIST_ENTRIES`] roles and offers; each changelog line said;
/// each model named once (old `validate`).
pub fn read(file: &[u8], declared_fields: &[&str]) -> Result<ModelPack, PackFault> {
    if let Some(power) = RUNTIME_FIELDS.iter().find(|power| declared_fields.contains(power)) {
        return Err(PackFault::NamesRuntimePower(power));
    }
    if file.len() > LONGEST_FILE_BYTES {
        return Err(PackFault::TooLong);
    }
    let document: Document = serde_json::from_slice(file).map_err(|error| match error.classify() {
        serde_json::error::Category::Data => field(error.to_string()),
        _ => PackFault::NotJson,
    })?;
    if document.format != FORMAT {
        return Err(field(format!("format: {} is not {FORMAT}", document.format)));
    }
    if !pack_name(&document.name) {
        return Err(field("name"));
    }
    if blank(&document.version) || season_name(&document.name, &document.version).len() > bounds::NAME_BYTES {
        return Err(field("version"));
    }
    if document.roles.is_empty() {
        return Err(field("roles: none"));
    }
    if document.roles.len() > bounds::LIST_ENTRIES {
        return Err(field("roles: too many"));
    }
    for (role, offers) in &document.roles {
        if blank(role) || role.trim() != role || role.len() > bounds::NAME_BYTES {
            return Err(field(format!("roles: the role {role:?}")));
        }
        if offers.is_empty() || offers.len() > bounds::LIST_ENTRIES {
            return Err(field(format!("roles: the offers of {role}")));
        }
        let mut seen = BTreeSet::new();
        if let Some(offer) = offers.iter().find(|offer| blank(offer) || offer.len() > bounds::NAME_BYTES || !seen.insert(offer.as_str())) {
            return Err(field(format!("roles: the offer {offer:?} of {role}")));
        }
    }
    if document.changelog.iter().any(|line| blank(line)) {
        return Err(field("changelog"));
    }
    let mut ids = BTreeSet::new();
    if let Some(model) = document.models.iter().find(|model| blank(&model.id) || model.id.len() > bounds::NAME_BYTES || !ids.insert(model.id.as_str())) {
        return Err(field(format!("models: the model {:?}", model.id)));
    }
    Ok(ModelPack { name: document.name, version: document.version, roles: document.roles, models: document.models, changelog: document.changelog })
}

/// The name of the season a pack's version brings: each version is its own season, so a same-name update keeps
/// the version it replaced for the way back (FIX 20192).
fn season_name(name: &str, version: &str) -> String {
    format!("{name}@{version}")
}

/// The season a pack brings, with the season it replaces named as the way back (old `keep_replaced_model_pack`,
/// `ModelPackChange`). A season never replaces itself: the kept version is never followed by itself (FIX 20192).
pub fn season_of(pack: &ModelPack, replaces: Option<&str>) -> Season {
    let name = season_name(&pack.name, &pack.version);
    let replaced = replaces.filter(|replaced| *replaced != name).map(str::to_owned);
    Season { name, roles: pack.roles.clone(), replaced }
}

/// The key of a role in a model pack (old `model_pack_role_key`, `MODEL_PACK_COMPACTION_KEY`): the role's name in
/// snake case, as the old roles were written (`GenerativeReasoner` is `generative_reasoner`); [`COMPACTION_ROLE`]
/// names the compaction model.
pub fn role_key(role: &str) -> String {
    let mut key = String::with_capacity(role.len() + 4);
    for (at, char) in role.trim().chars().enumerate() {
        match char {
            '-' | ' ' | '.' => key.push('_'),
            upper if upper.is_ascii_uppercase() => {
                if at > 0 && !key.ends_with('_') {
                    key.push('_');
                }
                key.push(upper.to_ascii_lowercase());
            }
            other => key.push(other),
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, Prices};
    use serde_json::{Value, json};

    fn model(id: &str) -> Model {
        Model { id: id.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 200_000, max_output_tokens: 8_000, prices: Prices::default(), descriptions: ["a".into(), "b".into(), "c".into(), "d".into()], scores: vec![], retires_at: None, abilities: Vec::new() }
    }

    fn document() -> Value {
        json!({
            "format": 1,
            "name": "example.season-autumn",
            "version": "1.0.0",
            "roles": { "generative_reasoner": ["offer-a", "offer-b"], "compaction": ["offer-c"] },
            "models": [serde_json::to_value(model("family/one")).unwrap()],
            "changelog": ["1.0.0: the first season"],
        })
    }

    fn read_value(value: &Value) -> Result<ModelPack, PackFault> {
        read(&serde_json::to_vec(value).unwrap(), &["name", "version", "kind"])
    }

    fn changed(path: &str, value: Value) -> Value {
        let mut document = document();
        document[path] = value;
        document
    }

    #[test]
    fn a_model_pack_brings_its_roles_models_and_changelog() {
        let pack = read_value(&document()).unwrap();
        assert_eq!((pack.name.as_str(), pack.version.as_str()), ("example.season-autumn", "1.0.0"));
        assert_eq!(pack.roles["generative_reasoner"], vec!["offer-a".to_owned(), "offer-b".to_owned()]);
        assert_eq!(pack.models, vec![model("family/one")]);
        assert_eq!(pack.changelog, vec!["1.0.0: the first season".to_owned()]);
    }

    #[test]
    fn fix_5365_a_model_pack_that_names_a_field_of_runtime_power_is_refused() {
        let file = serde_json::to_vec(&document()).unwrap();
        for power in RUNTIME_FIELDS {
            assert_eq!(read(&file, &["name", power]), Err(PackFault::NamesRuntimePower(power)), "{power}");
        }
    }

    #[test]
    fn a_file_over_the_longest_is_refused_before_it_is_read() {
        let file = vec![b' '; LONGEST_FILE_BYTES + 1];
        assert_eq!(read(&file, &[]), Err(PackFault::TooLong));
        assert_eq!(read(b"{ not json", &[]), Err(PackFault::NotJson));
    }

    #[test]
    fn a_pack_in_another_format_or_with_an_unknown_field_is_never_read_loosely() {
        assert!(matches!(read_value(&changed("format", json!(2))), Err(PackFault::Field(text)) if text.starts_with("format")));
        assert!(matches!(read_value(&changed("bench", json!([]))), Err(PackFault::Field(text)) if text.contains("bench")));
        let mut no_roles = document();
        no_roles.as_object_mut().unwrap().remove("roles");
        assert!(matches!(read_value(&no_roles), Err(PackFault::Field(text)) if text.contains("roles")));
    }

    #[test]
    fn the_name_follows_the_hubs_rules_and_the_version_says_something() {
        for name in ["season", "Example.season", "example..season", "example.9season", "example.sea son"] {
            assert_eq!(read_value(&changed("name", json!(name))), Err(PackFault::Field("name".into())), "{name}");
        }
        let long = format!("example.{}", "a".repeat(bounds::NAME_BYTES));
        assert_eq!(read_value(&changed("name", json!(long))), Err(PackFault::Field("name".into())));
        assert_eq!(read_value(&changed("version", json!("  "))), Err(PackFault::Field("version".into())));
        let near = format!("example.{}", "a".repeat(bounds::NAME_BYTES - 10));
        assert_eq!(read_value(&changed("name", json!(near))), Err(PackFault::Field("version".into())), "the season's name would pass the bound");
    }

    #[test]
    fn every_role_names_offers_once_within_the_bounds() {
        let refused = |roles: Value| matches!(read_value(&changed("roles", roles)), Err(PackFault::Field(text)) if text.starts_with("roles"));
        assert!(refused(json!({})));
        assert!(refused(json!({ "reasoner": [] })));
        assert!(refused(json!({ " reasoner": ["offer-a"] })));
        assert!(refused(json!({ "reasoner": ["offer-a", "offer-a"] })));
        assert!(refused(json!({ "reasoner": [" "] })));
        let many: Vec<String> = (0..=bounds::LIST_ENTRIES).map(|n| format!("offer-{n}")).collect();
        assert!(refused(json!({ "reasoner": many })));
        let roles: serde_json::Map<String, Value> = (0..=bounds::LIST_ENTRIES).map(|n| (format!("role{n}"), json!(["offer-a"]))).collect();
        assert!(refused(Value::Object(roles)));
    }

    #[test]
    fn a_blank_changelog_line_and_a_model_named_twice_are_refused() {
        assert_eq!(read_value(&changed("changelog", json!(["  "]))), Err(PackFault::Field("changelog".into())));
        let twice = json!([serde_json::to_value(model("family/one")).unwrap(), serde_json::to_value(model("family/one")).unwrap()]);
        assert!(matches!(read_value(&changed("models", twice)), Err(PackFault::Field(text)) if text.starts_with("models")));
    }

    #[test]
    fn fix_20192_an_update_keeps_the_version_it_replaced_as_the_way_back_and_never_follows_itself() {
        let first = read_value(&document()).unwrap();
        let second = read_value(&changed("version", json!("1.1.0"))).unwrap();
        let before = season_of(&first, None);
        let after = season_of(&second, Some(&before.name));
        assert_eq!(before.name, "example.season-autumn@1.0.0");
        assert_eq!((after.name.as_str(), after.replaced.as_deref()), ("example.season-autumn@1.1.0", Some("example.season-autumn@1.0.0")));
        assert_eq!(after.roles, second.roles);
        assert_eq!(season_of(&second, Some("example.season-autumn@1.1.0")).replaced, None);
    }

    #[test]
    fn fix_20042_a_roles_key_is_its_snake_case_name_and_compaction_names_the_compaction_model() {
        assert_eq!(role_key("GenerativeReasoner"), "generative_reasoner");
        assert_eq!(role_key("retrieval_embedder"), "retrieval_embedder");
        assert_eq!(role_key(" dreamer-current "), "dreamer_current");
        assert_eq!(role_key(COMPACTION_ROLE), "compaction");
        assert!(read_value(&document()).unwrap().roles.contains_key(COMPACTION_ROLE));
    }
}
