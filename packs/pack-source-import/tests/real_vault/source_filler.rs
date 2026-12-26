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
use pack_source_import::forms::{names as form, Adapter, Counts, Described, ItemContent, ItemListed, ItemRead, ListAsked, Listed, Ran, Read, ReadAnswer, ReadAsked, Run, SourceTurn};
use pack_source_import::{port, verbs};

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
            // A second listing of the same id, with its own hash, on a later page.
            let items = all
                .iter()
                .skip(from)
                .take(PAGE)
                .map(|(id, text)| ItemListed {
                    id: id.strip_suffix("~duplicate").unwrap_or(id).to_owned(),
                    hash: file_hash(text.as_bytes()),
                })
                .collect();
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

#[test]
fn duplicate_item_id_with_earlier_change_and_later_unchanged_keeps_earlier_change() {
    use pack_source_import::forms::{LeftOutWhy, Planned};
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    put(&mut vault, "tide-log", Some("Low water"));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let run = Run { source, upload: None, file_stem: None, lose_unlanded: false };
    let first: Ran = vault.owner(verbs::RUN, &run, home());
    assert_eq!(first.counts.landed, 1);

    put(&mut vault, "tide-log", Some("High water"));
    put(&mut vault, "tide-log~duplicate", Some("Low water"));
    let plan: Planned = vault.owner(verbs::PLAN, &run, home());
    let ran: Ran = vault.owner(verbs::RUN, &run, home());
    assert_eq!(
        ran.counts,
        Counts { seen: 1, superseded: 1, left_out: 1, ..Counts::default() }
    );
    let [later] = ran.left_out.as_slice() else {
        panic!("only the duplicate should be left out");
    };
    assert_eq!((later.ordinal, later.why), (1, LeftOutWhy::Twice));
    assert_eq!(plan.counts, ran.counts);
    assert_eq!(plan.left_out, ran.left_out);
    let id = documents_of(&mut vault, ran.batch)[0];
    assert_eq!(document(&mut vault, id).text, "High water");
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

/// `import.run` opened to a person lets them run another's source, not start the pack's own rescan over it: called by
/// hand the job is refused that source, and on its schedule it runs it.
#[test]
fn an_opening_of_run_does_not_carry_the_rescan_and_the_job_itself_needs_none() {
    use core_pack_api::act_power_name;
    use core_pack_api::decls::grant::{Holder, Reach, powers};
    use pack_source_import::forms::{Planned, Rescanned};
    use pack_source_import::{JOB_RESCAN, RESCAN_EVERY_MS};
    let (declaration, body) = drive();
    let mut vault = installed_with(declaration, body);
    vault.never_ask_for_reversible_work();
    put(&mut vault, "tide-log", Some("Tide log for the morning watch."));
    let source = attach(&mut vault, Adapter::Filler(PACK), true);
    let person = vault.let_in("Ada", None);
    let powers = [verbs::RUN, verbs::PLAN, verbs::READ, JOB_RESCAN, DESCRIBE, LIST, READ, powers::READ];
    vault.give(Holder::person(person.person), None, &powers, Reach::Vault);
    let run = Run { source, upload: None, file_stem: None, lose_unlanded: false };
    // what a filler shows needs no opening to be planned
    let planned: Planned = vault.done_by(Some(person.key), verbs::PLAN, &run, home());
    assert_eq!((planned.counts.landed, planned.complete), (1, true));
    let core_gate::CallAnswer::Held { held, .. } = vault.call_as(&person.key, verbs::RUN, &run, home()) else {
        panic!("running another importer's source without import.power.run must hold for power");
    };
    let snap = vault.host().gate().store.snapshot();
    let (hrow, _) = core_gate::call::read_held(&snap, &held).unwrap();
    vault.deny_power_ask(hrow.ask);
    vault.give(
        Holder::person(person.person),
        None,
        &[act_power_name(verbs::RUN.as_str()).unwrap()],
        Reach::Vault,
    );
    let by_hand: Rescanned = vault.done_by(Some(person.key), JOB_RESCAN, &(), home());
    assert_eq!(by_hand, Rescanned { sources: 1, ran: 0, waiting: 0, refused: 1 });
    let ReadAnswer::Batches(ran) = read(&mut vault, Read::Batches { source: Some(source) }) else { panic!("batches") };
    assert_eq!(ran, []);
    vault.machine.later(RESCAN_EVERY_MS + 1);
    vault.ticks(8);
    let ReadAnswer::Batches(ran) = read(&mut vault, Read::Batches { source: Some(source) }) else { panic!("batches") };
    assert_eq!(ran.len(), 1);
}
