//! Door forms. JSON documents travel as strings; the stored row itself is typed.

use core_pack_api::FormWalker;
use core_pack_api::base::Id;
use core_pack_api::rows::store::RowKey;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowAudience {
    ArtifactViewers,
    WriterOnly { writer: Id },
    Named { readers: Vec<Id> },
}

/// WriterOnly in a schema binds the proved writer at creation, not the schema author.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudienceMode {
    #[default]
    ArtifactViewers,
    WriterOnly,
    Named {
        readers: Vec<Id>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldType {
    String,
    Int,
    Number,
    Bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionDecl {
    pub name: String,
    pub fields: BTreeMap<String, FieldType>,
    #[serde(default)]
    pub indexed: Vec<String>,
    #[serde(default)]
    pub unique: Vec<String>,
    #[serde(default)]
    pub default_audience: AudienceMode,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SchemaPut {
    pub artifact: RowKey,
    pub collections: Vec<CollectionDecl>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SchemaGet {
    pub artifact: RowKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SchemaInfo {
    pub collections: Vec<CollectionDecl>,
    pub commit_window_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RowPut {
    pub artifact: RowKey,
    pub collection: String,
    pub row_id: String,
    pub doc_json: String,
    pub expect_rev: Option<u64>,
    pub audience: Option<RowAudience>,
    pub caller_key: Option<String>,
    #[serde(default)]
    pub read_sources: Vec<RowKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RowDelete {
    pub artifact: RowKey,
    pub collection: String,
    pub row_id: String,
    pub expect_rev: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Mutation {
    Put {
        collection: String,
        row_id: String,
        doc_json: String,
        expect_rev: Option<u64>,
        audience: Option<RowAudience>,
        caller_key: Option<String>,
    },
    Delete {
        collection: String,
        row_id: String,
        expect_rev: Option<u64>,
        caller_key: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RowBatch {
    pub artifact: RowKey,
    pub operations: Vec<Mutation>,
    #[serde(default)]
    pub read_sources: Vec<RowKey>,
    pub window_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RowGet {
    pub artifact: RowKey,
    pub collection: String,
    pub row_id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RowQuery {
    pub artifact: RowKey,
    pub collection: String,
    pub index: Option<String>,
    pub eq_value: Option<String>,
    pub limit: Option<u32>,
    pub resume_cursor: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IntentUndo {
    pub artifact: RowKey,
    pub intent_id: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreamPush {
    pub artifact: RowKey,
    pub stream: String,
    pub items_json: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreamRead {
    pub artifact: RowKey,
    pub stream: String,
    pub after_seq: Option<u64>,
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum QueryStatus {
    Complete,
    PausedOverFuel {
        fuel_used: u64,
        resume_cursor: Vec<u8>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reply<T> {
    pub status: QueryStatus,
    pub value: T,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RowState {
    Live { doc_json: String },
    Deleted,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppRow {
    pub collection: String,
    pub row_id: String,
    pub rev: u64,
    pub intent_id: Id,
    pub audience: RowAudience,
    pub state: RowState,
    pub read_sources: Vec<RowKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub intent_id: Id,
    pub rev: u64,
    pub key: RowKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StreamItem {
    pub seq: u64,
    pub item_json: String,
    pub audience: RowAudience,
}

pub mod names {
    use core_pack_api::base::register::Name;
    pub const SCHEMA_PUT: Name = Name::new("app.form.schema_put");
    pub const SCHEMA_GET: Name = Name::new("app.form.schema_get");
    pub const ROW_PUT: Name = Name::new("app.form.row_put");
    pub const ROW_BATCH: Name = Name::new("app.form.row_batch");
    pub const ROW_GET: Name = Name::new("app.form.row_get");
    pub const ROW_QUERY: Name = Name::new("app.form.row_query");
    pub const ROW_DELETE: Name = Name::new("app.form.row_delete");
    pub const STREAM_PUSH: Name = Name::new("app.form.stream_push");
    pub const STREAM_READ: Name = Name::new("app.form.stream_read");
    pub const INTENT_UNDO: Name = Name::new("app.form.intent_undo");
    pub const SAVED: Name = Name::new("app.form.saved");
    pub const SCHEMA: Name = Name::new("app.form.schema");
    pub const APPLIED: Name = Name::new("app.form.applied");
    pub const FOUND: Name = Name::new("app.form.found");
    pub const PAGE: Name = Name::new("app.form.page");
    pub const PUSHED: Name = Name::new("app.form.pushed");
    pub const ITEMS: Name = Name::new("app.form.items");
}

pub fn walk<W: FormWalker>(w: &mut W) {
    use names::*;
    w.form::<SchemaPut>(SCHEMA_PUT);
    w.form::<SchemaGet>(SCHEMA_GET);
    w.form::<RowPut>(ROW_PUT);
    w.form::<RowBatch>(ROW_BATCH);
    w.form::<RowGet>(ROW_GET);
    w.form::<RowQuery>(ROW_QUERY);
    w.form::<RowDelete>(ROW_DELETE);
    w.form::<IntentUndo>(INTENT_UNDO);
    w.form::<StreamPush>(STREAM_PUSH);
    w.form::<StreamRead>(STREAM_READ);
    w.form::<Reply<()>>(SAVED);
    w.form::<Reply<Option<SchemaInfo>>>(SCHEMA);
    w.form::<Reply<Vec<Applied>>>(APPLIED);
    w.form::<Reply<Option<AppRow>>>(FOUND);
    w.form::<Reply<Vec<AppRow>>>(PAGE);
    w.form::<Reply<u64>>(PUSHED);
    w.form::<Reply<Vec<StreamItem>>>(ITEMS);
}
