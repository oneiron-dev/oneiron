//! CAL-N1. An owner admits imports per calendar page, once across machines.

use super::library::{FactArgs, KEY_IMPORT_SETTLES, PageArgs, TopicArgs, kinds, verbs};
use super::memory_from_a_body::{elsewhere, vault};
use core_gate::core_body::part_a::setting::{RowSlot, RowSlotValue, SET_AT_ROW};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{ApprovalState, ClaimBody, ClaimId, EntityId, RecordId, claim_key, record_key};
use proofs_host::Vault;

fn approval(vault: &mut Vault, topic: Id, fact: Id) -> ApprovalState {
    let rows = vault.rows_and_reopen();
    let key = claim_key(EntityId(topic), ClaimId(fact));
    rows.into_iter()
        .find(|(at, _)| *at == key)
        .and_then(|(_, row)| row.read::<ClaimBody>())
        .expect("the claim is stored")
        .approval
}

fn admit(page: Id) -> RowSlotValue {
    RowSlotValue {
        at: RowSlot {
            key: KEY_IMPORT_SETTLES,
            kind: kinds::PAGE,
            row: record_key(RecordId(page)),
            person: None,
        },
        value: Value::Bool(true),
    }
}

// A pack row has no signed RowWrite, so its setting currently stays on the installing machine.
#[test]
#[ignore = "TRIAL[fo-c-gate-13c]: the admission is sync: install; a value at a pack's row is never signed, so it does not travel"]
fn an_admission_the_owner_set_on_one_machine_settles_an_import_on_another() {
    let mut first = vault();
    let mut second = first.pair_a_second_machine();
    let page = |vault: &mut Vault, text: &str| -> Id {
        vault.owner(verbs::ADD_PAGE, &PageArgs { text: text.into() }, elsewhere())
    };
    let (admitted, other) = (page(&mut first, "a calendar"), page(&mut first, "another calendar"));
    let topic: Id = first.owner(
        verbs::PUT_TOPIC,
        &TopicArgs {
            name: "cellars".into(),
            text: "a text kept elsewhere".into(),
            page: admitted,
            made_up_view: false,
        },
        elsewhere(),
    );
    let set = first.owner_answer(SET_AT_ROW, &admit(admitted), elsewhere());
    first.done_or_confirmed(set, &SET_AT_ROW);
    let machine = second.this_machine();
    first.give(machine, None, &[verbs::IMPORT_FACT, powers::READ], Reach::Vault);
    // A Grant by name starts at "always ask"; the Owner's row lets reversible work go, as an import is.
    first.never_ask_for_reversible_work();
    first.give_a_full_copy(&mut second);
    let import = |vault: &mut Vault, value: &str, page: Id| -> Id {
        vault.owner(verbs::IMPORT_FACT, &FactArgs { topic, value: value.into(), page }, elsewhere())
    };

    for (page, value, expected) in [
        (admitted, "a meeting at ten", ApprovalState::Approved),
        (other, "a meeting at eleven", ApprovalState::Proposed),
    ] {
        let fact = import(&mut second, value, page);
        assert_eq!(approval(&mut second, topic, fact), expected, "{value}");
    }
}
