//! The port `import.source` filled by a test pack: a stand-in of a connector pack (a drive), which keeps its files
//! in a table of its own and fills `describe`, `list` and `read`, each with a READ entry: the Gate keeps no answer
//! of a read, so no word of a file stays in a row of the Gate's after an erase of the document it became (a write's
//! answer is kept). A test sees which items a run read by the receipts the fills of `read` left.

use crate::fixtures::{attach, document, documents_of, home, installed_with, read};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use pack_source_import::forms::{names as form, Adapter, Attach, Counts, Described, ItemContent, ItemListed, ItemRead, ListAsked, Listed, Ran, Read, ReadAnswer, ReadAsked, Run, SourceTurn};
use pack_source_import::{port, verbs, words};
use proofs_host::refused;

const PACK: Name = Name::new("drive-stand-in");
const FILE: Name = Name::new("drive-stand-in.file");
const PUT: Name = Name::new("drive-stand-in.put");
const DESCRIBE: Name = Name::new("drive-stand-in.describe");
const LIST: Name = Name::new("drive-stand-in.list");
const READ: Name = Name::new("drive-stand-in.read");
const EFFECT: Name = Name::new("drive-stand-in.rows");
const UNREADABLE: Name = Name::new("drive-stand-in.unreadable");
/// Which folder of the drive an attached source of the import reads: a row keyed by the import's id of the source.
const FOLDER: Name = Name::new("drive-stand-in.folder");
const SELECT: Name = Name::new("drive-stand-in.select");
const UNREACHABLE: &str = "~unreachable";
const ONE_SHOT: &str = "~one-shot";
/// A drive that holds a file of this name says of itself that it names the readers of its items.
const NAMES_READERS: &str = "~names-its-readers";
/// A page of the list holds this many items, so that two files are two pages.
const PAGE: usize = 1;

struct Drive(Declaration);

fn drive() -> (Declaration, Drive) {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FILE, FILE, Shape::Table), KindDecl::new(FOLDER, FOLDER, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    let nothing = Name::new("drive-stand-in.form.nothing");
    d.verbs = vec![
        VerbDecl::write(PUT, nothing.clone(), nothing.clone(), classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]),
        VerbDecl::write(SELECT, nothing.clone(), nothing, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]),
        VerbDecl::read(DESCRIBE, form::DESCRIBE_ASKED, form::DESCRIBED).filling(port::SOURCE, port::DESCRIBE),
        VerbDecl::read(LIST, form::LIST_ASKED, form::LISTED).filling(port::SOURCE, port::LIST),
        VerbDecl::read(READ, form::READ_ASKED, form::ITEM_READ).filling(port::SOURCE, port::READ),
    ];
    d.ports_filled = vec![port::SOURCE];
    d.grant_asked.powers = [DESCRIBE, LIST, READ].into_iter().collect();
    d.words.error_words = vec![UNREADABLE];
    d.words.role_presets = vec![RolePreset { role: core_pack_api::decls::grant::roles::MEMBER, powers: vec![PUT, SELECT] }];
    (d.clone(), Drive(d))
}

impl CompiledBody for Drive {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, format!("the request of {name} does not read"));
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let files = || -> Vec<(String, String)> { view.scan(&FILE, b"").into_iter().filter_map(|(key, row)| Some((String::from_utf8(key).ok()?, row.read::<String>()?))).collect() };
        let answer = |output: Vec<u8>, batch: Batch| Ok(Answer { output, batch, ..Answer::default() });
        let encode = |value: &dyn erased::Encodes| value.bytes();
        if name == &PUT {
            // `(id, Some(text))` puts a file, `(id, None)` removes it.
            let (id, text): (String, Option<String>) = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let key = RowKey::new(FILE, id.into_bytes());
            return answer(Vec::new(), match text {
                Some(text) => Batch::new().put(Draft::of(key, FILE, cx.place, &text)),
                None => Batch::new().delete(key),
            });
        }
        if name == &SELECT {
            // `(source, folder)`: the attached source of the import reads the files under `folder/`.
            let (source, folder): (core_pack_api::base::fingerprint::Id, String) = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            return answer(Vec::new(), Batch::new().put(Draft::of(RowKey::by_id(FOLDER, source), FOLDER, cx.place, &folder)));
        }
        // The files an attached source reads: every file, or the files of the folder selected for that source.
        let files_of = |source: core_pack_api::base::fingerprint::Id| -> Vec<(String, String)> {
            let folder = view.get(&RowKey::by_id(FOLDER, source)).and_then(|row| row.read::<String>());
            files().into_iter().filter(|(id, _)| id != NAMES_READERS && folder.as_ref().is_none_or(|folder| id.starts_with(&format!("{folder}/")))).collect()
        };
        if name == &DESCRIBE {
            // A drive that holds a file named `~one-shot` says it cannot stay attached.
            let can_stay_attached = files().iter().all(|(id, _)| id != ONE_SHOT);
            return answer(encode(&Described { formats: vec!["a drive's text files".into()], names_its_readers: files().iter().any(|(id, _)| id == NAMES_READERS), can_stay_attached, terms: "the drive's terms allow an export of one's own files".into() }), Batch::new());
        }
        if name == &LIST {
            let asked: ListAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let from = asked.cursor.and_then(|cursor| postcard::from_bytes::<u32>(&cursor).ok()).unwrap_or(0) as usize;
            // A file named `~unreachable` stands for a part of the drive that could not be listed: it is not an
            // item, and while it is there the list says it is not complete.
            let (cut_off, all): (Vec<_>, Vec<_>) = files_of(asked.source).into_iter().partition(|(id, _)| id == UNREACHABLE);
            let items = all.iter().skip(from).take(PAGE).map(|(id, text)| ItemListed { id: id.clone(), hash: file_hash(text.as_bytes()) }).collect();
            let next = (from + PAGE < all.len()).then(|| postcard::to_allocvec(&((from + PAGE) as u32)).expect("plain data"));
            return answer(encode(&Listed { items, next, complete: cut_off.is_empty() }), Batch::new());
        }
        if name == &READ {
            let asked: ReadAsked = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let (_, text) = files_of(asked.source).into_iter().find(|(id, _)| id == &asked.id).ok_or_else(unreadable)?;
            // A file whose text starts with `TORN` is one the drive lists and cannot read: its own refusal.
            if text.starts_with("TORN") {
                return Err(Refusal::new(UNREADABLE, "the drive cannot read this file"));
            }
            // A file whose name starts with `shared-` is one the drive shares with a reader it names.
            let readers = if asked.id.starts_with("shared-") { vec!["a-reader-of-the-drive@example.com".to_owned()] } else { Vec::new() };
            // A file whose name starts with `misfiled-` is answered under another item's id.
            let id = if asked.id.starts_with("misfiled-") { "another-file.txt".to_owned() } else { asked.id.clone() };
            // A file whose name starts with `turns-` is handed as turns, one for each line `speaker: words`, ENCODED IN
            // THE PORT'S FIRST FORM (three fields a turn) by a mirror of it, as a filler built before models encodes
            // it. One whose name starts with `models-` is handed as turns with the model `stand-in-model-a` beside
            // each `assistant` turn.
            if asked.id.starts_with("turns-") {
                #[derive(serde::Serialize)]
                struct FirstTurn<'a> {
                    speaker: &'a str,
                    at_ms: Option<i64>,
                    text: &'a str,
                }
                #[derive(serde::Serialize)]
                enum FirstContent<'a> {
                    #[allow(dead_code)]
                    Document { text: String, original: Vec<u8> },
                    Turns(Vec<FirstTurn<'a>>),
                }
                let turns = text.lines().filter_map(|line| line.split_once(": ")).map(|(speaker, text)| FirstTurn { speaker, at_ms: None, text }).collect();
                return answer(encode(&(id, asked.id.clone(), FirstContent::Turns(turns), readers)), Batch::new());
            }
            let content = if asked.id.starts_with("models-") {
                let turns: Vec<SourceTurn> = text.lines().filter_map(|line| line.split_once(": ")).map(|(speaker, text)| SourceTurn { speaker: speaker.into(), at_ms: None, text: text.into() }).collect();
                let models = turns.iter().zip(0..).filter(|(turn, _)| turn.speaker == "assistant").map(|(_, n)| (n, "stand-in-model-a".to_owned())).collect();
                ItemContent::TurnsAndModels { turns, models }
            } else {
                ItemContent::Document { original: text.clone().into_bytes(), text }
            };
            let read = ItemRead { id, title: asked.id, content, readers };
            return answer(encode(&read), Batch::new());
        }
        Err(unreadable())
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// Postcard of a value behind one object-safe call, so that one closure encodes every answer.
mod erased {
    pub trait Encodes {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Encodes for T {
        fn bytes(&self) -> Vec<u8> {
            postcard::to_allocvec(self).expect("plain data")
        }
    }
}

fn put(vault: &mut proofs_host::Vault, id: &str, text: Option<&str>) {
    let _: () = vault.owner(PUT, &(id.to_owned(), text.map(str::to_owned)), home());
}

/// How many fills of `read` ran so far: each leaves one receipt of the entry's name in the Gate's own table.
fn reads(vault: &mut proofs_host::Vault) -> usize {
    let count = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str() == "gate.receipt" && proofs_host::holds(&row.body, READ.as_str().as_bytes())).count();
    vault.reopen();
    count
}

/// The port between packs: a source another pack fills is described at the attach, listed page by page and read
/// item by item; an item whose listed hash the import knows is not read again; a changed one supersedes and a
/// removed one is retracted after the complete list.
#[test]
fn a_source_another_pack_fills_is_described_listed_and_read_through_the_port_and_an_item_whose_listed_hash_is_known_is_not_read_again() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    put(&mut vault, "minutes.txt", Some("Minutes of the dunlin committee."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let run = |vault: &mut proofs_host::Vault| -> Ran { vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home()) };
    let first = run(&mut vault);
    assert_eq!(first.counts, Counts { seen: 2, landed: 2, ..Counts::default() }, "two pages of one item each are both listed");
    assert_eq!(reads(&mut vault), 2);
    let mut titles: Vec<String> = documents_of(&mut vault, first.batch).into_iter().map(|id| document(&mut vault, id).title).collect();
    titles.sort();
    assert_eq!(titles, ["ledger.txt", "minutes.txt"]);

    // Nothing changed: the list is asked again, no item is read.
    assert_eq!(run(&mut vault).counts, Counts { seen: 2, known: 2, ..Counts::default() });
    assert_eq!(reads(&mut vault), 2, "an item whose listed hash is known is not read again");

    // One changed, one removed: one read, one new version, one retraction. The dry run says so and reads no item.
    put(&mut vault, "ledger.txt", Some("The curlew ledger for April."));
    put(&mut vault, "minutes.txt", None);
    let planned: pack_source_import::forms::Planned = vault.owner(verbs::PLAN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(planned.counts, Counts { seen: 1, superseded: 1, retracted: 1, ..Counts::default() });
    assert_eq!(reads(&mut vault), 2, "a dry run lists and reads no item");
    let third = run(&mut vault);
    assert_eq!(third.counts, Counts { seen: 1, superseded: 1, retracted: 1, ..Counts::default() });
    assert_eq!(reads(&mut vault), 3);
    let ReadAnswer::Items(items) = read(&mut vault, Read::Items { batch: third.batch }) else { panic!("items") };
    let april = items.iter().filter_map(|item| item.document).map(|id| document(&mut vault, id)).find(|seen| seen.text.contains("April"));
    assert!(april.is_some(), "the new version is read back");

    // Missing retracts only after a COMPLETE read: while the drive cannot list a part of itself, a file its list
    // no longer names is not retracted; once the list is complete again, it is.
    put(&mut vault, "notes.txt", Some("Notes of the turnstone watch."));
    assert_eq!(run(&mut vault).counts.landed, 1);
    put(&mut vault, UNREACHABLE, Some("a shelf the drive cannot reach"));
    put(&mut vault, "notes.txt", None);
    let cut_off = run(&mut vault);
    assert!(!cut_off.complete, "the run says the read was not complete");
    assert_eq!(cut_off.counts, Counts { seen: 1, known: 1, ..Counts::default() }, "nothing is retracted on a read that is not complete");
    put(&mut vault, UNREACHABLE, None);
    assert_eq!(run(&mut vault).counts, Counts { seen: 1, known: 1, retracted: 1, ..Counts::default() }, "the complete read retracts it");

    // What a filler hands over meets the parsers' bounds, as the Setting in force gives them: the Owner sets the
    // bound of a document low, and a new file past it is left out with its reason.
    use core_pack_api::decls::setting::Value;
    let low = Value::Map([("note_bytes".to_owned(), Value::Int(16))].into_iter().collect());
    proofs_host::done(vault.set(None, pack_source_import::keys::PARSE_BOUNDS, low), &Name::new("setting.set"));
    put(&mut vault, "long.txt", Some("A file of many more than sixteen bytes."));
    let fourth = run(&mut vault);
    assert_eq!(fourth.counts, Counts { seen: 2, known: 1, left_out: 1, ..Counts::default() });
    assert_eq!(fourth.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [pack_source_import::forms::LeftOutWhy::PastBound]);

    // A source that says it cannot stay attached is not attached as standing; for one run it is.
    put(&mut vault, ONE_SHOT, Some("this drive is an export made once"));
    assert_eq!(refused(vault.owner_answer(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Filler(PACK), standing: true }, home())).word, words::CANNOT_STAY_ATTACHED);
    let _ = attach(&mut vault, Adapter::Filler(PACK), false);

    // A pack that does not fill the port is no adapter, said at the attach.
    let refusal = refused(vault.owner_answer(verbs::SOURCE_ATTACH, &Attach { adapter: Adapter::Filler(Name::new("no-such-pack")), standing: false }, home()));
    assert_eq!(refusal.word, words::NO_ADAPTER);
}

/// The job: a standing source another pack fills is followed with no call by hand. New lands, changed supersedes,
/// gone retracts; a detached source is passed over; nothing lands twice between two firings.
#[test]
fn the_rescan_job_follows_a_standing_source_another_pack_fills_with_no_call_by_hand_and_passes_over_a_detached_one() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    put(&mut vault, "minutes.txt", Some("Minutes of the dunlin committee."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let batches = |vault: &mut proofs_host::Vault| -> Vec<Counts> {
        let ReadAnswer::Batches(mut batches) = read(vault, Read::Batches { source: Some(source) }) else { panic!("batches") };
        batches.sort_by_key(|batch| batch.at);
        batches.into_iter().map(|batch| batch.counts).collect()
    };
    let period = pack_source_import::RESCAN_EVERY_MS + 1;
    // One firing leaves three receipts of the job's name; the act is the pack's own.
    let fired = |vault: &mut proofs_host::Vault| -> usize {
        let receipts = vault.tick_after(period).receipts;
        receipts.iter().filter(|receipt| receipt.verb == pack_source_import::JOB_RESCAN && receipt.actor.kind == core_pack_api::decls::grant::HolderKind::Pack).count()
    };
    assert_eq!(fired(&mut vault), 1, "the job fires at its cadence");
    assert!(vault.open_asks().is_empty(), "the job asks nobody");
    assert_eq!(batches(&mut vault), [Counts { seen: 2, landed: 2, ..Counts::default() }], "the job's run landed both files");
    assert_eq!(reads(&mut vault), 2, "the filler's entry ran inside the job's act, once for each file, with no ask");
    assert_eq!(crate::fixtures::stored_documents(&mut vault), ["ledger.txt", "minutes.txt"]);

    put(&mut vault, "ledger.txt", Some("The curlew ledger for April."));
    put(&mut vault, "minutes.txt", None);
    assert_eq!(fired(&mut vault), 1);
    assert_eq!(batches(&mut vault).last(), Some(&Counts { seen: 1, superseded: 1, retracted: 1, ..Counts::default() }));
    // A firing with nothing changed lands nothing.
    assert_eq!(fired(&mut vault), 1);
    assert_eq!(batches(&mut vault).last(), Some(&Counts { seen: 1, known: 1, ..Counts::default() }));
    assert_eq!(reads(&mut vault), 3, "three reads in all: two at first, the changed ledger once");
    assert_eq!(crate::fixtures::stored_documents(&mut vault).len(), 3, "two first versions and the April ledger: nothing twice");

    // The job's verb called by hand is no act of the pack's own: it reaches the sources of the call's place alone.
    let by_hand = |vault: &mut proofs_host::Vault, place| -> pack_source_import::forms::Rescanned { vault.owner(pack_source_import::JOB_RESCAN, &(), place) };
    assert_eq!(by_hand(&mut vault, crate::fixtures::elsewhere()).sources, 0, "from another place it finds no source");
    let here = by_hand(&mut vault, home());
    assert_eq!((here.sources, here.ran), (1, 1), "at the source's place it runs it");

    // Detached: the job passes over it.
    let _: pack_source_import::forms::SourceStated = vault.owner(verbs::SOURCE_DETACH, &pack_source_import::forms::SourceNamed { source }, home());
    let before = batches(&mut vault).len();
    assert_eq!(fired(&mut vault), 1);
    assert_eq!(batches(&mut vault).len(), before, "a detached source is not run");
}

/// What the source says of an item's readers decides who reads it. No place's readers can be made from a source's
/// own readers in this build, so an item whose source names its readers is left out with its reason: it is never
/// landed for everyone at the run's place.
#[test]
fn an_item_whose_source_names_its_readers_is_left_out_with_its_reason_and_is_never_landed_for_everyone_at_the_place() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    put(&mut vault, "shared-minutes.txt", Some("Minutes that two people of the drive may read."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 2, landed: 1, left_out: 1, ..Counts::default() });
    assert_eq!(ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [pack_source_import::forms::LeftOutWhy::ReadersNotKept]);
    assert_eq!(crate::fixtures::stored_documents(&mut vault), ["ledger.txt"], "the shared file is no document of the place");
    let held = vault.tables_holding(b"two people of the drive");
    vault.reopen();
    assert!(held.iter().all(|table| table.starts_with(FILE.as_str())), "no row but the drive's own file holds a word of it: {held:?}");
    // It stays left out on a later run: the reason is said each time, and nothing lands.
    let again: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(again.counts, Counts { seen: 2, known: 1, left_out: 1, ..Counts::default() });
}

/// A filler is not trusted on its silence. One that says at the attach that it names the readers of its items and
/// then hands an item with no reader would land that item for the whole place: such an item is left out with the
/// same reason as the item that came with readers, and nothing of the source lands for the place.
#[test]
fn an_item_with_no_readers_from_a_filler_that_says_it_names_its_readers_is_left_out_and_none_lands_for_the_place() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, NAMES_READERS, Some("this drive names the readers of its files"));
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    put(&mut vault, "shared-minutes.txt", Some("Minutes that two people of the drive may read."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 2, left_out: 2, ..Counts::default() });
    let why = pack_source_import::forms::LeftOutWhy::ReadersNotKept;
    assert_eq!(ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [why, why], "the item with a reader and the item the filler handed with none");
    assert!(crate::fixtures::stored_documents(&mut vault).is_empty(), "no file of the drive is a document of the place");
    for words in [b"curlew ledger".as_slice(), b"two people of the drive"] {
        let held = vault.tables_holding(words);
        vault.reopen();
        assert!(held.iter().all(|table| table.starts_with(FILE.as_str())), "no row but the drive's own file holds a word of it: {held:?}");
    }
}

/// A read is accepted only for the item that was asked for: a filler that answers under another id has not given
/// that item, so it is left out as unreadable and its neighbour lands.
#[test]
fn a_read_that_answers_under_another_items_id_is_left_out_as_unreadable_and_its_neighbour_lands() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    put(&mut vault, "misfiled-minutes.txt", Some("Minutes filed under another name."));
    let source = attach(&mut vault, Adapter::Filler(PACK), false);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 2, landed: 1, left_out: 1, ..Counts::default() });
    assert_eq!(ran.left_out.iter().map(|left| left.why).collect::<Vec<_>>(), [pack_source_import::forms::LeftOutWhy::Unreadable]);
    assert_eq!(crate::fixtures::stored_documents(&mut vault), ["ledger.txt"]);
}

/// Two sources of one filler at one place are two streams: each request of the port carries the import's id of
/// the attached source, so a filler that holds two folders hands each source its own folder's files, and neither
/// lands the other's.
#[test]
fn two_attached_sources_of_one_filler_are_told_apart_by_the_source_each_request_names_and_each_lands_its_own_files() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "north/ledger.txt", Some("The curlew ledger of the north shore."));
    put(&mut vault, "south/minutes.txt", Some("Minutes of the south shore committee."));
    let (north, south) = (attach(&mut vault, Adapter::Filler(PACK), true), attach(&mut vault, Adapter::Filler(PACK), true));
    let _: () = vault.owner(SELECT, &(north, "north".to_owned()), home());
    let _: () = vault.owner(SELECT, &(south, "south".to_owned()), home());
    let run = |vault: &mut proofs_host::Vault, source| -> Ran { vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home()) };
    let (of_north, of_south) = (run(&mut vault, north), run(&mut vault, south));
    assert_eq!((of_north.counts, of_south.counts), (Counts { seen: 1, landed: 1, ..Counts::default() }, Counts { seen: 1, landed: 1, ..Counts::default() }), "each source lands its own folder's one file");
    let title = |vault: &mut proofs_host::Vault, batch| documents_of(vault, batch).into_iter().map(|id| document(vault, id).title).collect::<Vec<_>>();
    assert_eq!((title(&mut vault, of_north.batch), title(&mut vault, of_south.batch)), (vec!["north/ledger.txt".to_owned()], vec!["south/minutes.txt".to_owned()]));
    assert_eq!(crate::fixtures::stored_documents(&mut vault).len(), 2, "no file landed under both sources");
}

/// An erase of a document a filler brought reaches every word of it: the filler's `read` is a READ entry, whose
/// answer the Gate does not keep. What still holds the words is the filler's own file, the source itself.
#[test]
fn an_erase_of_a_document_a_filler_brought_leaves_its_words_in_no_row_but_the_fillers_own_file() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "ledger.txt", Some("The curlew ledger for March."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    let ledger = documents_of(&mut vault, ran.batch)[0];
    let holding = |vault: &mut proofs_host::Vault| -> Vec<String> {
        let tables = vault.tables_holding(b"curlew ledger for March");
        vault.reopen();
        tables.into_iter().filter(|table| !table.starts_with(FILE.as_str())).collect()
    };
    assert!(holding(&mut vault).iter().any(|table| table.starts_with("memory.")), "the document's words are stored before the erase");
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, ledger), home());
    let left = holding(&mut vault);
    assert!(left.is_empty(), "rows that still hold a word of the erased document: {left:?}");
    // And the erased item does not land again from this source.
    let again: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(again.counts, Counts { seen: 1, known: 1, ..Counts::default() });
}

/// Sentence 2 through the job, for a source a pack fills: one file changed, one removed, one the filler can no
/// longer read. The firing leaves one new version, one retraction and the unreadable one alone (its earlier
/// document stands); a filler's refusal of ONE item does not refuse the run of its source.
#[test]
fn the_rescan_job_leaves_one_new_version_one_retraction_and_the_item_its_filler_can_no_longer_read_alone() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "heron.txt", Some("A heron stands in the reeds."));
    put(&mut vault, "otter.txt", Some("An otter crosses the weir."));
    put(&mut vault, "plover.txt", Some("A plover runs on the shingle."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let period = pack_source_import::RESCAN_EVERY_MS + 1;
    let last = |vault: &mut proofs_host::Vault| -> (pack_source_import::forms::BatchSeen, usize) {
        let ReadAnswer::Batches(mut batches) = read(vault, Read::Batches { source: Some(source) }) else { panic!("batches") };
        batches.sort_by_key(|batch| batch.at);
        (batches.last().cloned().expect("a batch"), batches.len())
    };
    vault.tick_after(period);
    let (first, _) = last(&mut vault);
    assert_eq!(first.counts, Counts { seen: 3, landed: 3, ..Counts::default() });
    put(&mut vault, "heron.txt", Some("The heron has flown to the estuary."));
    put(&mut vault, "plover.txt", None);
    put(&mut vault, "otter.txt", Some("TORN: the drive lists this file and cannot read it"));
    vault.tick_after(period);
    let (rescan, count) = last(&mut vault);
    assert_eq!(count, 2, "the firing's run of the source was not refused: it left its batch");
    assert_eq!(rescan.counts, Counts { seen: 2, superseded: 1, retracted: 1, left_out: 1, ..Counts::default() });
    let check = |vault: &mut proofs_host::Vault| {
        let ids: Vec<_> = [first.batch, rescan.batch].into_iter().flat_map(|batch| documents_of(vault, batch)).collect();
        let standing: Vec<String> = ids.into_iter().map(|id| document(vault, id).text).collect();
        assert!(standing.iter().any(|text| text.contains("flown to the estuary")), "the new version stands: {standing:?}");
        assert!(standing.iter().any(|text| text.contains("An otter crosses the weir.")), "the unreadable one is left alone: its earlier words stand: {standing:?}");
        assert!(!standing.iter().any(|text| text.contains("plover") || text.contains("stands in the reeds")), "the removed one and the old version are given to no read: {standing:?}");
        assert_eq!(crate::fixtures::stored_documents(vault).len(), 4, "four rows: nothing erased, nothing twice");
    };
    check(&mut vault);
    vault.close();
    vault.reopen();
    vault.tick_after(period);
    check(&mut vault);
    assert_eq!(last(&mut vault).0.counts, Counts { seen: 2, known: 1, left_out: 1, ..Counts::default() }, "the next firing lands nothing twice");
}

/// The port's turn form holds for a filler built before models were stated: turns it encodes in the first form (three
/// fields a turn) land as a document of turns, not refused as unreadable. A filler that states the models hands them
/// beside the turns, in the variant at the end, and they read back on the turns.
#[test]
fn a_filler_that_encodes_the_ports_first_turn_form_lands_its_turns_and_one_that_states_models_hands_them_beside() {
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "turns-harbour", Some("user: Write the harbour note\nassistant: Here is the harbour note."));
    put(&mut vault, "models-tide", Some("user: Now the tide table\nassistant: High water at six."));
    let source = attach(&mut vault, Adapter::Filler(PACK), false);
    let ran: Ran = vault.owner(verbs::RUN, &Run { source, upload: None, file_stem: None, lose_unlanded: false }, home());
    assert_eq!(ran.counts, Counts { seen: 2, landed: 2, ..Counts::default() }, "neither is refused or left out");
    let mut seen: Vec<(String, Vec<(String, String, Option<String>)>)> = documents_of(&mut vault, ran.batch)
        .into_iter()
        .map(|id| {
            let title = document(&mut vault, id).title;
            let ReadAnswer::Turns(turns) = read(&mut vault, Read::Turns { document: id }) else { panic!("turns") };
            (title, turns.turns.into_iter().map(|turn| (turn.speaker, turn.text, turn.model)).collect())
        })
        .collect();
    seen.sort();
    let turn = |speaker: &str, text: &str, model: Option<&str>| (speaker.to_owned(), text.to_owned(), model.map(str::to_owned));
    assert_eq!(seen, [
        ("models-tide".to_owned(), vec![turn("user", "Now the tide table", None), turn("assistant", "High water at six.", Some("stand-in-model-a"))]),
        ("turns-harbour".to_owned(), vec![turn("user", "Write the harbour note", None), turn("assistant", "Here is the harbour note.", None)]),
    ]);
}
