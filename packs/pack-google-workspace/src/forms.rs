//! The forms of the port `tools.module`, which the pack `tools` publishes: they are written once, in `forms-tools`, and
//! their path in this pack is this module. Postcard-encoded serde values; a JSON value travels as its JSON text in a
//! `String`.

pub use forms_tools::{
    DataClass, ModuleDescribe, ModuleDescribed, ModulePlan, ModulePlanned, ModuleReadBack,
    ModuleReadBackAnswer, ModuleRequestShape, ModuleTool, PlannedRequest, ToolClass,
};

/// The longest text of [`ModuleReadBackAnswer::Differs`]; a longer one is cut.
pub const READ_BACK_DIFFERS_BYTES: usize = 512;
