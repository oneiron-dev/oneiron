//! What the schemas of Setting's two writes say beside their fields (row
//! claim-keys-in-setting-help): the keys that are about claims, how one is read, edited and
//! proposed, and one whole call. Whoever asks for the schema is told ([`super::Forms::schema`]):
//! `help` by path, the full list of tools, the door. The write at a place also says how
//! `recall.floor` is written (row a-space-nobody-measured-gets-no-floor): its entries have a shape
//! and a unit, which no other schema tells.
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

/// Said of `setting.set` alone. The pack that declares the key reads its entries, not the core: a
/// value of another shape is taken here, and refused where the floors are needed.
const FLOOR_SAYS: &str = "`recall.floor` holds the floors a vector score is judged by in ranked \
    search. It is a table too. Each entry is one pair, a Map of two Ints: {\"weak\": <0..=100>, \
    \"strong\": <0..=100>}, weak <= strong, in hundredths (30 is a cosine of 0.30). It is named in \
    one of three ways: `<space>/<kind>` for one kind of row in one embedding space, `<space>` for \
    every kind in that space, `default` for every space with no entry of its own. A space is \
    written as its id in hex (`<space_hex>`, `<space_hex>/<kind>`), as memory.vector_status gives \
    it. A space that no entry is for has no floor. While an entry has another shape, recall.ask is \
    refused and names it.";

const DISCLAIM_SAYS: &str = "`sandbox.unproven_fence.disclaim_responsibility` (Bool, off by \
    default, at Vault or Machine) applies to unfenced macOS runs: when turned on, macOS asks for \
    permissions in the program's own name, and grants given to the Engine do not reach the \
    program.";

/// Said of `setting.set` alone: the two numbers of one machine's store (row
/// a-vault-is-larger-than-its-memory), each with its default in the words of that row.
const STORE_SAYS: &str = "`store.memory_bytes` (a Text, at Machine) is how much memory the store \
    may take for what it holds of its files: a number of bytes written in digits, or \"free\" \
    (every page read stays). Its default is a quarter of the memory the process may use. It \
    refuses nothing and changes no answer. `store.room_bytes` (a Text, at Machine) is how many \
    bytes the vault's folder may take: a number of bytes written in digits, or \"free\". Its \
    default is the disk's own end (\"free\"). A write that would pass it is refused with \
    store.no_room and nothing of it is written; with room again the same write lands.";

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
        SLOT_VALUE => format!(
            "{SET_SAYS} {FLOOR_SAYS} {DISCLAIM_SAYS} {STORE_SAYS} {}",
            core_machine::UNIT_READABLE_PATHS_TEXT
        ),
        ROW_SLOT_VALUE => {
            schema["examples"] = json!([one_tool_trusted()]);
            SET_AT_ROW_SAYS.into()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::Forms;

    /// Whoever asks for the schema of `setting.set`'s input reads there how `recall.floor` is
    /// written: the three ways to name an entry, the pair it holds, and the unit.
    #[test]
    fn the_schema_of_a_set_says_how_the_floors_of_ranked_search_are_written() {
        let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
        let schema = forms.schema(&Name::new(SLOT_VALUE)).unwrap();
        let says = schema["description"].as_str().unwrap();
        let (_, of_floors) = says
            .split_once(pack_recall_ranking::keys::FLOOR.as_str())
            .unwrap();
        for word in [
            "`<space>`",
            "`<space>/<kind>`",
            "`default`",
            "`<space_hex>`",
            "`<space_hex>/<kind>`",
            "{\"weak\": <0..=100>, \"strong\": <0..=100>}",
            "weak <= strong",
            "hundredths",
        ] {
            assert!(of_floors.contains(word), "{word}: {says}");
        }
    }

    /// Row a-vault-is-larger-than-its-memory: whoever asks for the schema of `setting.set`'s input reads the
    /// default of the store's number of memory and of its room, each in the words the Setting itself gives.
    #[test]
    fn the_schema_of_a_set_says_the_defaults_of_the_stores_memory_and_of_its_room() {
        use core_gate::tables::{FREE, MEMORY_DEFAULT, keys};
        let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
        let schema = forms.schema(&Name::new(SLOT_VALUE)).unwrap();
        let says = schema["description"].as_str().unwrap();
        let (_, of_memory) = says.split_once(keys::MEMORY_BYTES.as_str()).unwrap();
        let (of_memory, of_room) = of_memory.split_once(keys::ROOM_BYTES.as_str()).unwrap();
        assert!(
            of_memory.contains(&format!("Its default is {MEMORY_DEFAULT}.")),
            "{says}"
        );
        let room_default = format!("Its default is the disk's own end (\"{FREE}\").");
        assert!(of_room.contains(&room_default), "{says}");
        assert!(of_room.contains("store.no_room"), "{says}");
    }

    #[test]
    fn the_schema_of_a_set_explains_disclaim_responsibility_in_plain_words() {
        let forms = Forms::of(&core_gate::tables::core_decl().unwrap(), &[], &[]);
        let schema = forms.schema(&Name::new(SLOT_VALUE)).unwrap();
        let says = schema["description"].as_str().unwrap();
        let (_, of_disclaim) = says
            .split_once(pack_sandbox_runner::keys::UNPROVEN_FENCE_DISCLAIM_RESPONSIBILITY.as_str())
            .unwrap();
        for phrase in [
            "off by default",
            "macOS asks for permissions in the program's own name",
            "grants given to the Engine do not reach the program",
        ] {
            assert!(of_disclaim.contains(phrase), "{phrase}: {says}");
        }
    }
}
