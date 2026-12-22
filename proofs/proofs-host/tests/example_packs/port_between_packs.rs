//! A port between packs (need G1), from a pack's seat: `platforms` offers it, two or more platforms fill it.

use super::platform_filler::{Encodes, LONGEST_TEXT, filler, table_encoded};
use super::platforms::{self, Choice, Described, Sent, Text, kinds, verbs};
use super::{home, rows_in_form, vault_place};
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::ActInput;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, roles};
use core_pack_api::rows::scope::Place;
use proofs_host::{Build, Vault, decode, done, owner_answer_on_host, refused};

/// A rooted vault with the offering pack and these platforms, each installed with the core's verb and one tick.
fn vault_with(fillers: &[(&'static str, Encodes)]) -> Vault {
    let mut build = Build::default().with_pack(platforms::declaration(), platforms::body());
    let mut declarations = vec![platforms::declaration()];
    for (pack, encodes) in fillers {
        let (declaration, body) = filler(pack, *encodes);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

fn choice(pack: &str) -> Choice {
    Choice { platform: Name::parse(pack).expect("a pack's name") }
}

fn text(text: &str) -> Text {
    Text { text: text.to_string() }
}

/// What the platform `pack` answers for `text`, as `send_text` reports it.
fn sent_by(pack: &str, text: &str) -> Sent {
    Sent { platform: Name::parse(pack).expect("a pack's name"), frame_bytes: format!("{pack}:{text}").len() as u64 }
}
