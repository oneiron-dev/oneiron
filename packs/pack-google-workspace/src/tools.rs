//! The thirteen tools as `describe` answers them: each tool's name, class, input schema and every request it can
//! plan (old `workspace_connector/sheets/tools.rs`, `docs.rs`, `slides.rs`, `drive.rs`: the tool lists and the input
//! schemas). Arguments are spelled as Google's REST fields are.

use crate::forms::{DataClass, ModuleDescribed, ModuleRequestShape, ModuleTool, ToolClass};
use crate::plan::{EXPORT_MIME_TYPES, MAX_FILE_ID_BYTES, MAX_PAGE_TOKEN_BYTES, MAX_RANGE_BYTES, MAX_REVISION_ID_BYTES, SUGGESTIONS_VIEW_MODES};
use crate::wire::{Row, rows};
use serde_json::{Value, json};

/// The module's own version of its listing: it changes when a tool's name, class, schema or requests change.
pub const REVISION: &str = "2026-12-03";

/// One tool of the module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    SpreadsheetGet,
    ValuesBatchGet,
    ValuesBatchUpdate,
    SpreadsheetBatchUpdate,
    DocumentGet,
    DocumentBatchUpdate,
    PresentationGet,
    PresentationBatchUpdate,
    ChangesStartPageToken,
    ChangesList,
    FileGet,
    FileDownload,
    FileExport,
}

use Tool::*;

impl Tool {
    /// Every tool, in the listing's order.
    pub const ALL: [Tool; 13] = [SpreadsheetGet, ValuesBatchGet, ValuesBatchUpdate, SpreadsheetBatchUpdate, DocumentGet, DocumentBatchUpdate, PresentationGet, PresentationBatchUpdate, ChangesStartPageToken, ChangesList, FileGet, FileDownload, FileExport];

    /// The tool's name, as a call names it.
    pub const fn name(self) -> &'static str {
        match self {
            SpreadsheetGet => "spreadsheets.get",
            ValuesBatchGet => "values.batchGet",
            ValuesBatchUpdate => "values.batchUpdate",
            SpreadsheetBatchUpdate => "spreadsheets.batchUpdate",
            DocumentGet => "documents.get",
            DocumentBatchUpdate => "documents.batchUpdate",
            PresentationGet => "presentations.get",
            PresentationBatchUpdate => "presentations.batchUpdate",
            ChangesStartPageToken => "changes.getStartPageToken",
            ChangesList => "changes.list",
            FileGet => "files.get",
            FileDownload => "files.download",
            FileExport => "files.export",
        }
    }

    pub fn parse(name: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.name() == name)
    }

    /// The class the tool is listed under: ONE class for each tool, as the port's form has it. A batch of
    /// structural requests can hold a request that removes, so its tool is listed at the strictest class a batch
    /// of its can hold; `plan` then says in the preview which class this batch holds and which request made it so.
    pub const fn class(self) -> ToolClass {
        match self {
            ValuesBatchUpdate => ToolClass::Write,
            SpreadsheetBatchUpdate | DocumentBatchUpdate | PresentationBatchUpdate => ToolClass::Destructive,
            _ => ToolClass::Read,
        }
    }

    /// Whether the tool changes a file.
    pub const fn writes(self) -> bool {
        !matches!(self.class(), ToolClass::Read)
    }

    /// Every request the tool can plan, the batch first and the read back after it.
    pub const fn rows(self) -> &'static [Row] {
        match self {
            SpreadsheetGet => &[rows::SPREADSHEET_GET],
            ValuesBatchGet => &[rows::VALUES_BATCH_GET],
            ValuesBatchUpdate => &[rows::VALUES_BATCH_UPDATE, rows::VALUES_BATCH_GET],
            SpreadsheetBatchUpdate => &[rows::SPREADSHEET_BATCH_UPDATE, rows::SPREADSHEET_GET],
            DocumentGet => &[rows::DOCUMENT_GET],
            DocumentBatchUpdate => &[rows::DOCUMENT_BATCH_UPDATE, rows::DOCUMENT_GET],
            PresentationGet => &[rows::PRESENTATION_GET],
            PresentationBatchUpdate => &[rows::PRESENTATION_BATCH_UPDATE, rows::PRESENTATION_GET],
            ChangesStartPageToken => &[rows::CHANGES_START_PAGE_TOKEN],
            ChangesList => &[rows::CHANGES_LIST],
            FileGet | FileDownload => &[rows::FILE_GET],
            FileExport => &[rows::FILE_EXPORT],
        }
    }

    fn description(self) -> &'static str {
        match self {
            SpreadsheetGet => "Google Sheets: read a spreadsheet's title and each sheet's id, title, index and grid size.",
            ValuesBatchGet => "Google Sheets: read the values of one or more A1 ranges.",
            ValuesBatchUpdate => "Google Sheets: write values into one or more A1 ranges in one batch, then read those ranges back.",
            SpreadsheetBatchUpdate => "Google Sheets: apply one batch of structural requests, passed through as written, then read the sheets back. A request that removes makes the batch destructive.",
            DocumentGet => "Google Docs: read one document whole: its body, its revision id, its tabs when asked.",
            DocumentBatchUpdate => "Google Docs: apply one batch of edit requests, which Google applies whole or not at all, then read the document back. writeControl pins the batch to the revision that was read.",
            PresentationGet => "Google Slides: read one presentation whole: its slides, layouts, masters and revision id.",
            PresentationBatchUpdate => "Google Slides: apply one batch of edit requests, which Google applies whole or not at all, then read the presentation back. writeControl pins the batch to the revision that was read.",
            ChangesStartPageToken => "Google Drive, read only: the page token of the Drive's present state; changes after it are listed from it.",
            ChangesList => "Google Drive, read only: one page of changes from a page token, each with its file's metadata, then nextPageToken or newStartPageToken.",
            FileGet => "Google Drive, read only: one file's metadata.",
            FileDownload => "Google Drive, read only: a stored file's content.",
            FileExport => "Google Drive, read only: a Google file's content in one format, such as a document as text/plain.",
        }
    }

    /// The tool's input schema, typed at its top level. A bound that a Setting holds is not in the schema (the
    /// listing does not change with a Setting): `plan` refuses above it and names the key.
    pub fn input_schema(self) -> Value {
        let file_id = |description: &str| json!({ "type": "string", "minLength": 1, "maxLength": MAX_FILE_ID_BYTES, "description": description });
        let revision = |description: &str| json!({ "type": "string", "minLength": 1, "maxLength": MAX_REVISION_ID_BYTES, "description": description });
        let requests = |api: &str, example: &str| {
            json!({ "type": "array", "minItems": 1, "items": { "type": "object", "minProperties": 1, "maxProperties": 1,
                "description": format!("One {api} request, such as {{\"{example}\": {{...}}}}, passed through as written.") } })
        };
        let object = |properties: Value, required: &[&str]| json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false });
        let range = json!({ "type": "string", "minLength": 1, "maxLength": MAX_RANGE_BYTES, "description": "An A1 range, such as Sheet1!A1:C10." });
        let render = json!({ "type": "string", "enum": ["FORMATTED_VALUE", "UNFORMATTED_VALUE", "FORMULA"] });
        let dimension = json!({ "type": "string", "enum": ["ROWS", "COLUMNS"] });
        let spreadsheet_id = file_id("The spreadsheet's id, as its URL shows it after /d/.");
        let document_id = file_id("The document's id, as its URL shows it after /d/.");
        let presentation_id = file_id("The presentation's id, as its URL shows it after /d/.");
        let drive_id = file_id("A shared drive's id, to read that drive's change log instead of the owner's own.");
        let pinned = "Apply the batch only to this revision, the one a read returned; Google refuses it once the file changed.";
        match self {
            SpreadsheetGet => object(json!({ "spreadsheetId": spreadsheet_id }), &["spreadsheetId"]),
            ValuesBatchGet => object(json!({ "spreadsheetId": spreadsheet_id, "ranges": { "type": "array", "items": range, "minItems": 1 }, "valueRenderOption": render, "majorDimension": dimension }), &["spreadsheetId", "ranges"]),
            ValuesBatchUpdate => object(
                json!({
                    "spreadsheetId": spreadsheet_id,
                    "valueInputOption": { "type": "string", "enum": ["RAW", "USER_ENTERED"] },
                    "data": { "type": "array", "minItems": 1, "items": object(json!({
                        "range": range, "majorDimension": dimension,
                        "values": { "type": "array", "items": { "type": "array", "items": { "type": ["string", "number", "boolean", "null"] } } }
                    }), &["range", "values"]) },
                    "responseValueRenderOption": render
                }),
                &["spreadsheetId", "valueInputOption", "data"],
            ),
            SpreadsheetBatchUpdate => object(json!({ "spreadsheetId": spreadsheet_id, "requests": requests("Sheets v4", "addSheet") }), &["spreadsheetId", "requests"]),
            DocumentGet => object(json!({ "documentId": document_id, "suggestionsViewMode": { "type": "string", "enum": SUGGESTIONS_VIEW_MODES }, "includeTabsContent": { "type": "boolean" } }), &["documentId"]),
            DocumentBatchUpdate => object(
                json!({
                    "documentId": document_id,
                    "requests": requests("Docs v1", "insertText"),
                    "writeControl": { "type": "object", "minProperties": 1, "maxProperties": 1, "additionalProperties": false, "properties": {
                        "requiredRevisionId": revision(pinned),
                        "targetRevisionId": revision("Apply the batch to the latest revision, merging it with changes made since this one.")
                    } }
                }),
                &["documentId", "requests"],
            ),
            PresentationGet => object(json!({ "presentationId": presentation_id }), &["presentationId"]),
            PresentationBatchUpdate => object(
                json!({ "presentationId": presentation_id, "requests": requests("Slides v1", "createSlide"), "writeControl": object(json!({ "requiredRevisionId": revision(pinned) }), &["requiredRevisionId"]) }),
                &["presentationId", "requests"],
            ),
            ChangesStartPageToken => object(json!({ "driveId": drive_id }), &[]),
            ChangesList => object(
                json!({
                    "pageToken": { "type": "string", "minLength": 1, "maxLength": MAX_PAGE_TOKEN_BYTES,
                        "description": "Where to read from: a changes.getStartPageToken answer, the last page's nextPageToken, or the newStartPageToken a drained log answered." },
                    "pageSize": { "type": "integer", "minimum": 1 },
                    "includeRemoved": { "type": "boolean", "description": "Also list files removed from the owner's view, as changes with removed true." },
                    "restrictToMyDrive": { "type": "boolean", "description": "Only files in My Drive, not files others shared with the owner." },
                    "driveId": drive_id
                }),
                &["pageToken"],
            ),
            FileExport => object(
                json!({
                    "fileId": file_id("A Google document's, spreadsheet's, presentation's or drawing's id."),
                    "mimeType": { "type": "string", "enum": EXPORT_MIME_TYPES,
                        "description": "The format to export to: text/plain or text/markdown for a document's text, text/csv for a spreadsheet's first sheet, application/pdf for any." }
                }),
                &["fileId", "mimeType"],
            ),
            FileGet | FileDownload => object(json!({ "fileId": file_id("The file's id, as a change or its URL shows it.") }), &["fileId"]),
        }
    }

    /// The tool as `describe` lists it.
    pub fn described(self) -> ModuleTool {
        let mut requests: Vec<ModuleRequestShape> = Vec::new();
        for shape in self.rows().iter().map(Row::described) {
            if !requests.contains(&shape) {
                requests.push(shape);
            }
        }
        ModuleTool {
            name: self.name().into(),
            description: self.description().into(),
            input_schema: self.input_schema().to_string(),
            output_schema: None,
            class: self.class(),
            // A file's content is a person's own data.
            data_ceiling: DataClass::Personal,
            // The old transports sent no header of their own to these four APIs.
            header_parameters: Vec::new(),
            price_micros: None,
            requests,
            // The ruling: a Google file may be shared, so a write into it may be shown to people outside the vault
            // whom this pack cannot see. A read sends nothing outward.
            sends_outward: Some(self.writes()),
        }
    }
}

/// The answer of `describe`: the thirteen tools at [`REVISION`].
pub fn describe() -> ModuleDescribed {
    ModuleDescribed { revision: REVISION.into(), tools: Tool::ALL.into_iter().map(Tool::described).collect() }
}
