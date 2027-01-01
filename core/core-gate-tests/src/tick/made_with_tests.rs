use crate::g1::{at, call, done, with_packs};
use crate::laboratory::world;
use crate::{Receipt, ReceiptEnd};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::act::MadeWith;
use core_rows::scope::Place;
use core_rows::store::RowKey;

mod model_reads;

const MODEL_A: &str = "stand-in/a@1";

fn made_with(model: &str, answered: Option<&str>, kit: Option<Id>) -> Option<MadeWith> {
    Some(MadeWith { model: model.to_string(), answered: answered.map(str::to_string), kit })
}

#[test]
fn n4_a_receipt_stored_before_the_field_reads_with_none_and_is_written_again_unchanged() {
    /// The receipt as it was before need N4: the same fields by the same names, without `made_with`.
    #[derive(serde::Serialize, serde::Deserialize)]
    struct ReceiptBefore {
        id: crate::types::ReceiptId,
        call: crate::types::CallId,
        verb: Name,
        actor: core_decls::grant::Holder,
        for_whom: core_decls::grant::Holder,
        place: Place,
        at: core_rows::scope::Moment,
        machine: Id,
        under: Vec<Id>,
        end: ReceiptEnd,
        word: Option<Name>,
        changed: Vec<RowKey>,
        acts: Vec<core_vault::ActId>,
        outer: Option<crate::types::CallId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proved: Option<String>,
    }
    let dir = tempfile::tempdir().expect("a temporary folder");
    let mut gate = with_packs(&dir, &[model_reads::model()]);
    let now = done(call(&mut gate, "offer a", "model.offer_moves", &MODEL_A, world("model"), at(2_000))).1;
    let before = ReceiptBefore { id: now.id, call: now.call, verb: now.verb.clone(), actor: now.actor, for_whom: now.for_whom, place: now.place, at: now.at, machine: now.machine, under: now.under.clone(), end: now.end, word: now.word.clone(), changed: now.changed.clone(), acts: now.acts.clone(), outer: now.outer, proved: now.proved.clone() };
    let stored_before = core_rows::form::encode(&before).expect("the old receipt encodes");
    let read: Receipt = core_rows::form::decode(&stored_before).expect("a receipt stored before the field reads");
    assert_eq!((read.made_with.clone(), &read), (None, &now));
    assert_eq!(core_rows::form::encode(&read).expect("it encodes"), stored_before, "written again, the bytes are the same");
    // With a model named, the field is in the bytes and reads back.
    let named = Receipt { made_with: made_with(MODEL_A, Some("stand-in/quiet@7"), Some(crate::laboratory::id("model kit"))), ..now };
    let stored = core_rows::form::encode(&named).expect("it encodes");
    assert_eq!(core_rows::form::decode::<Receipt>(&stored).expect("it reads"), named);
    assert_ne!(stored, stored_before, "the named receipt is other bytes");
}
