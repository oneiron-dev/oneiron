//! A corpus collection inside the vault: pages cut into chunks that are rows of their own, a folder a host watches
//! fed by deltas, the two shipped rule sets, the search over the chunks, and a project's repository by name.

use crate::fixtures::{
    attach, batches, desk, document, documents_of, folder, home, installed, only_document, read,
    request, run, upload, zip_of,
};
use core_pack_api::ContentHash;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::RowKey;
use pack_source_import::forms::{
    Adapter, Attach, BatchNamed, ChunkSeen, Counts, FolderDelta, FolderItem, Format, ItemSeen,
    ItemState, LeftOutWhy, Planned, Ran, Read, ReadAnswer, RepoBind, RepoListAsked, RepoListed,
    RetractMode, RouteField, RouteMatch, RoutePreset, RouteRule, RouteTest, SearchAsked,
    SearchHits, SourceRoute, SourceStated, Undone,
};
use pack_source_import::normalized::sha256;
use pack_source_import::{keys, kinds, receipts, verbs, words};
use proofs_host::{Vault, decode, done, refused};

const TIDES: &[u8] = b"---\n\
title: Tides\n\
tags: [harbour, Tide Tables]\n\
project: Harbour log\n\
type: reference\n\
---\n\
# Tides\n\
\n\
The tide table hangs by the door.\n\
\n\
# Boats\n\
\n\
The skiff is moored at the quay.\n";
const TIDES_LATER: &[u8] = b"---\n\
title: Tides\n\
tags: [harbour, Tide Tables]\n\
project: Harbour log\n\
type: reference\n\
---\n\
# Tides\n\
\n\
The tide table hangs by the door.\n\
\n\
# Boats\n\
\n\
The skiff is hauled out for the winter.\n";

fn chunks(vault: &mut Vault, document: Id) -> Vec<ChunkSeen> {
    match read(vault, Read::Chunks { document }) {
        ReadAnswer::Chunks(seen) => seen.chunks,
        other => panic!("chunks were asked for: {other:?}"),
    }
}

fn items(vault: &mut Vault, batch: Id) -> Vec<ItemSeen> {
    match read(vault, Read::Items { batch }) {
        ReadAnswer::Items(items) => items,
        other => panic!("items were asked for: {other:?}"),
    }
}

fn undo(vault: &mut Vault, batch: Id) -> Undone {
    vault.owner(verbs::BATCH_UNDO, &BatchNamed { batch }, home())
}

/// The rows of `import.chunk` the store holds, standing or archived.
fn stored_chunks(vault: &mut Vault) -> usize {
    let rows = vault.rows_and_reopen();
    rows.iter()
        .filter(|(_, row)| row.kind == kinds::CHUNK)
        .count()
}

fn file(id: &str, bytes: &[u8]) -> FolderItem {
    FolderItem {
        id: id.to_owned(),
        sha256: sha256(bytes),
        bytes: bytes.to_vec(),
        mtime_ms: 1_800_000_000_000,
        tags: Vec::new(),
    }
}

fn delta_of(source: Id, items: Vec<FolderItem>, deleted: &[&str], complete: bool) -> FolderDelta {
    FolderDelta {
        source,
        items,
        deleted: deleted.iter().map(|id| (*id).to_owned()).collect(),
        complete,
    }
}

fn delta(vault: &mut Vault, source: Id, items: Vec<FolderItem>, deleted: &[&str]) -> Ran {
    let args = delta_of(source, items, deleted, true);
    vault.owner(verbs::FOLDER_DELTA, &args, home())
}

fn watched(vault: &mut Vault, route: Option<SourceRoute>) -> Id {
    let args = Attach {
        adapter: match route {
            Some(route) => Adapter::Routed {
                format: Format::FolderDelta,
                route,
            },
            None => Adapter::Shipped(Format::FolderDelta),
        },
        standing: true,
    };
    let source: SourceStated = vault.owner(verbs::SOURCE_ATTACH, &args, home());
    source.source
}

fn preset(preset: RoutePreset) -> Option<SourceRoute> {
    Some(SourceRoute {
        preset: Some(preset),
        ..SourceRoute::default()
    })
}

fn search(vault: &mut Vault, query: &str) -> SearchHits {
    search_with(vault, query, None, None)
}

fn search_with(
    vault: &mut Vault,
    query: &str,
    project: Option<&str>,
    tag: Option<&str>,
) -> SearchHits {
    let asked = SearchAsked {
        query: query.to_owned(),
        project: project.map(str::to_owned),
        tag: tag.map(str::to_owned),
        limit: 0,
    };
    // What a restore owes the index (the entries of a row that comes back from the archive) is filled by a tick.
    vault.ticks(2);
    vault.owner(verbs::SEARCH, &asked, home())
}

fn counts(seen: u32, landed: u32, known: u32, superseded: u32, retracted: u32) -> Counts {
    Counts {
        seen,
        landed,
        known,
        superseded,
        retracted,
        ..Counts::default()
    }
}

#[test]
fn a_page_is_cut_into_chunks_that_are_rows_and_a_new_version_keeps_the_ones_whose_words_stand() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let first = run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES)], &[]),
        None,
    );
    let before = only_document(&mut vault, first.batch);
    let seen = document(&mut vault, before);
    assert_eq!(
        seen.tags,
        ["harbour", "Tide Tables"],
        "the front matter's tags, as written"
    );
    assert_eq!(seen.project.as_deref(), Some("Harbour log"));
    assert_eq!(seen.note_type.as_deref(), Some("reference"));
    let cut = chunks(&mut vault, before);
    let named: Vec<_> = cut
        .iter()
        .map(|chunk| (chunk.heading.as_str(), chunk.text.as_str(), chunk.order))
        .collect();
    assert_eq!(
        named,
        [
            ("Tides", "# Tides\n\nThe tide table hangs by the door.", 0),
            ("Boats", "# Boats\n\nThe skiff is moored at the quay.", 1),
        ],
        "a heading opens a chunk, and the front matter is no chunk"
    );
    assert!(cut.iter().all(|chunk| chunk.document == before));
    assert_eq!(stored_chunks(&mut vault), 2);

    // The second section changes: its chunk is born, the first is the SAME row, the old second is archived.
    let second = run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES_LATER)], &[]),
        None,
    );
    assert_eq!(second.counts, counts(1, 0, 0, 1, 0));
    let after = only_document(&mut vault, second.batch);
    let recut = chunks(&mut vault, after);
    assert_eq!(recut.len(), 2);
    assert_eq!(
        recut[0].chunk, cut[0].chunk,
        "the chunk whose words stand is the same row"
    );
    assert_eq!(recut[0].segment, cut[0].segment);
    assert_ne!(
        recut[1].chunk, cut[1].chunk,
        "changed words are a new chunk"
    );
    assert!(recut[1].text.contains("hauled out"));
    assert_eq!(
        stored_chunks(&mut vault),
        3,
        "nothing is written twice and nothing is erased"
    );
    assert!(
        search(&mut vault, "quay").hits.is_empty(),
        "the chunk the text no longer holds is put away"
    );
    let found = search(&mut vault, "skiff winter");
    assert_eq!(found.hits[0].chunk, Some(recut[1].chunk));
    assert_eq!(
        (found.hits[0].document, found.hits[0].heading.as_str()),
        (after, "Boats")
    );
    let kept = search(&mut vault, "tide table door");
    assert_eq!(
        (kept.hits[0].chunk, kept.hits[0].document),
        (Some(cut[0].chunk), after),
        "the chunk both versions hold is answered under the version that stands"
    );

    // The undo brings the first version back with its own chunks, and a second undo puts everything away.
    assert_eq!(undo(&mut vault, second.batch).archived, 1);
    let back: Vec<Id> = chunks(&mut vault, before)
        .iter()
        .map(|chunk| chunk.chunk)
        .collect();
    assert_eq!(back, [cut[0].chunk, cut[1].chunk]);
    assert_eq!(search(&mut vault, "quay").hits[0].chunk, Some(cut[1].chunk));
    assert!(search(&mut vault, "hauled").hits.is_empty());
    assert_eq!(undo(&mut vault, first.batch).archived, 1);
    assert!(
        search(&mut vault, "tide").hits.is_empty(),
        "no chunk of an archived page is found"
    );
    assert_eq!(stored_chunks(&mut vault), 3);
}

#[test]
fn an_erase_of_a_version_takes_every_chunk_of_its_words_and_no_chunk_is_in_an_okf_bundle() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES)], &[]),
        None,
    );
    let later = run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES_LATER)], &[]),
        None,
    );
    let newest = only_document(&mut vault, later.batch);
    let written: pack_source_import::forms::OkfWritten = vault.owner(
        verbs::OKF_WRITE,
        &pack_source_import::forms::OkfAsked {},
        home(),
    );
    assert_eq!(
        written.concepts, 1,
        "the page is in the bundle once, as its document"
    );

    vault.erase(&RowKey::by_id(TABLE_ENTITY, newest), home());
    assert!(
        vault.tables_holding(b"hauled out").is_empty(),
        "no row holds a word only the erased version had"
    );
    vault.reopen();
    // The chunk the two versions shared went with the erased one: what is left is the first version's own.
    assert_eq!(stored_chunks(&mut vault), 1);
    assert!(search(&mut vault, "tide table").hits.is_empty());
    let again = run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES_LATER)], &[]),
        None,
    );
    assert_eq!(
        again.counts,
        counts(1, 0, 1, 0, 0),
        "the erased page does not land again"
    );
    assert_eq!(stored_chunks(&mut vault), 1);
}

#[test]
fn a_folder_delta_lands_supersedes_skips_and_retracts_and_a_delta_that_changes_nothing_writes_nothing()
 {
    let mut vault = installed();
    let source = watched(&mut vault, None);
    let (a, b) = (
        b"# Alder\n\nThe alder leans over the weir.\n".as_slice(),
        b"# Birch\n\nThe birch was felled in March.\n".as_slice(),
    );
    let first = delta(
        &mut vault,
        source,
        vec![file("trees/alder.md", a), file("trees/birch.md", b)],
        &[],
    );
    assert_eq!(first.counts, counts(2, 2, 0, 0, 0));
    let landed = items(&mut vault, first.batch);
    assert!(
        landed.iter().any(|item| item.sha256 == Some(sha256(a))),
        "the file's SHA-256 is kept beside it"
    );
    let documents = documents_of(&mut vault, first.batch);
    let titles: Vec<_> = documents
        .iter()
        .map(|id| document(&mut vault, *id).title)
        .collect();
    assert_eq!(
        titles
            .iter()
            .filter(|title| *title == "Alder" || *title == "Birch")
            .count(),
        2
    );

    // The same files again, whole or only listed: known, and not one row is written.
    let again = delta_of(
        source,
        vec![file("trees/alder.md", a), file("trees/birch.md", b)],
        &[],
        true,
    );
    let (bytes, receipt) = done(
        vault.owner_answer(verbs::FOLDER_DELTA, &again, home()),
        &verbs::FOLDER_DELTA,
    );
    assert_eq!(decode::<Ran>(&bytes).counts, counts(2, 0, 2, 0, 0));
    assert_eq!(receipt.word, Some(receipts::KNOWN));
    let listed = |bytes: &[u8], id: &str| FolderItem {
        bytes: Vec::new(),
        ..file(id, bytes)
    };
    let only_listed = delta(
        &mut vault,
        source,
        vec![listed(a, "trees/alder.md"), listed(b, "trees/birch.md")],
        &[],
    );
    assert_eq!(only_listed.counts, counts(2, 0, 2, 0, 0));
    assert_eq!(
        batches(&mut vault, Some(source)).len(),
        1,
        "a delta that changes nothing leaves no batch"
    );
    // A file the vault does not hold under the listed hash is left out: the host sends it whole.
    let unknown = delta(
        &mut vault,
        source,
        vec![listed(b"other words", "trees/alder.md")],
        &[],
    );
    assert_eq!(
        (unknown.counts.left_out, unknown.left_out[0].why),
        (1, LeftOutWhy::NotRead)
    );
    // Bytes that are not the ones the host hashed land nothing.
    let torn = FolderItem {
        sha256: sha256(b"something else"),
        ..file("trees/cedar.md", b"# Cedar\n\nwords\n")
    };
    assert_eq!(
        delta(&mut vault, source, vec![torn], &[]).left_out[0].why,
        LeftOutWhy::Unreadable
    );

    // An edit supersedes; a file the delta does not name is left as it is.
    let a2 = b"# Alder\n\nThe alder fell into the weir.\n".as_slice();
    let edited = delta(&mut vault, source, vec![file("trees/alder.md", a2)], &[]);
    assert_eq!(edited.counts, counts(1, 0, 0, 1, 0));
    assert_eq!(search(&mut vault, "birch").hits.len(), 1);

    // A scan that did not reach the folder's end retracts NOTHING.
    let partial = delta_of(source, Vec::new(), &["trees/birch.md"], false);
    let ran: Ran = vault.owner(verbs::FOLDER_DELTA, &partial, home());
    assert_eq!(ran.counts, Counts::default());
    assert_eq!(search(&mut vault, "birch").hits.len(), 1);
    // A complete one archives the page and leaves its tombstone: when, and the hash its text had.
    let gone = delta(&mut vault, source, Vec::new(), &["trees/birch.md"]);
    assert_eq!(gone.counts, counts(0, 0, 0, 0, 1));
    let [tombstone]: [ItemSeen; 1] = items(&mut vault, gone.batch).try_into().expect("one item");
    assert_eq!(
        (tombstone.state, tombstone.document),
        (ItemState::Retracted, None)
    );
    assert!(tombstone.retracted_at.is_some());
    assert_eq!(tombstone.gone_hash, Some(ContentHash::of(b).0));
    assert!(
        search(&mut vault, "birch").hits.is_empty(),
        "its chunks went with it"
    );
    // The undo of the retraction brings it back, and so does the file's return.
    undo(&mut vault, gone.batch);
    assert_eq!(search(&mut vault, "birch").hits.len(), 1);
    let gone = delta(&mut vault, source, Vec::new(), &["trees/birch.md"]);
    assert_eq!(gone.counts.retracted, 1);
    let back = delta(&mut vault, source, vec![file("trees/birch.md", b)], &[]);
    assert_eq!(back.counts, counts(1, 1, 0, 0, 0));
    assert_eq!(search(&mut vault, "birch").hits.len(), 1);

    // A watched folder is fed by deltas alone, and a delta feeds no other source.
    let handed = upload(&mut vault, &zip_of(&[("trees/alder.md", a)], &[]));
    let by_run = vault.owner_answer(verbs::RUN, &request(source, Some(handed), None), home());
    assert_eq!(refused(by_run).word, words::NOT_A_FOLDER_SOURCE);
    let plain = folder(&mut vault, true);
    let by_delta = vault.owner_answer(
        verbs::FOLDER_DELTA,
        &delta_of(plain, vec![file("a.md", a)], &[], true),
        home(),
    );
    assert_eq!(refused(by_delta).word, words::NOT_A_FOLDER_SOURCE);
}

#[test]
fn a_delta_that_names_a_path_of_the_machine_is_refused_whole_and_no_row_holds_a_files_path() {
    let mut vault = installed();
    let source = watched(&mut vault, None);
    let words_of = b"# Alder\n\nThe alder leans over the weir.\n".as_slice();
    for id in [
        "/var/example/.config/memory/alder.md",
        "~/memory/alder.md",
        "../memory/alder.md",
        "memory/../../alder.md",
        "D:\\example\\alder.md",
        "D:/example/alder.md",
        "file:///var/example/alder.md",
        "memory//alder.md",
        "",
    ] {
        let good = file("trees/birch.md", b"# Birch\n\nwords\n");
        let as_item = delta_of(source, vec![good.clone(), file(id, words_of)], &[], true);
        let refusal = refused(vault.owner_answer(verbs::FOLDER_DELTA, &as_item, home()));
        assert_eq!(refusal.word, words::HOST_PATH, "{id:?}");
        assert!(
            id.is_empty() || !refusal.why.contains(id),
            "the refusal does not say the path back"
        );
        let as_gone = delta_of(source, vec![good], &[id], true);
        assert_eq!(
            refused(vault.owner_answer(verbs::FOLDER_DELTA, &as_gone, home())).word,
            words::HOST_PATH
        );
    }
    assert!(
        batches(&mut vault, Some(source)).is_empty(),
        "nothing of a refused delta lands"
    );

    // An id inside the folder lands, and only its fingerprint is kept: no row holds the path.
    let ran = delta(
        &mut vault,
        source,
        vec![file("deep/er/folder-name/alder-page.md", words_of)],
        &[],
    );
    assert_eq!(ran.counts.landed, 1);
    for part in [&b"folder-name"[..], b"alder-page", b"deep/er"] {
        let held = vault.tables_holding(part);
        assert!(
            held.is_empty(),
            "rows that hold a part of the file's path: {held:?}"
        );
    }
    vault.reopen();
}

const FACT: &[u8] = b"---\n\
name: Rack fans\n\
description: the fan curve\n\
type: fact\n\
---\n\
The rack fans run at forty percent below sixty degrees.\n\
\n\
Above that they ramp with the hottest card.\n";

#[test]
fn the_memory_mirrors_rules_name_kinds_tags_and_what_is_not_cut_and_a_page_that_leaves_stays_readable()
 {
    let mut vault = installed();
    let source = watched(&mut vault, preset(RoutePreset::MemoryMirror));
    let hub = b"---\ntype: hub\n---\n# Hardware\n\n- [Rack fans](rack-fans.md)\n";
    let fact = FolderItem {
        tags: vec!["hub:hardware".to_owned()],
        ..file("rack-fans.md", FACT)
    };
    let ran = delta(
        &mut vault,
        source,
        vec![
            file(
                "MEMORY.md",
                b"# Memory index\n\n- [Hardware](hardware.md)\n",
            ),
            file(
                "HOW-TO-deploy.md",
                b"Deploy with the release script, never by hand.\n",
            ),
            file("hardware.md", hub),
            file(
                "ruling-on-rules.md",
                b"---\ntype: owner ruling\n---\nSelf-made rules do not apply.\n",
            ),
            file(
                "odd-kind.md",
                b"---\ntype: something new\n---\nA page of a type the table does not name.\n",
            ),
            fact,
        ],
        &[],
    );
    assert_eq!(ran.counts, counts(6, 6, 0, 0, 0));
    let mut seen = std::collections::BTreeMap::new();
    for id in documents_of(&mut vault, ran.batch) {
        let page = document(&mut vault, id);
        seen.insert(page.title.clone(), (id, page));
    }
    let kind = |title: &str| seen[title].1.note_type.clone().unwrap();
    assert_eq!(kind("MEMORY"), "index", "MEMORY.md is the index");
    assert_eq!(kind("HOW-TO-deploy"), "rules", "a HOW-TO page is rules");
    assert_eq!(kind("hardware"), "hub");
    assert_eq!(kind("ruling-on-rules"), "owner-ruling");
    assert_eq!(
        kind("odd-kind"),
        "fact",
        "a type the table does not name is a fact"
    );
    assert_eq!(kind("Rack fans"), "fact");
    assert_eq!(
        seen["Rack fans"].1.tags,
        [
            "hub:hardware",
            "memory-mirror",
            "type:fact",
            "file:rack-fans"
        ],
        "the host's tag, then the mirror's three"
    );
    assert_eq!(
        seen["ruling-on-rules"].1.tags,
        ["memory-mirror", "type:owner-ruling", "file:ruling-on-rules"]
    );
    assert_eq!(
        seen["MEMORY"].1.tags,
        ["memory-mirror", "type:index", "file:memory"]
    );
    // The four kinds with extraction disabled are not cut: the page is found whole, by its words.
    for title in ["MEMORY", "HOW-TO-deploy", "hardware"] {
        assert!(
            chunks(&mut vault, seen[title].0).is_empty(),
            "{title} is not cut into chunks"
        );
    }
    let whole = search(&mut vault, "release script");
    assert_eq!(
        (whole.hits[0].document, whole.hits[0].chunk),
        (seen["HOW-TO-deploy"].0, None)
    );
    let fans = seen["Rack fans"].0;
    assert_eq!(chunks(&mut vault, fans).len(), 1);
    let by_tag = search_with(&mut vault, "rack fans", None, Some("hub:hardware"));
    assert_eq!(by_tag.hits.len(), 1);
    assert!(by_tag.hits[0].chunk.is_some() && by_tag.hits[0].document == fans);
    assert!(
        search_with(&mut vault, "rack fans", None, Some("hub:other"))
            .hits
            .is_empty()
    );

    // The page leaves the folder: the ledger says so, and the page stays readable and found (the mirror's own way).
    let gone = delta(&mut vault, source, Vec::new(), &["rack-fans.md"]);
    assert_eq!(gone.counts, counts(0, 0, 0, 0, 1));
    let [tombstone]: [ItemSeen; 1] = items(&mut vault, gone.batch).try_into().expect("one item");
    assert_eq!(
        (tombstone.state, tombstone.document),
        (ItemState::Retracted, Some(fans))
    );
    assert!(tombstone.retracted_at.is_some() && tombstone.gone_hash.is_some());
    assert!(document(&mut vault, fans).text.contains("forty percent"));
    assert_eq!(search(&mut vault, "rack fans forty").hits[0].document, fans);
    // It comes back unchanged: known, and its row is as before the retraction. Its undo would move nothing.
    let back = delta(
        &mut vault,
        source,
        vec![FolderItem {
            tags: vec!["hub:hardware".to_owned()],
            ..file("rack-fans.md", FACT)
        }],
        &[],
    );
    assert_eq!(back.counts, counts(1, 0, 1, 0, 0));
    let gone = delta(&mut vault, source, Vec::new(), &["rack-fans.md"]);
    assert_eq!(undo(&mut vault, gone.batch).archived, 0);
    assert!(document(&mut vault, fans).text.contains("forty percent"));
    // Gone, then back with other words: the kept page is superseded as a landed one is.
    delta(&mut vault, source, Vec::new(), &["rack-fans.md"]);
    let changed =
        b"---\nname: Rack fans\ntype: fact\n---\nThe rack fans run at fifty percent now.\n";
    let later = delta(&mut vault, source, vec![file("rack-fans.md", changed)], &[]);
    assert_eq!(later.counts, counts(1, 0, 0, 1, 0));
    assert!(search(&mut vault, "forty").hits.is_empty());
    assert_eq!(search(&mut vault, "fifty percent").hits.len(), 1);
    // A host tag that changes lands the page again, though its bytes are the same.
    let moved = FolderItem {
        tags: vec!["hub:cooling".to_owned()],
        ..file("rack-fans.md", changed)
    };
    assert_eq!(
        delta(&mut vault, source, vec![moved], &[]).counts,
        counts(1, 0, 0, 1, 0)
    );
    assert_eq!(
        search_with(&mut vault, "fifty percent", None, Some("hub:cooling"))
            .hits
            .len(),
        1
    );
}

#[test]
fn the_delta_ingests_rules_route_by_name_and_first_words_and_the_highest_draft_stands() {
    let mut vault = installed();
    let source = watched(&mut vault, preset(RoutePreset::DeltaIngest));
    let hits = |n: u32| {
        format!("# Benchmark hits\n\nDraft {n} of the hits on the benchmark anomaly.\n")
            .into_bytes()
    };
    let ran = delta(
        &mut vault,
        source,
        vec![
            file(
                "S042-proof-search-report-v1.md",
                b"# Proof search\n\nA compiler argument for the search.\n",
            ),
            file(
                "S051-harbour-survey.md",
                b"The harbour survey of the east quay.\n",
            ),
            file(
                "notes-on-the-store.txt",
                b"How the Oneiron vault journals a commit.\n",
            ),
            file(
                "crowd-work.md",
                b"A freelance posting for a data pipeline.\n",
            ),
            file(
                "B-20261201-RECORD.json",
                br#"{"company":"Harbour Works","stage":"seed"}"#,
            ),
            file("loose-thought.md", b"Nothing that any rule names.\n"),
            file("research-brief-benchmark-hits-DRAFT-001.md", &hits(1)),
            file("research-brief-benchmark-hits-DRAFT-003.md", &hits(3)),
        ],
        &[],
    );
    assert_eq!(
        ran.counts,
        counts(7, 7, 0, 0, 0),
        "the two drafts are one item, and the higher one is read"
    );
    let mut seen = std::collections::BTreeMap::new();
    for id in documents_of(&mut vault, ran.batch) {
        let page = document(&mut vault, id);
        seen.insert(page.title.clone(), page);
    }
    let of = |title: &str| {
        let page = &seen[title];
        (page.project.clone().unwrap(), page.tags.clone())
    };
    assert_eq!(
        of("[Delta] Proof search"),
        (
            "Research Lab".to_owned(),
            vec![
                "source:delta-ingest".to_owned(),
                "study:s042".to_owned(),
                "kind:study-report".to_owned()
            ]
        )
    );
    assert_eq!(
        of("[Delta] S051 harbour survey").0,
        "House Research",
        "a numbered study with no research topic word"
    );
    assert_eq!(of("[Delta] notes on the store").0, "Oneiron Engine");
    assert_eq!(of("[Delta] crowd work").0, "Jobs & Grants");
    assert_eq!(
        of("[Delta Record] B-20261201-RECORD"),
        (
            "House Research".to_owned(),
            vec![
                "source:delta-ingest".to_owned(),
                "kind:record-json".to_owned()
            ]
        )
    );
    assert!(
        seen["[Delta Record] B-20261201-RECORD"]
            .text
            .starts_with("# B-20261201-RECORD.json\n\n```json\n{\n")
    );
    assert_eq!(
        of("[Delta] loose thought"),
        (
            "House Research".to_owned(),
            vec!["source:delta-ingest".to_owned()]
        )
    );
    assert!(
        seen.values()
            .all(|page| page.note_type.as_deref() == Some("research"))
    );
    assert_eq!(
        of("[Delta] Benchmark hits"),
        (
            "Research Lab".to_owned(),
            vec![
                "source:delta-ingest".to_owned(),
                "kind:research-hits".to_owned()
            ]
        )
    );
    assert!(seen["[Delta] Benchmark hits"].text.contains("Draft 3"));
    assert_eq!(
        search_with(&mut vault, "benchmark", Some("Research Lab"), None)
            .hits
            .len(),
        1
    );
    assert!(
        search_with(&mut vault, "benchmark", Some("Jobs & Grants"), None)
            .hits
            .is_empty()
    );

    // A lower draft does not land; a higher one supersedes; a draft that is gone takes the page only when it stands.
    let lower = delta(
        &mut vault,
        source,
        vec![file("research-brief-benchmark-hits-DRAFT-002.md", &hits(2))],
        &[],
    );
    assert_eq!(lower.counts, counts(1, 0, 1, 0, 0));
    let higher = delta(
        &mut vault,
        source,
        vec![file("research-brief-benchmark-hits-DRAFT-004.md", &hits(4))],
        &[],
    );
    assert_eq!(higher.counts, counts(1, 0, 0, 1, 0));
    let old_gone = delta(
        &mut vault,
        source,
        Vec::new(),
        &["research-brief-benchmark-hits-DRAFT-003.md"],
    );
    assert_eq!(old_gone.counts, Counts::default());
    let found = search(&mut vault, "benchmark anomaly");
    assert_eq!(found.hits.len(), 1, "one page for the family");
    assert!(
        document(&mut vault, found.hits[0].document)
            .text
            .contains("Draft 4")
    );
    // The draft that stands goes and a lower one is still in the folder: that one takes its place.
    let fell = delta(
        &mut vault,
        source,
        vec![file("research-brief-benchmark-hits-DRAFT-002.md", &hits(2))],
        &["research-brief-benchmark-hits-DRAFT-004.md"],
    );
    assert_eq!(fell.counts, counts(1, 0, 0, 1, 0));
    let found = search(&mut vault, "benchmark anomaly");
    assert_eq!(found.hits.len(), 1);
    assert!(
        document(&mut vault, found.hits[0].document)
            .text
            .contains("Draft 2")
    );
    // The same in two deltas: the draft that stands is named gone alone (the page is kept, as this rule set
    // keeps), and a lower draft a later delta gives is the page again.
    let alone = delta(
        &mut vault,
        source,
        Vec::new(),
        &["research-brief-benchmark-hits-DRAFT-002.md"],
    );
    assert_eq!(alone.counts, counts(0, 0, 0, 0, 1));
    let back = delta(
        &mut vault,
        source,
        vec![file("research-brief-benchmark-hits-DRAFT-001.md", &hits(1))],
        &[],
    );
    assert_eq!(
        (
            back.counts.seen,
            back.counts.landed + back.counts.superseded
        ),
        (1, 1),
        "{:?}",
        back.counts
    );
    let found = search(&mut vault, "benchmark anomaly");
    assert_eq!(found.hits.len(), 1);
    assert!(
        document(&mut vault, found.hits[0].document)
            .text
            .contains("Draft 1")
    );

    // Nothing is cut at 480 000 bytes: a long page lands whole, as chunks of at most 8 KiB.
    let line = "The kernel of the operator is spanned by the constant modes of the lattice.\n\n";
    let long = format!("# Long study\n\n{}", line.repeat(7000));
    assert!(long.len() > 520_000);
    let landed = delta(
        &mut vault,
        source,
        vec![file("S077-long-study.md", long.as_bytes())],
        &[],
    );
    assert_eq!(landed.counts, counts(1, 1, 0, 0, 0));
    let id = only_document(&mut vault, landed.batch);
    assert_eq!(document(&mut vault, id).text.len(), long.len());
    let cut = chunks(&mut vault, id);
    assert!(cut.len() >= long.len() / 8192 && cut.iter().all(|chunk| chunk.text.len() <= 8192));
    assert_eq!(
        cut.iter().map(|chunk| chunk.text.len() + 2).sum::<usize>(),
        long.trim_end().len() + 2
    );
}

#[test]
fn a_lower_draft_stands_when_the_one_that_stood_is_among_several_gone_in_one_delta() {
    let mut vault = installed();
    let source = watched(&mut vault, preset(RoutePreset::DeltaIngest));
    let name = |n: u32| format!("research-brief-quay-hits-DRAFT-{n}.md");
    let hits = |n: u32| format!("# Quay hits\n\nDraft {n} of the hits on the quay.\n").into_bytes();
    let standing = |vault: &mut Vault| {
        let found = search(vault, "hits quay").hits;
        assert_eq!(found.len(), 1, "one page for the family");
        document(vault, found[0].document).text
    };
    for n in [8, 9, 10] {
        delta(&mut vault, source, vec![file(&name(n), &hits(n))], &[]);
    }
    // Named in the order of their names, as a host names them: 10 stands before 9.
    let fell = delta(
        &mut vault,
        source,
        vec![file(&name(8), &hits(8))],
        &[name(10).as_str(), name(9).as_str()],
    );
    assert_eq!(fell.counts, counts(1, 0, 0, 1, 0));
    assert!(standing(&mut vault).contains("Draft 8"));
    // A higher draft the vault never took goes with the one that stands.
    let blank = delta(&mut vault, source, vec![file(&name(11), b" \n")], &[]);
    assert_eq!(blank.left_out[0].why, LeftOutWhy::Empty);
    delta(
        &mut vault,
        source,
        vec![file(&name(7), &hits(7))],
        &[name(11).as_str(), name(8).as_str()],
    );
    assert!(standing(&mut vault).contains("Draft 7"));
}

#[test]
fn a_lower_draft_with_the_words_of_the_one_that_is_gone_stands_under_its_own_number() {
    let mut vault = installed();
    let source = watched(&mut vault, preset(RoutePreset::DeltaIngest));
    // The host sends the lower draft whole, or lists it as unchanged.
    for (family, listed) in [("quay", false), ("weir", true)] {
        let (three, four) = (
            format!("research-brief-{family}-hits-DRAFT-003.md"),
            format!("research-brief-{family}-hits-DRAFT-004.md"),
        );
        let words = format!("# Hits\n\nThe {family} was surveyed.\n").into_bytes();
        delta(&mut vault, source, vec![file(&three, &words)], &[]);
        delta(&mut vault, source, vec![file(&four, &words)], &[]);
        let mut lower = file(&three, &words);
        if listed {
            lower.bytes.clear();
        }
        let fell = delta(&mut vault, source, vec![lower], &[four.as_str()]);
        assert_eq!(fell.counts, counts(1, 0, 1, 0, 0), "{family}");

        let edited = format!("# Hits\n\nThe {family} was surveyed twice.\n").into_bytes();
        let edit = delta(&mut vault, source, vec![file(&three, &edited)], &[]);
        assert_eq!(edit.counts, counts(1, 0, 0, 1, 0), "{family}");
        let found = search(&mut vault, &format!("{family} twice"));
        assert!(
            document(&mut vault, found.hits[0].document)
                .text
                .contains(&format!("{family} was surveyed twice"))
        );
        let gone = delta(&mut vault, source, Vec::new(), &[three.as_str()]);
        assert_eq!(gone.counts, counts(0, 0, 0, 0, 1), "{family}");
    }
}

#[test]
fn a_page_that_comes_back_with_an_earlier_versions_words_has_every_chunk_of_that_version() {
    let mut vault = installed();
    let source = watched(&mut vault, None);
    let first = delta(&mut vault, source, vec![file("tides.md", TIDES)], &[]);
    let before = only_document(&mut vault, first.batch);
    let cut = chunks(&mut vault, before);
    delta(&mut vault, source, vec![file("tides.md", TIDES_LATER)], &[]);
    let gone = delta(&mut vault, source, Vec::new(), &["tides.md"]);
    assert_eq!(gone.counts.retracted, 1);
    assert!(search(&mut vault, "tide table").hits.is_empty());

    let back = delta(&mut vault, source, vec![file("tides.md", TIDES)], &[]);
    assert_eq!(only_document(&mut vault, back.batch), before);
    let found = |vault: &mut Vault, query: &str| {
        let hits = search(vault, query).hits;
        hits.first().and_then(|hit| hit.chunk)
    };
    assert_eq!(
        found(&mut vault, "tide table door"),
        Some(cut[0].chunk),
        "the chunk both versions hold"
    );
    assert_eq!(found(&mut vault, "quay"), Some(cut[1].chunk));
    assert_eq!(
        found(&mut vault, "hauled"),
        None,
        "the chunk of the later version alone stays away"
    );
}

#[test]
fn a_search_by_tag_finds_the_tag_a_page_writes_with_capitals_and_blanks() {
    let mut vault = installed();
    let source = folder(&mut vault, true);
    let ran = run(
        &mut vault,
        source,
        &zip_of(&[("notes/tides.md", TIDES)], &[]),
        None,
    );
    let page = only_document(&mut vault, ran.batch);
    for tag in ["Tide Tables", "tide-tables"] {
        let found = search_with(&mut vault, "quay", None, Some(tag));
        assert_eq!(found.hits.len(), 1, "{tag}");
        assert_eq!(found.hits[0].document, page);
    }
    assert!(
        search_with(&mut vault, "quay", None, Some("tide"))
            .hits
            .is_empty(),
        "a part of a tag is another tag"
    );
}

#[test]
fn a_sources_own_rules_and_the_vaults_route_a_page_and_a_member_of_another_place_finds_nothing() {
    let mut vault = installed();
    let rule = RouteRule {
        when: vec![RouteTest {
            field: RouteField::Name,
            is: RouteMatch::StartsWith,
            values: vec!["eng-".to_owned()],
            not: false,
        }],
        project: Some("Oneiron Engine".to_owned()),
        tags: vec!["team:engine".to_owned()],
    };
    let route = SourceRoute {
        rules: vec![rule],
        default_project: Some("House Research".to_owned()),
        retract_mode: Some(RetractMode::Keep),
        ..SourceRoute::default()
    };
    let args = Attach {
        adapter: Adapter::Routed {
            format: Format::TextFolder,
            route,
        },
        standing: true,
    };
    let source = vault
        .owner::<_, SourceStated>(verbs::SOURCE_ATTACH, &args, home())
        .source;
    let pages: [(&str, &[u8]); 3] = [
        (
            "eng-plan.md",
            b"# Plan\n\nThe journal is compacted at night.\n",
        ),
        (
            "other.md",
            b"---\nproject: Harbour log\n---\nThe ferry timetable changed.\n",
        ),
        ("third.md", b"The grant report is due in May.\n"),
    ];
    let first = run(&mut vault, source, &zip_of(&pages, &[]), None);
    assert_eq!(first.counts, counts(3, 3, 0, 0, 0));
    let by_project =
        |vault: &mut Vault, query: &str| search(vault, query).hits[0].project.clone().unwrap();
    assert_eq!(
        by_project(&mut vault, "journal compacted"),
        "Oneiron Engine"
    );
    assert_eq!(
        search_with(&mut vault, "journal", None, Some("team:engine"))
            .hits
            .len(),
        1
    );
    assert_eq!(
        by_project(&mut vault, "ferry timetable"),
        "Harbour log",
        "a page's own project stands before the default"
    );
    assert_eq!(by_project(&mut vault, "grant report"), "House Research");

    // The vault's own rules come after the source's: a page they route anew lands again, the others are known.
    let vaults = Value::Map(
        [
            ("field", "text"),
            ("contains", "grant"),
            ("project", "Jobs & Grants"),
        ]
        .into_iter()
        .map(|(name, value)| (name.to_owned(), Value::Text(value.to_owned())))
        .collect(),
    );
    vault.put_setting(keys::ROUTE_RULES, Value::List(vec![vaults]));
    let second = run(&mut vault, source, &zip_of(&pages, &[]), None);
    assert_eq!(second.counts, counts(3, 0, 2, 1, 0));
    assert_eq!(by_project(&mut vault, "grant report"), "Jobs & Grants");
    // The source keeps the pages its folder no longer gives.
    let fewer = run(&mut vault, source, &zip_of(&pages[..2], &[]), None);
    assert_eq!(fewer.counts, counts(2, 0, 2, 0, 1));
    assert_eq!(by_project(&mut vault, "grant report"), "Jobs & Grants");

    // A search is cut to its place: from another desk nothing of the study's corpus is found.
    let theirs = desk(b"another member's desk");
    let neighbour = vault.let_in("a member of another place", Some(theirs)).key;
    let asked = SearchAsked {
        query: "journal compacted".to_owned(),
        project: None,
        tag: None,
        limit: 5,
    };
    let (bytes, _) = done(
        vault.call_as(&neighbour, verbs::SEARCH, &asked, theirs),
        &verbs::SEARCH,
    );
    assert!(decode::<SearchHits>(&bytes).hits.is_empty());
    assert_eq!(
        refused(vault.call_as(&neighbour, verbs::SEARCH, &asked, home())).word,
        core_grant::words::MISSING_POWER
    );
    let empty = SearchAsked {
        query: "  ".to_owned(),
        ..asked
    };
    assert_eq!(
        refused(vault.owner_answer(verbs::SEARCH, &empty, home())).word,
        words::INPUT_UNREADABLE
    );
}

/// What `import.plan` says of an upload. A run spends its upload, so the same bytes are handed in again.
fn planned(vault: &mut Vault, source: Id, bytes: &[u8]) -> Counts {
    let args = request(source, Some(upload(vault, bytes)), None);
    vault.owner::<_, Planned>(verbs::PLAN, &args, home()).counts
}

const LEDGER_PAGES: [(&str, &[u8]); 3] = [
    (
        "eng-plan.md",
        b"# Plan\n\nThe journal is compacted at night.\n",
    ),
    (
        "ferry.md",
        b"---\ntype: fact\n---\nThe ferry timetable changed.\n",
    ),
    ("grants.md", b"The grant report is due in May.\n"),
];

/// The vault's own rules: a page whose text holds `grant` goes to `project`.
fn grants_go_to(vault: &mut Vault, project: &str) {
    let rule = [
        ("field", "text"),
        ("contains", "grant"),
        ("project", project),
    ]
    .into_iter()
    .map(|(name, value)| (name.to_owned(), Value::Text(value.to_owned())))
    .collect();
    vault.put_setting(keys::ROUTE_RULES, Value::List(vec![Value::Map(rule)]));
}

#[test]
fn a_plan_of_a_routed_source_knows_the_pages_that_stand_and_names_the_one_that_changed() {
    let own = SourceRoute {
        rules: vec![RouteRule {
            when: vec![RouteTest {
                field: RouteField::Name,
                is: RouteMatch::StartsWith,
                values: vec!["eng-".to_owned()],
                not: false,
            }],
            project: Some("Oneiron Engine".to_owned()),
            tags: vec!["team:engine".to_owned()],
        }],
        ..SourceRoute::default()
    };
    for route in [preset(RoutePreset::MemoryMirror).unwrap(), own] {
        let mut vault = installed();
        let adapter = Adapter::Routed {
            format: Format::TextFolder,
            route,
        };
        let source = attach(&mut vault, adapter, true);
        let archive = zip_of(&LEDGER_PAGES, &[]);
        let first = run(&mut vault, source, &archive, None);
        assert_eq!(first.counts, counts(3, 3, 0, 0, 0));
        let known = counts(3, 0, 3, 0, 0);
        assert_eq!(planned(&mut vault, source, &archive), known);
        assert_eq!(run(&mut vault, source, &archive, None).counts, known);

        let mut pages = LEDGER_PAGES;
        pages[0].1 = b"# Plan\n\nThe journal is compacted at noon.\n";
        let changed = zip_of(&pages, &[]);
        assert_eq!(planned(&mut vault, source, &changed), counts(3, 0, 2, 1, 0));
    }
}

#[test]
fn a_plan_of_a_shipped_source_knows_the_pages_the_vaults_rules_routed() {
    let mut vault = installed();
    grants_go_to(&mut vault, "Jobs & Grants");
    let source = folder(&mut vault, true);
    let archive = zip_of(&LEDGER_PAGES, &[]);
    let first = run(&mut vault, source, &archive, None);
    assert_eq!(first.counts, counts(3, 3, 0, 0, 0));
    assert_eq!(planned(&mut vault, source, &archive), counts(3, 0, 3, 0, 0));
}

#[test]
fn a_plan_after_a_change_of_the_vaults_rules_names_the_pages_a_run_then_supersedes() {
    let mut vault = installed();
    grants_go_to(&mut vault, "Jobs & Grants");
    let source = folder(&mut vault, true);
    let archive = zip_of(&LEDGER_PAGES, &[]);
    run(&mut vault, source, &archive, None);

    grants_go_to(&mut vault, "Harbour Works");
    let plan = planned(&mut vault, source, &archive);
    assert_eq!(plan, counts(3, 0, 2, 1, 0), "the one page they route anew");
    assert_eq!(run(&mut vault, source, &archive, None).counts, plan);
}

#[test]
fn a_projects_repository_is_bound_by_name_at_the_projects_place_and_no_path_of_a_machine_is_ever_kept()
 {
    let mut vault = installed();
    let place = vault.start_project("Oneiron", home().world);
    let Axis::One(project) = place.project else {
        panic!("a project's place")
    };
    assert_eq!(
        (place.facet, place.relationship),
        (Axis::Whole, Axis::Whole)
    );
    let bind = |name: &str, read_only: bool| RepoBind {
        project,
        repo_name: name.to_owned(),
        read_only,
    };
    let bound: RepoBind = vault.owner(verbs::REPO_BIND, &bind("oneiron.git", false), place);
    assert_eq!(bound, bind("oneiron", false), "the name without its `.git`");
    let listed: RepoListed = vault.owner(verbs::REPO_LIST, &RepoListAsked {}, place);
    assert_eq!(listed.bindings, [bind("oneiron", false)]);
    let from_the_world: RepoListed = vault.owner(verbs::REPO_LIST, &RepoListAsked {}, home());
    assert_eq!(
        from_the_world.bindings,
        [bind("oneiron", false)],
        "the wider place holds the project's"
    );

    // The same binding again writes nothing; another flag is the binding put again.
    let stored = |vault: &mut Vault| {
        let rows = vault.rows_and_reopen();
        let bindings: Vec<_> = rows
            .into_iter()
            .filter(|(_, row)| row.kind == kinds::REPO_BINDING)
            .collect();
        (bindings.len(), bindings[0].1.version())
    };
    let before = stored(&mut vault);
    let _: RepoBind = vault.owner(verbs::REPO_BIND, &bind("oneiron", false), place);
    assert_eq!(stored(&mut vault), before);
    let _: RepoBind = vault.owner(verbs::REPO_BIND, &bind("oneiron", true), place);
    let after = stored(&mut vault);
    assert_eq!(after.0, 1);
    assert_ne!(after.1, before.1);

    // A path of a machine is no name: refused, never said back, and no row holds a part of it.
    for name in [
        "/var/example/work-tree/oneiron",
        "work-tree/oneiron",
        "..\\oneiron",
        "../oneiron",
        "oneiron..git",
        "~oneiron",
        ".git",
        "",
        "one iron",
    ] {
        let refusal = refused(vault.owner_answer(verbs::REPO_BIND, &bind(name, false), place));
        assert_eq!(refusal.word, words::REPO_NAME_REFUSED, "{name:?}");
        assert!(
            name.len() < 4 || !refusal.why.contains(name),
            "the refusal does not say the name back"
        );
    }
    assert!(
        vault.tables_holding(b"work-tree").is_empty()
            && vault.tables_holding(b"/var/example/").is_empty()
    );
    vault.reopen();
    // The binding stands at the project's own place alone: not at the world, and at no room of the project.
    let room = Place {
        relationship: Axis::One(Id::of(crate::fixtures::TEST, &[b"a room"])),
        ..place
    };
    for elsewhere in [home(), room, desk(b"a desk")] {
        let refusal =
            refused(vault.owner_answer(verbs::REPO_BIND, &bind("oneiron", false), elsewhere));
        assert_eq!(refusal.word, words::NOT_THE_PROJECTS_PLACE);
    }
    let other = Id::of(crate::fixtures::TEST, &[b"another project"]);
    let not_this = RepoBind {
        project: other,
        ..bind("oneiron", false)
    };
    assert_eq!(
        refused(vault.owner_answer(verbs::REPO_BIND, &not_this, place)).word,
        words::NOT_THE_PROJECTS_PLACE
    );
}

#[test]
fn a_delta_source_is_its_importers_and_a_standing_source_of_turns_is_not_cut_into_chunks() {
    let mut vault = installed();
    let source = watched(&mut vault, None);
    let member = vault.let_in("a member of the study", Some(home())).key;
    let page = delta_of(
        source,
        vec![file("a.md", b"# A\n\nwords of a page\n")],
        &[],
        true,
    );
    let answer = vault.call_as(&member, verbs::FOLDER_DELTA, &page, home());
    assert_eq!(
        refused(answer).word,
        core_grant::words::MISSING_POWER,
        "a member holds no delta"
    );

    let spoken = attach(&mut vault, Adapter::Shipped(Format::Transcript), false);
    let ran = run(
        &mut vault,
        spoken,
        b"[1000] Chair: The weir gate sticks.\n[4000] Keeper: I will oil it on Monday.\n",
        Some("weir-meeting"),
    );
    let meeting = only_document(&mut vault, ran.batch);
    assert!(
        chunks(&mut vault, meeting).is_empty(),
        "a history is found by its turns"
    );
    let found = search(&mut vault, "weir gate sticks");
    assert_eq!(
        (found.hits[0].document, found.hits[0].chunk),
        (meeting, None)
    );
}
