//! The class of a batch of structural requests, read from the kinds of the requests it holds. The rule is the
//! pack's own and fails closed: a batch is as strict as its strictest request; a request kind that is not in the
//! list of plain writes below is DESTRUCTIVE, whether it removes something or is a kind this pack does not know.
//! The core does not read a class from a body yet (its need G27).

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

/// The request kinds of Sheets v4 that add or change and remove nothing.
const SHEETS_WRITES: &[&str] = &[
    "addSheet", "updateCells", "appendCells", "repeatCell", "updateBorders", "updateSheetProperties", "updateSpreadsheetProperties", "updateDimensionProperties",
    "insertDimension", "appendDimension", "insertRange", "addNamedRange", "updateNamedRange", "autoResizeDimensions", "addConditionalFormatRule",
    "updateConditionalFormatRule", "setDataValidation", "setBasicFilter", "addFilterView", "updateFilterView", "addChart", "updateChartSpec", "addBanding",
    "updateBanding", "addProtectedRange", "updateProtectedRange", "duplicateSheet", "copyPaste", "pasteData", "autoFill", "sortRange",
];

/// The request kinds of Docs v1 that add or change and remove nothing.
const DOCS_WRITES: &[&str] = &[
    "insertText", "updateTextStyle", "updateParagraphStyle", "createParagraphBullets", "insertTable", "insertTableRow", "insertTableColumn", "insertInlineImage",
    "insertPageBreak", "insertSectionBreak", "createNamedRange", "updateTableColumnProperties", "updateTableCellStyle", "updateTableRowStyle", "updateDocumentStyle",
    "updateSectionStyle", "createHeader", "createFooter", "createFootnote", "pinTableHeaderRows",
];

/// The request kinds of Slides v1 that add or change and remove nothing.
const SLIDES_WRITES: &[&str] = &[
    "createSlide", "createShape", "createTable", "createImage", "createVideo", "createLine", "createSheetsChart", "insertText", "insertTableRows", "insertTableColumns",
    "updatePageElementTransform", "updateSlidesPosition", "updateTextStyle", "updateParagraphStyle", "updateShapeProperties", "updateImageProperties",
    "updateVideoProperties", "updatePageProperties", "updateTableCellProperties", "updateLineProperties", "updateTableBorderProperties",
    "updateTableColumnProperties", "updateTableRowProperties", "createParagraphBullets", "updatePageElementAltText", "updateSlideProperties",
    "updatePageElementsZOrder", "updateLineCategory", "duplicateObject", "groupObjects",
];

/// The class of one request kind: a write when the list of its API names it, else destructive.
pub fn class_of_kind(api: Api, kind: &str) -> ToolClass {
    let writes = match api {
        Api::Sheets => SHEETS_WRITES,
        Api::Docs => DOCS_WRITES,
        Api::Slides => SLIDES_WRITES,
    };
    if writes.contains(&kind) { ToolClass::Write } else { ToolClass::Destructive }
}

/// The kind of one request of a batch: its one key. A request that is not one key is of no known kind.
fn kind_of(request: &Map<String, Value>) -> &str {
    if request.len() == 1 { request.keys().next().map_or("", String::as_str) } else { "" }
}

/// The class a batch holds and the requests that made it so, by their place in the batch: every request of the
/// strictest class found. An empty batch holds nothing known: destructive.
pub fn class_of_batch(api: Api, requests: &[Map<String, Value>]) -> (ToolClass, Vec<usize>) {
    let classes: Vec<ToolClass> = requests.iter().map(|request| class_of_kind(api, kind_of(request))).collect();
    let strictest = classes.iter().copied().max_by_key(|class| class.rank()).unwrap_or(ToolClass::Destructive);
    (strictest, classes.iter().enumerate().filter(|(_, class)| **class == strictest).map(|(at, _)| at).collect())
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
/// kind in order and, for a destructive batch, each request that made it so, as written (what it names: a sheet's
/// id, an object's id, a range), cut at [`PREVIEW_REQUEST_BYTES`].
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
                json!({ "request": at, "kind": kinds[at], "as_written": written })
            })
            .collect();
        preview["destructive_because"] = Value::from(made_it_so);
    }
    (class, preview)
}
