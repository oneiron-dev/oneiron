//! Card T8: a row that leaves a reader's sight is a row removed, and no reason is given, so a delete and a move out
//! of sight look alike to the reader.

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchQuery, SeenRow, TableSelection, TimeSelection};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::rows::store::RowKey;
use proofs_test_client::forms::ListArgs;
use proofs_gate::scene::record;
use proofs_gate::{GateTwins, Who, decode, done, encode, id};

/// Every read that could show the row or count it, as the reader asks it after the row left.
fn the_reader_sees_the_same(twins: &GateTwins, garden: Place, key: &RowKey) {
    let record = core_memory::shapes::KIND_RECORD;
    let reads = [
        (memory_verbs::READ_ROW, encode(key)),
        (memory_verbs::READ_BY_KIND, encode(&KindSelection { kind: record, limit: 0 })),
        (memory_verbs::READ_BY_PLACE, encode(&TableSelection { table: TABLE_RECORD, limit: 0 })),
        (memory_verbs::READ_BY_TIME, encode(&TimeSelection { table: TABLE_RECORD, written: Window::ALWAYS, limit: 0 })),
        (memory_verbs::SEARCH, encode(&SearchQuery {
            words: Some("seeds".into()), vector: None, tables: vec![TABLE_RECORD], limit: 0, inside: Vec::new(),
        })),
        (proofs_test_client::verbs::LIST, encode(&ListArgs { count: None })),
    ];
    for (verb, question) in reads {
        let asked = twins.ask(&verb, question, garden);
        assert!(asked.plain.applied, "{verb} answers the reader: {}", String::from_utf8_lossy(&asked.plain.answer));
        assert_eq!(asked.not_made_twice(), None, "{verb}: two vaults with the same acts answer alike");
        assert_eq!(asked.leak(), None, "{verb} tells the reader how the row left");
        if verb == memory_verbs::READ_ROW {
            let seen: Option<SeenRow> = decode(&asked.plain.answer[b"applied:".len()..]);
            assert_eq!(seen, None, "the row is out of the reader's sight after its removal");
        }
    }
}

/// The card: a row put again at another place leaves the reader's sight as a delete does.
#[test]
#[ignore = "card T8: no verb moves a row to another place or band (memory.put_record under the row's id is refused with memory.row_exists); the join that is missing: Memory's put that changes a row's place or read class, told as a removal under the old and a put under the new"]
fn t8_a_delete_and_a_move_to_another_place_give_the_reader_the_same_bytes() {
    let (vault, devices, base, garden) = super::one_place();
    let twins = GateTwins::of(vault, devices, base.reader, garden);
    let key = &base.readable[0];
    done(twins.in_the_plain_twins_only(Who::Owner, &memory_verbs::DELETE, encode(key), garden));
    let same = record("seeds for the garden", "first", level::PRIVATE);
    let cellar = Place::whole_world(id("the cellar's world"));
    done(twins.hidden(Who::Owner, &memory_verbs::PUT_RECORD, encode(&same), cellar));
    the_reader_sees_the_same(&twins, garden, key);
}
