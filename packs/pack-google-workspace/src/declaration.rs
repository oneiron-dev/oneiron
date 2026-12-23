//! The declaration of the google pack: everything the core carries it by. Data only. No kind, no verb a person
//! calls, no job, no hook: three entries that fill `tools.module`, three keys and the table of outside requests.

use crate::{PACK, entries, keys, ports, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{AbsentEnd, CompareRule, KeyDecl, Value, ValueType};
use core_pack_api::{BodyForm, Declaration, FileDecl, GrantAsked, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The setup skill: how the module is brought into use through the pack `tools`.
pub const SETUP_TEXT: &[u8] = include_bytes!("../SETUP.md");

/// Today's value of the bound the old connector held as a constant (old `workspace_connector/drive.rs`
/// `MAX_PAGE_SIZE`): the vendor's own, a default with its reason, which the Owner may change. The bounds on a batch's
/// requests and on a call's ranges are not set: Google refuses what is past its own.
pub mod defaults {
    /// Drive's largest page of the change list.
    pub const DRIVE_PAGE_SIZE: i64 = 1000;
}

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::Compiled;
    // One verb for each operation of the port: all three are reads (none writes a row, sends or counts).
    // NAMES[tool-connectors]: the port, its operations and their forms.
    d.verbs = vec![
        VerbDecl::read(entries::DESCRIBE, ports::FORM_DESCRIBE, ports::FORM_DESCRIBED).filling(ports::MODULE, ports::DESCRIBE),
        VerbDecl::read(entries::PLAN, ports::FORM_PLAN, ports::FORM_PLANNED).filling(ports::MODULE, ports::PLAN),
        VerbDecl::read(entries::READ_BACK, ports::FORM_READ_BACK, ports::FORM_READ_BACK_ANSWER).filling(ports::MODULE, ports::READ_BACK),
    ];
    d.ports_filled = vec![ports::MODULE];
    d.grant_asked = GrantAsked { powers: [entries::DESCRIBE, entries::PLAN, entries::READ_BACK].into_iter().collect() };
    // A cap nobody has set is no cap; one that is set binds.
    let not_set = |name: Name| {
        KeyDecl::new(
            name,
            Value::Absent,
            Value::Int(0),
            CompareRule::SmallerIsStricter,
        )
        .absent(AbsentEnd::Loosest, ValueType::Int)
    };
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    d.keys = vec![
        not_set(keys::BATCH_REQUESTS),
        not_set(keys::SHEETS_RANGES),
        int(keys::DRIVE_PAGE_SIZE, defaults::DRIVE_PAGE_SIZE),
    ];
    d.words = Words { error_words: words::ERROR_WORDS.to_vec(), receipt_words: words::RECEIPT_WORDS.to_vec(), ..Words::default() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("SETUP.md", SETUP_TEXT)];
    d.requests = crate::wire::requests();
    d
}
