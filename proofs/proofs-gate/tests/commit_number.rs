//! NI-12: no answer tells a reader how many commits the reader may not see were made (design chapter 6; "the
//! cursor a reader holds counts only its own view").

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchHit, SearchQuery, SeenRow, TableSelection, TimeSelection};
use core_pack_api::VerbDecl;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Window;
use core_pack_api::rows::store::{RowKey, View};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{Asked, Told, decode, encode, id};
use proofs_harness::twin_vaults::{ReadVerb, Twins, first_leak};

/// The five reads of Memory that answer with rows, each with one question that reaches the row written after the
/// hidden acts.
fn reads_that_answer_with_rows(scene: &Scene) -> Vec<(Name, Vec<u8>)> {
    let record = Name::new("memory.record");
    vec![
        (memory_verbs::READ_ROW, encode(&scene.readable[1])),
        (memory_verbs::READ_BY_KIND, encode(&KindSelection { kind: record, limit: 0 })),
        (memory_verbs::READ_BY_PLACE, encode(&TableSelection { table: TABLE_RECORD, limit: 0 })),
        (memory_verbs::READ_BY_TIME, encode(&TimeSelection { table: TABLE_RECORD, written: Window::ALWAYS, limit: 0 })),
        (memory_verbs::SEARCH, encode(&SearchQuery { words: Some("seeds".into()), vector: None, tables: vec![TABLE_RECORD], limit: 0 })),
    ]
}

/// The rows of an applied answer, each with the `basis` of its stamp (its receipt's id) taken out.
fn rows_without_basis(verb: &Name, told: &Told) -> Vec<SeenRow> {
    assert!(told.applied, "{verb} answers the reader: {}", String::from_utf8_lossy(&told.answer));
    let output = &told.answer[b"applied:".len()..];
    let mut rows: Vec<SeenRow> = if *verb == memory_verbs::READ_ROW {
        decode::<Option<SeenRow>>(output).into_iter().collect()
    } else if *verb == memory_verbs::SEARCH {
        decode::<Vec<SearchHit>>(output).into_iter().map(|hit| SeenRow { key: hit.key, row: hit.row }).collect()
    } else {
        decode(output)
    };
    for seen in &mut rows {
        seen.row.stamp.basis = id("the basis, left out");
    }
    rows
}

fn receipt_ids(asked: &Asked) -> (Option<Id>, Option<Id>) {
    let id_of = |told: &Told| told.receipt.as_ref().map(|r| r.id.0);
    (id_of(&asked.plain), id_of(&asked.woven))
}

/// What a read gives today, shown and bounded, for one reader: the receipt's id and the `basis` of a row's stamp
/// count the hidden commits, and nothing else of an answer does. Gives the lines to print.
fn what_a_read_gives_today(reader_of: ReaderOf) -> Vec<String> {
    let scene = Scene::weave(reader_of);
    let (plain, woven) = scene.twins.commit_numbers();
    let mut shown = vec![format!("the reader of {reader_of:?}; the Store's commit number, which the Gate's view also hands a body as `View::seq`: {plain} in the plain vault, {woven} in the woven one")];
    let words = |asked: &Asked| asked.leak().map_or("the same bytes".to_string(), |l| format!("differs in {l}"));

    // Every row asked about: readable ones written before and after the hidden acts, hidden ones, a key no row had.
    let mut reads: Vec<(Name, Vec<u8>)> = scene.twins.keys().iter().map(|key| (memory_verbs::READ_ROW, encode(key))).collect();
    reads.extend(reads_that_answer_with_rows(&scene));
    for (verb, question) in reads {
        let asked = scene.twins.ask(&verb, question, scene.garden);
        assert_eq!(asked.not_made_twice(), None, "{verb}: two vaults with the same acts answer alike");
        let (rows, with_hidden) = (rows_without_basis(&verb, &asked.plain), rows_without_basis(&verb, &asked.woven));
        shown.push(format!("  {verb}, {} row(s): {}; the receipt's id {:?}", rows.len(), words(&asked), receipt_ids(&asked)));
        assert_eq!(rows, with_hidden, "{verb}: the rows differ in more than the stamp's basis");
        assert!(asked.leak().is_none_or(|l| l.receipt == ["id"]), "{verb}: of the receipt, nothing but the id may differ");
    }
    shown
}

#[test]
fn ni12_only_a_receipts_id_and_a_stamps_basis_tell_of_hidden_commits() {
    let shown = std::thread::scope(|s| {
        let readers = [ReaderOf::OnePlace, ReaderOf::EveryWorld].map(|reader_of| s.spawn(move || what_a_read_gives_today(reader_of)));
        readers.map(|reader| reader.join().expect("the reader asked")).concat()
    });
    println!("\nNI-12, what a read gives today:\n{}", shown.join("\n"));
}

/// A read of one row through the twins' views, as the harness asks a verb.
struct RowThroughTheView {
    decl: VerbDecl,
    /// Whether the `basis` of the row's stamp is part of the answer.
    with_basis: bool,
}

impl RowThroughTheView {
    fn new(with_basis: bool) -> RowThroughTheView {
        let decl = proofs_gate::declared_verbs().remove(&memory_verbs::READ_ROW).expect("the core declares memory.read_row").1;
        RowThroughTheView { decl, with_basis }
    }
}

impl ReadVerb for RowThroughTheView {
    fn decl(&self) -> &VerbDecl {
        &self.decl
    }
    fn questions(&self, about: &RowKey) -> Vec<Vec<u8>> {
        vec![encode(about)]
    }
    fn ask(&self, view: &dyn View, question: &[u8]) -> Result<Vec<u8>, Refusal> {
        let mut row = view.get(&decode::<RowKey>(question));
        if let (false, Some(row)) = (self.with_basis, &mut row) {
            row.stamp.basis = id("the basis, left out");
        }
        Ok(encode(&row))
    }
}

/// The twins join the harness: its own check walks the views of the plain and the woven vault over readable rows,
/// hidden rows and a key no row ever had, and finds no row that reaches the reader (the stamp's basis apart).
#[test]
fn h4_the_harness_finds_no_hidden_row_through_the_views_of_the_twins() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    let (plain, woven) = (scene.twins.plain(), scene.twins.woven());
    assert!(plain.get(&scene.readable[0]).is_some() && woven.get(&scene.readable[0]).is_some(), "the views show the reader a row it may read");
    for (what, key) in &scene.hidden {
        assert_eq!(woven.get(key), None, "the woven view shows the reader {what}");
    }
    let rows = |view: &dyn View| view.scan(&TABLE_RECORD, b"").len();
    assert_eq!((rows(plain), rows(woven)), (3, 3), "the reader's two records and one note, in both");
    assert_eq!(first_leak(&RowThroughTheView::new(false), &scene.twins), None);
}

/// The promise: every byte of every answer is the same, however many hidden commits were made.
#[test]
#[ignore = "NI-12, card T21: a receipt's id is made from the Store's commit number (core-gate, commit/receipt.rs, `receipt_id`) and a row's stamp carries it as `basis`; the join that is missing: the commit door mints the receipt's id"]
fn ni12_no_answer_counts_the_hidden_commits() {
    let scene = Scene::weave(ReaderOf::OnePlace);
    for (verb, question) in reads_that_answer_with_rows(&scene) {
        let asked = scene.twins.ask(&verb, question, scene.garden);
        assert_eq!(asked.leak().map(|l| l.to_string()), None, "{verb} tells the reader of hidden commits");
    }
    // The same through the harness's own check, over the views of the twins: readable rows, hidden rows, and a key
    // no row ever had.
    assert_eq!(first_leak(&RowThroughTheView::new(true), &scene.twins), None);
}
