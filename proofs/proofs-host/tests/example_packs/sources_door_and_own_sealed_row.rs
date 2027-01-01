use super::home;
use super::library::{CardArgs, card_key, kinds, verbs};
use super::memory_from_a_body::{card, vault};
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::RowKey;
use proofs_host::{decode, done};

#[test]
fn the_writer_of_a_sealed_row_is_given_it_by_a_packs_body_and_another_member_is_not() {
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let carol = vault.let_in("Carol", Some(home()));
    let sealed = PutRecordInput {
        kind: kinds::PAGE,
        text: "the member's sealed page".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: level::SEALED,
        written_from: Vec::new(),
        origin: b"sealed/own".to_vec(),
        occurred: None,
    };
    let put = vault.call_at(Some(bob), PUT_RECORD, &sealed, home());
    let key: RowKey = decode(&done(put, &PUT_RECORD).0);
    let page = Id::from_stored(&key.key).expect("a record's key is its id");

    let others = vault.call_as(
        &carol.key,
        verbs::MAKE_CARD,
        &CardArgs {
            filed_under: Some(b"carol".to_vec()),
            ..card(page, "from a page sealed by another")
        },
        home(),
    );
    assert!(
        matches!(others, CallAnswer::Refused { .. }),
        "a second member's act is not given the sealed page: {others:?}"
    );
    let _: () = vault.done_by(Some(bob.key), verbs::MAKE_CARD, &card(page, "from my own sealed page"), home());
    assert!(
        vault
            .stored_rows()
            .into_iter()
            .any(|(stored, _)| stored == card_key(page)),
        "the writer's card stands"
    );
}
