use crate::forms::slot::{Failure, FailureClass, SlotAnswer};
use crate::{declaration, verbs};

pub(crate) fn failed(class: FailureClass, detail: &str) -> SlotAnswer {
    SlotAnswer::Failed(Failure { detail: detail.into(), ..Failure::of(class) })
}

#[test]
fn only_the_organ_can_fetch_or_serve_and_members_read_status() {
    let d = declaration();
    core_pack::validate(&d).unwrap();
    assert_eq!(
        d.grant_asked.powers,
        std::collections::BTreeSet::from([verbs::SLOT_DESCRIBE, verbs::SLOT_SERVE, verbs::FETCH])
    );
    assert_eq!(d.words.role_presets.len(), 1);
    assert_eq!(d.words.role_presets[0].powers, [verbs::STATUS]);
    assert!(d.keys.iter().all(|key| !matches!(key.set_by, core_pack_api::decls::setting::SetBy::Risky)));
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.4.0 cb34f89c460458ee5889968da23cfaa08096e33fda13ac0ffb0a7eebea19a51e");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
