//! The four hosts and the table of outside requests (D10). Every request a tool plans goes to one of these hosts by
//! one of these rows; no host, path or method comes from a caller (old `workspace_connector/wire.rs`, the eighteen
//! endpoints, without the four of the Microsoft workbook, which is another pack's).

use crate::forms::ModuleRequestShape;
use core_pack_api::decls::secret::{RequestClass, RequestShape, RequestTable};

/// The Sheets v4 host.
pub const SHEETS: &str = "sheets.googleapis.com";
/// The Docs v1 host.
pub const DOCS: &str = "docs.googleapis.com";
/// The Slides v1 host.
pub const SLIDES: &str = "slides.googleapis.com";
/// The Drive v3 host, Google's shared API host.
pub const DRIVE: &str = "www.googleapis.com";

/// The longest path with its query, as the old wire held it.
pub const MAX_PATH_BYTES: usize = 16 << 10;
/// The largest request body, as the old wire held it.
pub const MAX_BODY_BYTES: usize = 8 << 20;

/// One row of the table: a host, a method, a path pattern (`*` is one segment) and the class the request is
/// judged as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub host: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub class: RequestClass,
}

const fn row(host: &'static str, method: &'static str, path: &'static str, class: RequestClass) -> Row {
    Row { host, method, path, class }
}

/// The rows, by name. A batch update's path ends in `<id>:batchUpdate`, one segment; a pattern cannot name the end of
/// a segment (the core's need G17), so the row is every POST of one segment under the collection, at the strictest
/// class a batch can hold.
pub mod rows {
    use super::{DOCS, DRIVE, Row, SHEETS, SLIDES, row};
    use core_pack_api::decls::secret::RequestClass::{Destructive, Read, Send, Write};
    pub const SPREADSHEET_GET: Row = row(SHEETS, "GET", "/v4/spreadsheets/*", Read);
    pub const VALUES_BATCH_GET: Row = row(SHEETS, "GET", "/v4/spreadsheets/*/values:batchGet", Read);
    pub const VALUES_BATCH_UPDATE: Row = row(SHEETS, "POST", "/v4/spreadsheets/*/values:batchUpdate", Write);
    pub const SPREADSHEET_BATCH_UPDATE: Row = row(SHEETS, "POST", "/v4/spreadsheets/*", Destructive);
    pub const DOCUMENT_GET: Row = row(DOCS, "GET", "/v1/documents/*", Read);
    pub const DOCUMENT_BATCH_UPDATE: Row = row(DOCS, "POST", "/v1/documents/*", Destructive);
    pub const PRESENTATION_GET: Row = row(SLIDES, "GET", "/v1/presentations/*", Read);
    pub const PRESENTATION_BATCH_UPDATE: Row = row(SLIDES, "POST", "/v1/presentations/*", Destructive);
    pub const CHANGES_START_PAGE_TOKEN: Row = row(DRIVE, "GET", "/drive/v3/changes/startPageToken", Read);
    pub const CHANGES_LIST: Row = row(DRIVE, "GET", "/drive/v3/changes", Read);
    /// One file's metadata, and its content with `alt=media`.
    pub const FILE_GET: Row = row(DRIVE, "GET", "/drive/v3/files/*", Read);
    pub const FILE_EXPORT: Row = row(DRIVE, "GET", "/drive/v3/files/*/export", Read);
    /// Listed so that it is judged, as data with no copy. No tool plans it: Drive is read only.
    pub const FILE_DELETE: Row = row(DRIVE, "DELETE", "/drive/v3/files/*", Destructive);
    /// Listed so that it is judged, as a send (a share). No tool plans it: Drive is read only.
    pub const FILE_SHARE: Row = row(DRIVE, "POST", "/drive/v3/files/*/permissions", Send);
    /// Every row, the two that no tool plans last.
    pub const ALL: [Row; 14] = [
        SPREADSHEET_GET,
        VALUES_BATCH_GET,
        VALUES_BATCH_UPDATE,
        SPREADSHEET_BATCH_UPDATE,
        DOCUMENT_GET,
        DOCUMENT_BATCH_UPDATE,
        PRESENTATION_GET,
        PRESENTATION_BATCH_UPDATE,
        CHANGES_START_PAGE_TOKEN,
        CHANGES_LIST,
        FILE_GET,
        FILE_EXPORT,
        FILE_DELETE,
        FILE_SHARE,
    ];
}

/// The pack's table of outside requests, as the declaration carries it.
pub fn requests() -> RequestTable {
    RequestTable { shapes: rows::ALL.iter().map(|r| RequestShape { host: r.host.into(), method: r.method.into(), path: r.path.into(), class: r.class }).collect() }
}

impl Row {
    /// Whether a request of `host`, `method` and `path` is this row's: the same host and method, the same number of
    /// segments, each the row's own or under a `*`.
    pub fn takes(&self, host: &str, method: &str, path: &str) -> bool {
        let (mine, theirs): (Vec<&str>, Vec<&str>) = (self.path.split('/').collect(), path.split('/').collect());
        self.host.eq_ignore_ascii_case(host) && self.method.eq_ignore_ascii_case(method) && mine.len() == theirs.len() && mine.iter().zip(&theirs).all(|(m, t)| (*m == "*" && !t.is_empty()) || m == t)
    }

    /// The row as `describe` gives it to the offerer of `tools.module`, whose published fit rule knows a path
    /// itself or a path under a shape that ends in `*`: the pattern is cut after its first `*`.
    // NAMES[tool-connectors]: the fit rule of `ModuleRequestShape`.
    pub fn described(&self) -> ModuleRequestShape {
        let path = self.path.find('*').map_or(self.path, |star| &self.path[..=star]);
        ModuleRequestShape { host: self.host.into(), method: self.method.into(), path: path.into() }
    }
}

/// `value` percent-encoded but for letters, digits and `-._~`, in uppercase hex (old `wire.rs`, `query_value`). A
/// planned request carries its query as plain pairs; this spelling is the one the old wire measured a path by.
pub fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
