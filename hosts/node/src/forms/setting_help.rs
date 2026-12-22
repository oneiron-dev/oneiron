//! What the schemas of Setting's two writes say beside their fields (row
//! claim-keys-in-setting-help): the keys that are about claims, how one is read, edited and
//! proposed, and one whole call. Whoever asks for the schema is told ([`super::Forms::schema`]):
//! `help` by path, the full list of tools, the door.
//!
//! All of it is annotation (`description`, `examples`), so it turns no key and no value away: what
//! the door reads is the form's type, as before. A key named here may belong to a pack that is not
//! installed, so the words say none is in force and name `setting.list`, which tells.

use core_base::register::Name;
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue};
use core_pack_api::decls::setting::Value as Setting;
use core_rows::store::RowKey;
use serde_json::{Value, json};

/// The input form of `setting.set`.
const SLOT_VALUE: &str = "setting.slot_value";
/// The input form of `setting.set_at_row`.
const ROW_SLOT_VALUE: &str = "setting.row_slot_value";

const SET_SAYS: &str = "Two keys set here, at the place Vault, are about claims: \
    `memory.source_levels` (the levels of sources) and `memory.claim_admission` (how claims are \
    admitted). Read one first with setting.read, whose input is the key alone. Where its value is \
    a table (a Map), change only the entries you mean and give the whole table back: a set \
    replaces the value whole, so an entry left out is gone.";

const SET_AT_ROW_SAYS: &str = "The level of one row as a source of claims is set here, by a key of \
    the row's own pack: `tools.source.level`, `calendar.source.level`, `mail.source.level`, \
    `linear.source.level`, `rented.gce.source.level` or `import.source.level`. The example is one \
    whole input, which sets a tool to trusted. Its identifiers are illustrative: in `at.row` give \
    the `table` and the `key` of the real row. Read the level in force there first with \
    setting.read_at_row, whose input is the `at` object alone.";

/// Said of both. The two ends are the Gate's own: a write under a Grant that only proposes is held.
const PROPOSE: &str = "To propose a change, make this same call: if it is held, it waits as a \
    proposal and nothing changes until someone who may approve it does; if it is done, the change \
    is made.";

/// Said of both.
const IN_FORCE: &str = "Naming a key here does not mean that it is in force, or that its pack is \
    installed: setting.list gives the keys in force, with their values and marks. Any other key is \
    set the same way.";

/// `schema`, the fields of the form `form`, with what is said of it here; any other form's as it
/// came.
pub(super) fn annotated(form: &Name, mut schema: Value) -> Value {
    let says = match form.as_str() {
        SLOT_VALUE => SET_SAYS,
        ROW_SLOT_VALUE => {
            schema["examples"] = json!([one_tool_trusted()]);
            SET_AT_ROW_SAYS
        }
        _ => return schema,
    };
    schema["description"] = json!(format!("{says} {PROPOSE} {IN_FORCE}"));
    schema
}

/// The example, made as the form's own type: one that the form would not read does not build.
fn one_tool_trusted() -> RowSlotValue {
    let tool = Name::new("tools.tool");
    RowSlotValue {
        at: RowSlot {
            key: Name::new("tools.source.level"),
            kind: tool.clone(),
            row: RowKey::new(tool, *b"example"),
            person: None,
        },
        value: Setting::Name(Name::new("trusted")),
    }
}
