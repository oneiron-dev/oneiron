#[path = "../../declaration_pin.rs"]
mod declaration_pin;

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.1.0 4bbf265cee02ab607ba845bc025f0800e2945200ee87909f1556ea478ae3f5f4",
    );
}

#[test]
fn deadline_can_interrupt_graph_construction_after_seed_resolution() {
    use crate::{SpeakerRole, arms, corpus};
    use core_pack_api::rows::{memory::TABLE_RECORD, store::RowKey};
    use forms_recall_ranking::ArmAsked;
    use std::cell::Cell;
    let key = RowKey::new(TABLE_RECORD, vec![0; 16]);
    let docs = [(key.clone(), (0, "cedar".into(), SpeakerRole::Unknown))].into();
    let asked = ArmAsked {
        question: "cedar".into(),
        seeds: vec![key],
        ..Default::default()
    };
    let checks = Cell::new(0);
    let result = corpus::rank(&arms::GRAPH_PPR, &asked, docs, false, &|| {
        checks.set(checks.get() + 1);
        if checks.get() >= 5 {
            Err(corpus::Expired)
        } else {
            Ok(())
        }
    });
    assert!(result.is_err());
}
