//! Typed collections belonging to an artifact. The Gate commits one answer per call.

mod body;
mod collections;
pub mod forms;
mod query;
mod schema;
mod storage;

#[cfg(test)]
mod tests;

pub use body::{AppBody, body};
pub use storage::row_key;

use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::{DELEGATE, GUEST, MEMBER};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{KindDecl, ReaderRule, Shape};
use core_pack_api::{
    BodyForm, Declaration, EffectDecl, FormWalker, RolePreset, Undo, VerbDecl, Version,
};

pub const PACK: Name = Name::new("app");
pub const VERSION: Version = Version::new(0, 1, 0);

pub mod kinds {
    use super::Name;
    pub const SCHEMA: Name = Name::new("app.schema");
    pub const ROW: Name = Name::new("app.row");
    pub const IDX: Name = Name::new("app.idx");
    pub const UNIQUE: Name = Name::new("app.unique");
    pub const CHANGE: Name = Name::new("app.change");
    pub const INTENT: Name = Name::new("app.intent");
    pub const STREAM: Name = Name::new("app.stream");
}

pub mod verbs {
    use super::Name;
    pub const SCHEMA_PUT: Name = Name::new("app.schema.put");
    pub const SCHEMA_GET: Name = Name::new("app.schema.get");
    pub const ROW_PUT: Name = Name::new("app.row.put");
    pub const ROW_BATCH: Name = Name::new("app.row.batch");
    pub const ROW_GET: Name = Name::new("app.row.get");
    pub const ROW_QUERY: Name = Name::new("app.row.query");
    pub const ROW_DELETE: Name = Name::new("app.row.delete");
    pub const STREAM_PUSH: Name = Name::new("app.stream.push");
    pub const STREAM_READ: Name = Name::new("app.stream.read");
    pub const INTENT_UNDO: Name = Name::new("app.intent.undo");
}

pub mod keys {
    use super::Name;
    pub const COMMIT_WINDOW_MS: Name = Name::new("app.data.commit_window_ms");
    pub const FUEL: Name = Name::new("app.runtime.fuel");
}

pub mod words {
    use super::Name;
    pub const SCHEMA_VIOLATION: Name = Name::new("app.schema_violation");
    pub const UNIQUE_CONFLICT: Name = Name::new("app.unique_conflict");
    pub const ROW_CONFLICT: Name = Name::new("app.row_conflict");
    pub const UNDO_CONFLICT: Name = Name::new("app.undo_conflict");
    pub const READ_TAINT_WIDENING: Name = Name::new("app.read_taint_widening");
    pub const NOT_SHOWN: Name = Name::new("app.not_shown");
}

pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w);
}

pub fn declaration() -> Declaration {
    use forms::names as form;
    use kinds::*;
    use verbs::*;
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    d.kinds = [SCHEMA, ROW, IDX, UNIQUE, CHANGE, INTENT, STREAM]
        .into_iter()
        .map(|name| {
            KindDecl::new(name.clone(), name, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources)
                .both_stand()
        })
        .collect();
    const EFFECT: Name = Name::new("app.rows");
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let write = |name, input, output, undo| {
        VerbDecl::write(name, input, output, REVERSIBLE_WORK, undo, &[EFFECT])
    };
    let mutation = |name, input| {
        write(
            name,
            input,
            form::APPLIED,
            Undo::ByVerb { verb: INTENT_UNDO },
        )
    };
    d.verbs = vec![
        write(SCHEMA_PUT, form::SCHEMA_PUT, form::SAVED, Undo::Unstated),
        VerbDecl::read(SCHEMA_GET, form::SCHEMA_GET, form::SCHEMA),
        mutation(ROW_PUT, form::ROW_PUT),
        mutation(ROW_BATCH, form::ROW_BATCH),
        mutation(ROW_DELETE, form::ROW_DELETE),
        mutation(INTENT_UNDO, form::INTENT_UNDO),
        VerbDecl::read(ROW_GET, form::ROW_GET, form::FOUND),
        VerbDecl::read(ROW_QUERY, form::ROW_QUERY, form::PAGE),
        write(STREAM_PUSH, form::STREAM_PUSH, form::PUSHED, Undo::Unstated),
        VerbDecl::read(STREAM_READ, form::STREAM_READ, form::ITEMS),
    ];
    let ceiling = |name, value| {
        KeyDecl::new(
            name,
            Value::Int(value),
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .at(&[PlaceKind::Vault, PlaceKind::Project])
    };
    d.keys = vec![
        ceiling(keys::COMMIT_WINDOW_MS, 250),
        ceiling(keys::FUEL, 1_000_000),
    ];
    d.words.role_presets = [MEMBER, DELEGATE]
        .into_iter()
        .map(|role| RolePreset {
            role,
            powers: d.verbs.iter().map(|v| v.name.clone()).collect(),
        })
        .chain([RolePreset {
            role: GUEST,
            powers: vec![SCHEMA_GET, ROW_GET, ROW_QUERY, STREAM_READ],
        }])
        .collect();
    d.words.error_words = vec![
        words::SCHEMA_VIOLATION,
        words::UNIQUE_CONFLICT,
        words::ROW_CONFLICT,
        words::UNDO_CONFLICT,
        words::READ_TAINT_WIDENING,
        words::NOT_SHOWN,
    ];
    d.words.purposes = vec![storage::KEY, collections::INTENT_ID, collections::REQUEST];
    d
}
