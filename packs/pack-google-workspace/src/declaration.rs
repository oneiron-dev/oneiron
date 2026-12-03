//! The declaration of the google pack: everything the core carries it by. Data only. No kind, no verb a person
//! calls, no job, no hook: three entries that fill `tools.module`, three keys and the table of outside requests.

use crate::{PACK, entries, keys, ports, words};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, KeyDecl, Value};
use core_pack_api::{BodyForm, Declaration, FileDecl, GrantAsked, VerbDecl, Version, Words};

pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models that says what the pack is for.
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The setup skill: how the module is brought into use through the pack `tools`.
pub const SETUP_TEXT: &[u8] = include_bytes!("../SETUP.md");

/// Today's values of the bounds the old connector held as constants (old `workspace_connector/requests.rs`
/// `MAX_REQUESTS`, `sheets/tools.rs` `MAX_RANGES`, `drive.rs` `MAX_PAGE_SIZE`). Each is the vendor's own bound or
/// the old connector's: a default with its reason, which the Owner may change.
pub mod defaults {
    /// Google takes at most 500 requests in one batch of changes.
    pub const BATCH_REQUESTS: i64 = 500;
    /// The old connector's bound on the ranges of one Sheets call.
    pub const SHEETS_RANGES: i64 = 100;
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
    let int = |name: Name, value: i64| KeyDecl::new(name, Value::Int(value), Value::Int(value), CompareRule::NotComparable);
    d.keys = vec![int(keys::BATCH_REQUESTS, defaults::BATCH_REQUESTS), int(keys::SHEETS_RANGES, defaults::SHEETS_RANGES), int(keys::DRIVE_PAGE_SIZE, defaults::DRIVE_PAGE_SIZE)];
    d.words = Words { error_words: words::ERROR_WORDS.to_vec(), receipt_words: words::RECEIPT_WORDS.to_vec(), ..Words::default() };
    d.files = vec![FileDecl::of("PACK.md", PACK_TEXT), FileDecl::of("SETUP.md", SETUP_TEXT)];
    d.requests = crate::wire::requests();
    d
}
