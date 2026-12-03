//! The class of a batch of structural requests, read from each request: its kind and, for the two kinds whose reach
//! depends on their fields, those fields. The rule is the pack's own and fails closed: a batch is as strict as its
//! strictest request; a request is a WRITE only when its kind adds, or changes only the cells, sheets or objects it
//! names; every other request is DESTRUCTIVE, whether Google's documented effect erases or overwrites more than it
//! names (a find-and-replace, a paste, a sort, a fill, a replace of all text or shapes, a delete) or it is a kind
//! this pack does not know. NOTES.md lists each kind with its class and why.

use crate::forms::ToolClass;
use crate::tools::Tool;
use serde_json::{Map, Value, json};

/// The API a batch is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    Sheets,
    Docs,
    Slides,
}

/// The request kinds of Sheets v4 that add, or change only what they name. `updateCells` and `updateSheetProperties`
/// are writes only in the form [`reaches_further`] lets through. Out of this list, so destructive: `repeatCell` (sets
/// every cell of its range), `copyPaste`, `cutPaste`, `pasteData` and `autoFill` (overwrite a destination),
/// `sortRange`, `findReplace`, `deleteDuplicates`, `trimWhitespace`, `setBasicFilter` (replaces the sheet's filter).
const SHEETS_WRITES: &[&str] = &[
    "addSheet", "updateCells", "appendCells", "updateBorders", "updateSheetProperties", "updateSpreadsheetProperties", "updateDimensionProperties",
    "insertDimension", "appendDimension", "insertRange", "addNamedRange", "updateNamedRange", "autoResizeDimensions", "addConditionalFormatRule",
    "updateConditionalFormatRule", "setDataValidation", "addFilterView", "updateFilterView", "addChart", "updateChartSpec", "addBanding",
    "updateBanding", "addProtectedRange", "updateProtectedRange", "duplicateSheet",
];

/// The request kinds of Docs v1 that add, or change only the range or object they name.
const DOCS_WRITES: &[&str] = &[
    "insertText", "updateTextStyle", "updateParagraphStyle", "createParagraphBullets", "insertTable", "insertTableRow", "insertTableColumn", "insertInlineImage",
    "insertPageBreak", "insertSectionBreak", "createNamedRange", "updateTableColumnProperties", "updateTableCellStyle", "updateTableRowStyle", "updateDocumentStyle",
    "updateSectionStyle", "createHeader", "createFooter", "createFootnote", "pinTableHeaderRows",
];

/// The request kinds of Slides v1 that add, or change only the object they name.
const SLIDES_WRITES: &[&str] = &[
    "createSlide", "createShape", "createTable", "createImage", "createVideo", "createLine", "createSheetsChart", "insertText", "insertTableRows", "insertTableColumns",
    "updatePageElementTransform", "updateSlidesPosition", "updateTextStyle", "updateParagraphStyle", "updateShapeProperties", "updateImageProperties",
    "updateVideoProperties", "updatePageProperties", "updateTableCellProperties", "updateLineProperties", "updateTableBorderProperties",
    "updateTableColumnProperties", "updateTableRowProperties", "createParagraphBullets", "updatePageElementAltText", "updateSlideProperties",
    "updatePageElementsZOrder", "updateLineCategory", "duplicateObject", "groupObjects",
];

/// Why a request of a kind that is not a write is destructive.
pub const NOT_A_WRITE: &str = "not a kind that only adds or changes what it names, or a kind this pack does not know";
/// Why an `updateCells` with a `range` is destructive (Sheets v4, UpdateCellsRequest).
pub const CLEARS_THE_RANGE: &str = "updateCells with a range clears the given fields of every cell of the range its rows do not cover; a range of only a sheetId is the whole sheet";
/// Why an `updateSheetProperties` that may set the grid is destructive.
pub const MAY_SHRINK_THE_GRID: &str = "updateSheetProperties whose fields may set gridProperties drops the rows or columns past a smaller grid, with their cells";

/// The class of one request kind: a write when the list of its API names it, else destructive.
pub fn class_of_kind(api: Api, kind: &str) -> ToolClass {
    let writes = match api {
        Api::Sheets => SHEETS_WRITES,
        Api::Docs => DOCS_WRITES,
        Api::Slides => SLIDES_WRITES,
    };
    if writes.contains(&kind) { ToolClass::Write } else { ToolClass::Destructive }
}

/// Why a Sheets request of a kind in the list of writes still reaches further than it names, by Google's documented
/// rule for its fields; `None` when it does not. `updateCells` changes exactly the cells it gives only with `start`
/// and `rows` and no `range`; `updateSheetProperties` only with a field mask that names no grid and no `*`.
fn reaches_further(kind: &str, body: &Value) -> Option<&'static str> {
    match kind {
        "updateCells" => (body.get("range").is_some() || body.get("start").is_none() || body.get("rows").is_none()).then_some(CLEARS_THE_RANGE),
        "updateSheetProperties" => {
            let fields = body.get("fields").and_then(Value::as_str).unwrap_or("");
            let names_no_grid = !fields.trim().is_empty() && fields.split(',').all(|field| !field.contains("gridProperties") && !field.contains('*'));
            (!names_no_grid).then_some(MAY_SHRINK_THE_GRID)
        }
        _ => None,
    }
}

/// Why one request is destructive, or `None` when it is a write: its kind, then its fields.
pub fn why_destructive(api: Api, request: &Map<String, Value>) -> Option<&'static str> {
    let kind = kind_of(request);
    if class_of_kind(api, kind) == ToolClass::Destructive {
        return Some(NOT_A_WRITE);
    }
    if api == Api::Sheets { reaches_further(kind, &request[kind]) } else { None }
}

/// The kind of one request of a batch: its one key. A request that is not one key is of no known kind.
fn kind_of(request: &Map<String, Value>) -> &str {
    if request.len() == 1 { request.keys().next().map_or("", String::as_str) } else { "" }
}

/// The class a batch holds and the requests that made it so, by their place in the batch: destructive with every
/// destructive request when it holds one, else a write with every request. An empty batch holds nothing known:
/// destructive.
pub fn class_of_batch(api: Api, requests: &[Map<String, Value>]) -> (ToolClass, Vec<usize>) {
    let destructive: Vec<usize> = requests.iter().enumerate().filter(|(_, request)| why_destructive(api, request).is_some()).map(|(at, _)| at).collect();
    if requests.is_empty() || !destructive.is_empty() { (ToolClass::Destructive, destructive) } else { (ToolClass::Write, (0..requests.len()).collect()) }
}

/// The class `plan` answers for a batch whose requests hold `held`. The ruling: a Google file may be shared, so a
/// write into it may be shown to people outside the vault whom this pack cannot see: a batch that only writes is a
/// SEND. A destructive batch stays destructive, the stricter of the two.
pub const fn planned_class(held: ToolClass) -> ToolClass {
    match held {
        ToolClass::Write => ToolClass::Send,
        other => other,
    }
}

/// The class as a preview spells it.
pub const fn word(class: ToolClass) -> &'static str {
    match class {
        ToolClass::Read => "read",
        ToolClass::Write => "write",
        ToolClass::Send => "send",
        ToolClass::Destructive => "destructive",
    }
}

/// The longest text of one destructive request a preview shows as written.
const PREVIEW_REQUEST_BYTES: usize = 512;

/// The class `plan` answers for a batch, and what its preview shows: the tool, the file, that class, each request's
/// kind in order and, for a destructive batch, each request that made it so, why, and as written (what it names: a
/// sheet's id, an object's id, a range), cut at [`PREVIEW_REQUEST_BYTES`].
pub fn preview(tool: Tool, api: Api, field: &str, file: &str, requests: &[Map<String, Value>]) -> (ToolClass, Value) {
    let (held, because) = class_of_batch(api, requests);
    let class = planned_class(held);
    let kinds: Vec<&str> = requests.iter().map(kind_of).collect();
    let mut preview = json!({ "tool": tool.name(), "class": word(class), "kinds": kinds });
    preview[field] = Value::from(file);
    if class == ToolClass::Destructive {
        let made_it_so: Vec<Value> = because
            .into_iter()
            .map(|at| {
                let mut written = Value::Object(requests[at].clone()).to_string();
                if written.len() > PREVIEW_REQUEST_BYTES {
                    let cut = (0..=PREVIEW_REQUEST_BYTES).rev().find(|end| written.is_char_boundary(*end)).unwrap_or(0);
                    written.truncate(cut);
                    written.push_str(" (cut)");
                }
                json!({ "request": at, "kind": kinds[at], "why": why_destructive(api, &requests[at]), "as_written": written })
            })
            .collect();
        preview["destructive_because"] = Value::from(made_it_so);
    }
    (class, preview)
}
