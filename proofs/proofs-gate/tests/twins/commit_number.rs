//! NI-12: no answer tells a reader how many commits the reader may not see were made (design chapter 6; "the
//! cursor a reader holds counts only its own view").

use core_gate::core_body::part_a::memory::{self as memory_verbs, KindSelection, SearchQuery, TableSelection, TimeSelection};
use core_pack_api::VerbDecl;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::TABLE_RECORD;
use core_pack_api::rows::scope::Window;
use core_pack_api::rows::store::{RowKey, View};
use proofs_gate::scene::{ReaderOf, Scene};
use proofs_gate::{decode, encode};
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

/// One reader asks about every row of the bench (readable ones written before and after the hidden acts, hidden
/// ones, a key no row had) and asks the five reads that answer with rows. Gives the lines to print.
fn no_read_counts_the_hidden_commits(reader_of: ReaderOf) -> Vec<String> {
    let scene = Scene::weave(reader_of);
    let (plain, woven) = scene.twins.commit_numbers();
    assert!(woven > plain, "the hidden acts are commits of the woven vault only");
    let mut shown = vec![format!("the reader of {reader_of:?}; the Store's commit number: {plain} in the plain vault, {woven} in the woven one")];
    let mut reads: Vec<(Name, Vec<u8>)> = scene.twins.keys().iter().map(|key| (memory_verbs::READ_ROW, encode(key))).collect();
    reads.extend(reads_that_answer_with_rows(&scene));
    for (verb, question) in reads {
        let asked = scene.twins.ask(&verb, question, scene.garden);
        assert!(asked.plain.applied, "{verb} answers the reader: {}", String::from_utf8_lossy(&asked.plain.answer));
        assert_eq!(asked.not_made_twice(), None, "{verb}: two vaults with the same acts answer alike");
        assert_eq!(asked.leak().map(|l| l.to_string()), None, "{verb} tells the reader of hidden commits");
        shown.push(format!("  {verb}: the same bytes; the receipt's id {:?}", asked.plain.receipt.as_ref().map(|r| r.id.0)));
    }
    shown
}

/// A read of one row through the twins' views, as the harness asks a verb.
struct RowThroughTheView {
    decl: VerbDecl,
}

impl RowThroughTheView {
    fn new() -> RowThroughTheView {
        RowThroughTheView { decl: proofs_gate::declared_verbs().remove(&memory_verbs::READ_ROW).expect("the core declares memory.read_row").1 }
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
        Ok(encode(&view.get(&decode::<RowKey>(question))))
    }
}

/// The twins join the harness: its own check walks the views of the plain and the woven vault over readable rows,
/// hidden rows and a key no row ever had, and finds no row and no byte of one that reaches the reader.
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
    assert_eq!(first_leak(&RowThroughTheView::new(), &scene.twins), None);
}

/// NI-12, the promise: every byte of every answer and of its receipt is the same, however many hidden commits were
/// made. A receipt's id is minted from no commit number (card T21), and a row's stamp carries that id as its basis.
#[test]
fn ni12_no_answer_counts_the_hidden_commits() {
    let shown = std::thread::scope(|s| {
        let readers = [ReaderOf::OnePlace, ReaderOf::EveryWorld].map(|reader_of| s.spawn(move || no_read_counts_the_hidden_commits(reader_of)));
        readers.map(|reader| reader.join().expect("the reader asked")).concat()
    });
    println!("\nNI-12, what a read gives:\n{}", shown.join("\n"));
}
