//! One tool call as Google's exact requests: its checked input, the request it sends and, for a write, the read
//! that reads it back (old `workspace_connector/requests.rs`, `sheets/tools.rs`, `sheets/wire.rs`, `docs.rs`,
//! `slides.rs`, `drive.rs`: every bound, refusal and order of a query is the old file's). Values in, values out:
//! nothing here sends.

use crate::batch::{self, Api};
use crate::forms::{ModulePlanned, PlannedRequest, ToolClass};
use crate::tools::Tool;
use crate::wire::{self, DOCS, DRIVE, MAX_BODY_BYTES, MAX_PATH_BYTES, SHEETS, SLIDES};
use core_pack_api::base::register::Name;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// The longest file id; Google's are 44 bytes.
pub const MAX_FILE_ID_BYTES: usize = 128;
/// The longest revision id a write may pin.
pub const MAX_REVISION_ID_BYTES: usize = 256;
/// The longest A1 range, a quoted sheet name included.
pub const MAX_RANGE_BYTES: usize = 512;
/// The longest page token; Drive's are short decimal strings.
pub const MAX_PAGE_TOKEN_BYTES: usize = 256;

/// The suggestion views a document read may ask for.
pub const SUGGESTIONS_VIEW_MODES: [&str; 4] = ["DEFAULT_FOR_CURRENT_ACCESS", "SUGGESTIONS_INLINE", "PREVIEW_SUGGESTIONS_ACCEPTED", "PREVIEW_WITHOUT_SUGGESTIONS"];

/// The formats `files.export` asks Google for.
pub const EXPORT_MIME_TYPES: [&str; 12] = [
    "text/plain",
    "text/markdown",
    "text/html",
    "text/csv",
    "text/tab-separated-values",
    "application/pdf",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "image/png",
    "image/jpeg",
    "image/svg+xml",
];

/// The one field mask a spreadsheet's metadata read asks for.
pub const SPREADSHEET_FIELDS: &str = "spreadsheetId,spreadsheetUrl,properties(title,locale,timeZone),sheets(properties(sheetId,title,index,sheetType,gridProperties))";

/// The metadata every Drive call answers of a file.
pub const DRIVE_FILE_FIELDS: &str = "id,name,mimeType,parents,driveId,createdTime,modifiedTime,trashed,version,size,webViewLink,shortcutDetails(targetId,targetMimeType),owners(displayName,emailAddress),lastModifyingUser(displayName,emailAddress)";

/// The bounds the Settings hold, as the act has them in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    /// `google.batch.requests`.
    pub batch_requests: u64,
    /// `google.sheets.ranges`.
    pub sheets_ranges: u64,
    /// `google.drive.page_size`.
    pub drive_page_size: u64,
}

impl Bounds {
    /// No bound of a Setting: for reading again the arguments of a batch that already left.
    pub const OF_A_BATCH_THAT_LEFT: Bounds = Bounds { batch_requests: u64::MAX, sheets_ranges: u64::MAX, drive_page_size: u64::MAX };
}

/// Why a call has no plan. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoPlan {
    /// The arguments do not read as the tool's input, or are outside a fixed bound.
    Invalid,
    /// The call is above the bound the Setting `key` holds.
    Above { key: Name, asked: u64, bound: u64 },
}

/// A call's checked input: what `plan` sends and what `read_back` compares with.
#[derive(Debug)]
pub enum Call {
    SpreadsheetGet { spreadsheet_id: String },
    ValuesBatchGet(ValuesBatchGet),
    ValuesBatchUpdate(ValuesBatchUpdate),
    SpreadsheetBatchUpdate { spreadsheet_id: String, requests: Vec<Map<String, Value>> },
    DocumentGet { document_id: String, suggestions_view_mode: Option<String>, include_tabs_content: Option<bool> },
    DocumentBatchUpdate { document_id: String, requests: Vec<Map<String, Value>>, write_control: Option<Value>, pinned: Option<String> },
    PresentationGet { presentation_id: String },
    PresentationBatchUpdate { presentation_id: String, requests: Vec<Map<String, Value>>, pinned: Option<String> },
    ChangesStartPageToken { drive_id: Option<String> },
    ChangesList(ChangesList),
    FileGet { file_id: String },
    FileDownload { file_id: String },
    FileExport { file_id: String, mime_type: String },
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpreadsheetRef {
    spreadsheet_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValuesBatchGet {
    pub spreadsheet_id: String,
    pub ranges: Vec<String>,
    #[serde(default)]
    pub value_render_option: Option<String>,
    #[serde(default)]
    pub major_dimension: Option<String>,
}

/// One range a write fills: its A1 range and its values, row by row unless `majorDimension` says columns.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValueRange {
    pub range: String,
    #[serde(default)]
    pub major_dimension: Option<String>,
    pub values: Vec<Vec<Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ValuesBatchUpdate {
    pub spreadsheet_id: String,
    pub value_input_option: String,
    pub data: Vec<ValueRange>,
    #[serde(default)]
    pub response_value_render_option: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SpreadsheetBatchUpdate {
    spreadsheet_id: String,
    requests: Vec<Map<String, Value>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DocumentGet {
    document_id: String,
    #[serde(default)]
    suggestions_view_mode: Option<String>,
    #[serde(default)]
    include_tabs_content: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DocumentBatchUpdate {
    document_id: String,
    requests: Vec<Map<String, Value>>,
    #[serde(default)]
    write_control: Option<DocsWriteControl>,
}

/// The revision a Docs batch applies to: exactly one of the two.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct DocsWriteControl {
    #[serde(default)]
    required_revision_id: Option<String>,
    #[serde(default)]
    target_revision_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PresentationRef {
    presentation_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PresentationBatchUpdate {
    presentation_id: String,
    requests: Vec<Map<String, Value>>,
    #[serde(default)]
    write_control: Option<SlidesWriteControl>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SlidesWriteControl {
    required_revision_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StartPageToken {
    #[serde(default)]
    drive_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ChangesList {
    pub page_token: String,
    #[serde(default)]
    pub page_size: Option<u32>,
    #[serde(default)]
    pub include_removed: Option<bool>,
    #[serde(default)]
    pub restrict_to_my_drive: Option<bool>,
    #[serde(default)]
    pub drive_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FileRef {
    file_id: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FileExport {
    file_id: String,
    mime_type: String,
}

const RENDER_OPTIONS: [&str; 3] = ["FORMATTED_VALUE", "UNFORMATTED_VALUE", "FORMULA"];
const INPUT_OPTIONS: [&str; 2] = ["RAW", "USER_ENTERED"];
const DIMENSIONS: [&str; 2] = ["ROWS", "COLUMNS"];

fn decode<T: DeserializeOwned>(arguments: &Value) -> Result<T, NoPlan> {
    T::deserialize(arguments).map_err(|_| NoPlan::Invalid)
}

fn hold(fits: bool) -> Result<(), NoPlan> {
    if fits { Ok(()) } else { Err(NoPlan::Invalid) }
}

/// At most `bound` of the Setting `key`, or the refusal that names the key.
fn at_most(key: Name, asked: usize, bound: u64) -> Result<(), NoPlan> {
    let asked = asked as u64;
    if asked <= bound { Ok(()) } else { Err(NoPlan::Above { key, asked, bound }) }
}

/// Google's file id alphabet: letters, digits, `-` and `_`, within [`MAX_FILE_ID_BYTES`]. Only such an id goes
/// into a request path.
pub fn plain_file_id(id: &str) -> bool {
    (1..=MAX_FILE_ID_BYTES).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// One request of a batch: one key, the request kind in letters, holding one object.
fn one_request(request: &Map<String, Value>) -> bool {
    request.len() == 1 && request.iter().all(|(kind, body)| !kind.is_empty() && kind.bytes().all(|byte| byte.is_ascii_alphabetic()) && body.is_object())
}

/// A batch of 1 to `google.batch.requests` requests, each [`one_request`].
fn requests_fit(requests: &[Map<String, Value>], bounds: &Bounds) -> Result<(), NoPlan> {
    hold(!requests.is_empty() && requests.iter().all(one_request))?;
    at_most(crate::keys::BATCH_REQUESTS, requests.len(), bounds.batch_requests)
}

/// A revision id a write pins: not blank, within [`MAX_REVISION_ID_BYTES`], free of control characters. It goes
/// in the JSON body, never in a path.
fn plain_revision_id(id: &str) -> bool {
    !id.trim().is_empty() && id.len() <= MAX_REVISION_ID_BYTES && !id.chars().any(char::is_control)
}

/// A range that is not blank, within [`MAX_RANGE_BYTES`], free of control characters.
fn plain_range(range: &str) -> bool {
    !range.trim().is_empty() && range.len() <= MAX_RANGE_BYTES && !range.chars().any(char::is_control)
}

/// 1 to `google.sheets.ranges` ranges, each [`plain_range`].
fn ranges_fit<'a>(ranges: impl ExactSizeIterator<Item = &'a String>, bounds: &Bounds) -> Result<(), NoPlan> {
    let count = ranges.len();
    hold(count >= 1 && ranges.into_iter().all(|range| plain_range(range)))?;
    at_most(crate::keys::SHEETS_RANGES, count, bounds.sheets_ranges)
}

/// A page token as Drive answers one: 1 to [`MAX_PAGE_TOKEN_BYTES`] visible ASCII bytes.
fn plain_page_token(token: &str) -> bool {
    (1..=MAX_PAGE_TOKEN_BYTES).contains(&token.len()) && token.bytes().all(|byte| byte.is_ascii_graphic())
}

fn one_of(options: &[&str], value: Option<&String>) -> bool {
    value.is_none_or(|value| options.contains(&value.as_str()))
}

impl Call {
    /// `arguments` read as `tool`'s input and checked against the tool's bounds and the Settings in force.
    pub fn parse(tool: Tool, arguments: &Value, bounds: &Bounds) -> Result<Call, NoPlan> {
        Ok(match tool {
            Tool::SpreadsheetGet => {
                let input: SpreadsheetRef = decode(arguments)?;
                hold(plain_file_id(&input.spreadsheet_id))?;
                Call::SpreadsheetGet { spreadsheet_id: input.spreadsheet_id }
            }
            Tool::ValuesBatchGet => {
                let input: ValuesBatchGet = decode(arguments)?;
                hold(plain_file_id(&input.spreadsheet_id) && one_of(&RENDER_OPTIONS, input.value_render_option.as_ref()) && one_of(&DIMENSIONS, input.major_dimension.as_ref()))?;
                ranges_fit(input.ranges.iter(), bounds)?;
                Call::ValuesBatchGet(input)
            }
            Tool::ValuesBatchUpdate => {
                let input: ValuesBatchUpdate = decode(arguments)?;
                // A cell Google takes: a string, a number, a boolean, or null to leave the cell as it is.
                let scalars = input.data.iter().flat_map(|range| range.values.iter().flatten()).all(|cell| !matches!(cell, Value::Array(_) | Value::Object(_)));
                let options = INPUT_OPTIONS.contains(&input.value_input_option.as_str()) && one_of(&RENDER_OPTIONS, input.response_value_render_option.as_ref()) && input.data.iter().all(|range| one_of(&DIMENSIONS, range.major_dimension.as_ref()));
                hold(plain_file_id(&input.spreadsheet_id) && scalars && options)?;
                ranges_fit(input.data.iter().map(|range| &range.range), bounds)?;
                Call::ValuesBatchUpdate(input)
            }
            Tool::SpreadsheetBatchUpdate => {
                let input: SpreadsheetBatchUpdate = decode(arguments)?;
                hold(plain_file_id(&input.spreadsheet_id))?;
                requests_fit(&input.requests, bounds)?;
                Call::SpreadsheetBatchUpdate { spreadsheet_id: input.spreadsheet_id, requests: input.requests }
            }
            Tool::DocumentGet => {
                let input: DocumentGet = decode(arguments)?;
                hold(plain_file_id(&input.document_id) && one_of(&SUGGESTIONS_VIEW_MODES, input.suggestions_view_mode.as_ref()))?;
                Call::DocumentGet { document_id: input.document_id, suggestions_view_mode: input.suggestions_view_mode, include_tabs_content: input.include_tabs_content }
            }
            Tool::DocumentBatchUpdate => {
                let input: DocumentBatchUpdate = decode(arguments)?;
                hold(plain_file_id(&input.document_id))?;
                requests_fit(&input.requests, bounds)?;
                // The control names exactly one plain revision, or the call has no plan.
                let (write_control, pinned) = match input.write_control {
                    None => (None, None),
                    Some(DocsWriteControl { required_revision_id: Some(required), target_revision_id: None }) if plain_revision_id(&required) => (Some(json!({ "requiredRevisionId": required })), Some(required)),
                    Some(DocsWriteControl { required_revision_id: None, target_revision_id: Some(target) }) if plain_revision_id(&target) => (Some(json!({ "targetRevisionId": target })), None),
                    Some(_) => return Err(NoPlan::Invalid),
                };
                Call::DocumentBatchUpdate { document_id: input.document_id, requests: input.requests, write_control, pinned }
            }
            Tool::PresentationGet => {
                let input: PresentationRef = decode(arguments)?;
                hold(plain_file_id(&input.presentation_id))?;
                Call::PresentationGet { presentation_id: input.presentation_id }
            }
            Tool::PresentationBatchUpdate => {
                let input: PresentationBatchUpdate = decode(arguments)?;
                hold(plain_file_id(&input.presentation_id))?;
                requests_fit(&input.requests, bounds)?;
                let pinned = input.write_control.map(|control| control.required_revision_id);
                hold(pinned.as_deref().is_none_or(plain_revision_id))?;
                Call::PresentationBatchUpdate { presentation_id: input.presentation_id, requests: input.requests, pinned }
            }
            Tool::ChangesStartPageToken => {
                let input: StartPageToken = decode(arguments)?;
                hold(input.drive_id.as_deref().is_none_or(plain_file_id))?;
                Call::ChangesStartPageToken { drive_id: input.drive_id }
            }
            Tool::ChangesList => {
                let input: ChangesList = decode(arguments)?;
                hold(plain_page_token(&input.page_token) && input.page_size != Some(0) && input.drive_id.as_deref().is_none_or(plain_file_id))?;
                if let Some(size) = input.page_size {
                    at_most(crate::keys::DRIVE_PAGE_SIZE, size as usize, bounds.drive_page_size)?;
                }
                Call::ChangesList(input)
            }
            Tool::FileGet | Tool::FileDownload => {
                let input: FileRef = decode(arguments)?;
                hold(plain_file_id(&input.file_id))?;
                if tool == Tool::FileGet { Call::FileGet { file_id: input.file_id } } else { Call::FileDownload { file_id: input.file_id } }
            }
            Tool::FileExport => {
                let input: FileExport = decode(arguments)?;
                hold(plain_file_id(&input.file_id) && EXPORT_MIME_TYPES.contains(&input.mime_type.as_str()))?;
                Call::FileExport { file_id: input.file_id, mime_type: input.mime_type }
            }
        })
    }
}

fn pair(name: &str, value: impl Into<String>) -> (String, String) {
    (name.to_owned(), value.into())
}

/// A request within [`MAX_PATH_BYTES`] (the path with its query, percent-encoded as the old wire spelled it) and
/// [`MAX_BODY_BYTES`]. It carries no header: the host sets the content type, the broker places the login.
fn request(host: &str, method: &str, path: String, query: Vec<(String, String)>, body: Vec<u8>) -> Result<PlannedRequest, NoPlan> {
    let query_bytes: usize = query.iter().map(|(name, value)| name.len() + wire::query_value(value).len() + 2).sum();
    hold(path.len() + query_bytes <= MAX_PATH_BYTES && body.len() <= MAX_BODY_BYTES)?;
    Ok(PlannedRequest { host: host.into(), method: method.into(), path, query, headers: Vec::new(), body })
}

fn get(host: &str, path: String, query: Vec<(String, String)>) -> Result<PlannedRequest, NoPlan> {
    request(host, "GET", path, query, Vec::new())
}

fn post(host: &str, path: String, body: &Value) -> Result<PlannedRequest, NoPlan> {
    request(host, "POST", path, Vec::new(), serde_json::to_vec(body).map_err(|_| NoPlan::Invalid)?)
}

fn spreadsheet_get(spreadsheet_id: &str) -> Result<PlannedRequest, NoPlan> {
    get(SHEETS, format!("/v4/spreadsheets/{spreadsheet_id}"), vec![pair("fields", SPREADSHEET_FIELDS)])
}

fn values_batch_get(spreadsheet_id: &str, ranges: &[&str], render: Option<&String>, dimension: Option<&String>) -> Result<PlannedRequest, NoPlan> {
    let mut query: Vec<(String, String)> = ranges.iter().map(|range| pair("ranges", *range)).collect();
    query.extend(render.map(|render| pair("valueRenderOption", render)));
    query.extend(dimension.map(|dimension| pair("majorDimension", dimension)));
    get(SHEETS, format!("/v4/spreadsheets/{spreadsheet_id}/values:batchGet"), query)
}

fn document_get(document_id: &str, mode: Option<&String>, tabs: Option<bool>) -> Result<PlannedRequest, NoPlan> {
    let mut query: Vec<(String, String)> = mode.map(|mode| pair("suggestionsViewMode", mode)).into_iter().collect();
    query.extend(tabs.map(|tabs| pair("includeTabsContent", tabs.to_string())));
    get(DOCS, format!("/v1/documents/{document_id}"), query)
}

fn presentation_get(presentation_id: &str) -> Result<PlannedRequest, NoPlan> {
    get(SLIDES, format!("/v1/presentations/{presentation_id}"), Vec::new())
}

/// The requests of a checked call, in the order they leave: a read is one request; a write is the batch, then the
/// read back. With them, the class this call holds and what a write's preview shows.
pub fn requests_of(call: &Call) -> Result<ModulePlanned, NoPlan> {
    // A read is one request of the class read. A write names its class with its preview.
    let read = |request: PlannedRequest| (vec![request], None);
    let write = |batch: PlannedRequest, read_back: PlannedRequest, (class, preview): (ToolClass, Value)| (vec![batch, read_back], Some((class, preview)));
    let (requests, written) = match call {
        Call::SpreadsheetGet { spreadsheet_id } => read(spreadsheet_get(spreadsheet_id)?),
        Call::ValuesBatchGet(input) => {
            let ranges: Vec<&str> = input.ranges.iter().map(String::as_str).collect();
            read(values_batch_get(&input.spreadsheet_id, &ranges, input.value_render_option.as_ref(), input.major_dimension.as_ref())?)
        }
        Call::ValuesBatchUpdate(input) => {
            let ranges: Vec<&str> = input.data.iter().map(|range| range.range.as_str()).collect();
            let data: Vec<Value> = input
                .data
                .iter()
                .map(|range| {
                    let mut entry = json!({ "range": range.range, "values": range.values });
                    if let Some(dimension) = &range.major_dimension {
                        entry["majorDimension"] = Value::from(dimension.as_str());
                    }
                    entry
                })
                .collect();
            // Google's own echo of the written values stays off: the read back reads them again.
            let body = json!({ "valueInputOption": input.value_input_option, "data": data, "includeValuesInResponse": false });
            let batch = post(SHEETS, format!("/v4/spreadsheets/{}/values:batchUpdate", input.spreadsheet_id), &body)?;
            let read_back = values_batch_get(&input.spreadsheet_id, &ranges, input.response_value_render_option.as_ref(), None)?;
            // Values into cells: a write, and by the ruling on a file that may be shared a send.
            let class = batch::planned_class(ToolClass::Write);
            write(batch, read_back, (class, json!({ "tool": Tool::ValuesBatchUpdate.name(), "class": batch::word(class), "spreadsheetId": input.spreadsheet_id, "ranges": ranges })))
        }
        Call::SpreadsheetBatchUpdate { spreadsheet_id, requests } => {
            let body = json!({ "requests": requests, "includeSpreadsheetInResponse": false });
            let batch = post(SHEETS, format!("/v4/spreadsheets/{spreadsheet_id}:batchUpdate"), &body)?;
            write(batch, spreadsheet_get(spreadsheet_id)?, batch::preview(Tool::SpreadsheetBatchUpdate, Api::Sheets, "spreadsheetId", spreadsheet_id, requests))
        }
        Call::DocumentGet { document_id, suggestions_view_mode, include_tabs_content } => read(document_get(document_id, suggestions_view_mode.as_ref(), *include_tabs_content)?),
        Call::DocumentBatchUpdate { document_id, requests, write_control, .. } => {
            let mut body = json!({ "requests": requests });
            if let Some(control) = write_control {
                body["writeControl"] = control.clone();
            }
            let batch = post(DOCS, format!("/v1/documents/{document_id}:batchUpdate"), &body)?;
            write(batch, document_get(document_id, None, None)?, batch::preview(Tool::DocumentBatchUpdate, Api::Docs, "documentId", document_id, requests))
        }
        Call::PresentationGet { presentation_id } => read(presentation_get(presentation_id)?),
        Call::PresentationBatchUpdate { presentation_id, requests, pinned } => {
            let mut body = json!({ "requests": requests });
            if let Some(pinned) = pinned {
                body["writeControl"] = json!({ "requiredRevisionId": pinned });
            }
            let batch = post(SLIDES, format!("/v1/presentations/{presentation_id}:batchUpdate"), &body)?;
            write(batch, presentation_get(presentation_id)?, batch::preview(Tool::PresentationBatchUpdate, Api::Slides, "presentationId", presentation_id, requests))
        }
        Call::ChangesStartPageToken { drive_id } => {
            let mut query = vec![pair("supportsAllDrives", "true")];
            query.extend(drive_id.as_ref().map(|drive| pair("driveId", drive)));
            read(get(DRIVE, "/drive/v3/changes/startPageToken".into(), query)?)
        }
        Call::ChangesList(input) => {
            let mut query = vec![pair("pageToken", &input.page_token)];
            query.extend(input.page_size.map(|size| pair("pageSize", size.to_string())));
            query.extend(input.include_removed.map(|removed| pair("includeRemoved", removed.to_string())));
            query.extend(input.restrict_to_my_drive.map(|mine| pair("restrictToMyDrive", mine.to_string())));
            query.extend(input.drive_id.as_ref().map(|drive| pair("driveId", drive)));
            query.push(pair("supportsAllDrives", "true"));
            query.push(pair("includeItemsFromAllDrives", "true"));
            query.push(pair("fields", format!("nextPageToken,newStartPageToken,changes(changeType,time,removed,fileId,driveId,file({DRIVE_FILE_FIELDS}),drive(id,name))")));
            read(get(DRIVE, "/drive/v3/changes".into(), query)?)
        }
        Call::FileGet { file_id } => read(get(DRIVE, format!("/drive/v3/files/{file_id}"), vec![pair("supportsAllDrives", "true"), pair("fields", DRIVE_FILE_FIELDS)])?),
        Call::FileDownload { file_id } => read(get(DRIVE, format!("/drive/v3/files/{file_id}"), vec![pair("alt", "media"), pair("supportsAllDrives", "true")])?),
        Call::FileExport { file_id, mime_type } => read(get(DRIVE, format!("/drive/v3/files/{file_id}/export"), vec![pair("mimeType", mime_type)])?),
    };
    // The batch is the first request of a write: it is the request that sets the class.
    let (class, class_set_by, preview) = match written {
        Some((class, preview)) => (class, Some(0), Some(preview.to_string())),
        None => (ToolClass::Read, None, None),
    };
    Ok(ModulePlanned { requests, preview, class: Some(class), class_set_by })
}

/// The plan of one call of `tool` with `arguments` under `bounds`.
pub fn plan(tool: Tool, arguments: &Value, bounds: &Bounds) -> Result<ModulePlanned, NoPlan> {
    requests_of(&Call::parse(tool, arguments, bounds)?)
}
