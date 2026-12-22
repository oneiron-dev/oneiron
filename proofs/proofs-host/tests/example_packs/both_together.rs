//! Both needs together, the shape many packs have: the entry that HEARS asks a port's FILLER. `labels` hears a
//! note and asks `label-maker`, the pack its Setting names, for the label's text.

use super::heard_change::{build, labels_of, own_acts, put};
use super::label_maker::{self, LONG, LabelMakerBody, MAKE, SHORT};
use super::labels::{self, KEY_MAKER, Label};
use super::vault_place;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::{Declaration, Undo};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::decls::setting::Value;
use proofs_host::{Vault, done};

/// A rooted vault with the notes pack, the pack that hears it and the label-maker, and the Owner's Setting that
/// names the label-maker as the pack which makes a label's text.
fn vault() -> Vault {
    vault_with(label_maker::declaration(), label_maker::body())
}

/// The same vault with this declaration and body of the label-maker.
fn vault_with(maker: Declaration, body: LabelMakerBody) -> Vault {
    let mut vault = Vault::open(build().with_pack(maker.clone(), body));
    for declaration in [proofs_test_client::declaration(), labels::declaration(), maker] {
        vault.install(&declaration);
    }
    done(vault.set(None, KEY_MAKER, Value::Name(label_maker::PACK)), &setting_verbs::SET);
    vault
}

fn texts(labels: &[(Vec<u8>, Label)]) -> Vec<Name> {
    labels.iter().map(|(_, label)| label.text.clone()).collect()
}
