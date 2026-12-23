//! The **google** pack (crate `pack-google-workspace`): twelve typed tools for Google Sheets, Docs, Slides and
//! Drive, behind the port `tools.module` of the pack `tools`.
//!
//! The one decision it hides: how one tool call becomes Google's exact requests. `plan` turns a call into the
//! request it sends and, for a write, the read that reads it back; `read_back` says what that read proves of the
//! batch. The pack keeps no row, declares no verb a person calls and holds no login: each call is an act of the
//! pack `tools`, and the broker places the login.
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`].
//!
//! Where to look: [`entries`], [`ports`], [`keys`] and [`words`] are every name the pack declares; `declaration.rs`
//! is the declaration item by item; `forms.rs` the forms of the port, spelled again from the offerer's published
//! names; `wire.rs` the four hosts and the table of outside requests; `tools.rs` the twelve tools as `describe`
//! answers them; `plan.rs` a call's checked input and its requests; `batch.rs` the class of a batch; `read_back.rs`
//! what a read back proves; `body.rs` the three entries.

pub mod batch;
mod body;
mod declaration;
pub mod forms;
pub mod plan;
pub mod read_back;
pub mod tools;
pub mod wire;

#[cfg(test)]
mod tests;

pub use body::GoogleBody;
pub use declaration::{VERSION, declaration, defaults};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. A server of the pack `tools` names it as
/// `Transport::Module { pack }`.
pub const PACK: Name = Name::new("google");

/// The pack's body.
pub fn body() -> GoogleBody {
    GoogleBody::new()
}

/// The three entries: one verb for each operation of `tools.module` the pack fills. Only the core calls them.
pub mod entries {
    use core_pack_api::base::register::Name;
    /// Fills `tools.module.describe`: the twelve tools.
    pub const DESCRIBE: Name = Name::new("google.describe");
    /// Fills `tools.module.plan`: one tool call as its requests.
    pub const PLAN: Name = Name::new("google.plan");
    /// Fills `tools.module.read_back`: what the read back proves of a batch.
    pub const READ_BACK: Name = Name::new("google.read_back");
}

/// The port the pack fills and its forms. NAMES[tool-connectors]: copied from the offerer's published names.
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const MODULE: Name = Name::new("tools.module");
    pub const DESCRIBE: Name = Name::new("tools.module.describe");
    pub const PLAN: Name = Name::new("tools.module.plan");
    pub const READ_BACK: Name = Name::new("tools.module.read_back");
    pub const FORM_DESCRIBE: Name = Name::new("tools.form.module_describe");
    pub const FORM_DESCRIBED: Name = Name::new("tools.form.module_described");
    pub const FORM_PLAN: Name = Name::new("tools.form.module_plan");
    pub const FORM_PLANNED: Name = Name::new("tools.form.module_planned");
    pub const FORM_READ_BACK: Name = Name::new("tools.form.module_read_back");
    pub const FORM_READ_BACK_ANSWER: Name = Name::new("tools.form.module_read_back_answer");
}

/// The Setting keys, each at the vault. A call above the number a key holds is refused before anything is sent, with
/// the key's name. The first two are not set: a call is as large as its caller asks, and Google refuses what is past
/// its own bound.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Requests in one batch of changes. Not set: no cap here (Google's bound is 500).
    pub const BATCH_REQUESTS: Name = Name::new("google.batch.requests");
    /// Ranges in one Sheets call. Not set: no cap here.
    pub const SHEETS_RANGES: Name = Name::new("google.sheets.ranges");
    /// Changes in one page of Drive's change list. Google's largest page is 1000.
    pub const DRIVE_PAGE_SIZE: Name = Name::new("google.drive.page_size");
}

/// The words the entries end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not read as the tool's input, or are outside its fixed bounds. Old
    /// `connector_arguments_invalid`.
    pub const ARGUMENTS_INVALID: Name = Name::new("google.arguments_invalid");
    /// No tool of that name. Old `connector_tool_unknown`.
    pub const NO_SUCH_TOOL: Name = Name::new("google.no_such_tool");
    /// The call is above a bound a Setting holds; the text names the key.
    pub const ABOVE_SETTING: Name = Name::new("google.above_setting");
    /// The frame of an entry does not read as the port's form.
    pub const INPUT_UNREADABLE: Name = Name::new("google.input_unreadable");
    pub const ERROR_WORDS: [Name; 4] = [ARGUMENTS_INVALID, NO_SUCH_TOOL, ABOVE_SETTING, INPUT_UNREADABLE];
    /// The word the receipt of `google.read_back` ends in when it answers `Taken`: a mark the batch made stands.
    pub const READ_BACK_MATCHES: Name = Name::new("google.read_back_matches");
    /// The file is still at the revision the batch was pinned to: the answer `NotThere`.
    pub const READ_BACK_NOT_THERE: Name = Name::new("google.read_back_not_there");
    /// A mark proves the batch went, and what stands differs: the answer `Differs` with the places.
    pub const READ_BACK_DIFFERS: Name = Name::new("google.read_back_differs");
    /// The read back proves nothing either way: not known, never failed.
    pub const READ_BACK_NOT_KNOWN: Name = Name::new("google.read_back_not_known");
    pub const RECEIPT_WORDS: [Name; 4] = [READ_BACK_MATCHES, READ_BACK_NOT_THERE, READ_BACK_DIFFERS, READ_BACK_NOT_KNOWN];
}
