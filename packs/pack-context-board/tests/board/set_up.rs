//! The set-up of the board's tests: a vault with the board, the notes pack (rows to show) and a stand-in pack
//! that fills the port `board.section` with the notes its own view gives.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_gate::core_body::part_a::memory::{
    EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PutEntityInput,
};
use core_pack_api::rows::memory::{
    EntityId, Filter, KIND_ARCHIVE_MARK, KIND_LINEAGE, RecordBody, RecordId, Source, TABLE_ENTITY,
    TABLE_RECORD, record_key,
};
use core_pack_api::rows::scope::{Place, Window, level};
use core_pack_api::decls::checkin::classes;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use pack_context_board::forms::{BuildArgs, Cell, CellValue, Count, FoldArgs, Folded, Frame, Part, SectionAnswer, SectionRequest, TypedRow, names as form};
use pack_context_board::forms::{PinArgs, Pinned};
use pack_context_board::port;
use proofs_test_client::forms::{PutArgs, PutOutput};
use core_gate::types::CallAnswer;
use proofs_host::{Build, Vault};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("board.real_vault_test");

/// A world of the vault for content.
pub fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A second world, which a member of the first is not let into.
pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A third world.
pub fn third_world() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a third world"]))
}

/// The stand-in filler's pack name, and so the key of its section; and a second stand-in, which refuses.
pub const SHELF: Name = Name::new("shelf");
pub const LEDGE: Name = Name::new("ledge");
/// The verb a line of the stand-in's section offers.
pub const SHELF_OPEN: Name = Name::new("shelf.open");

fn under(pack: &Name, last: &str) -> Name {
    Name::parse(&format!("{pack}.{last}")).expect("a name under the pack's own")
}

/// How a stand-in filler answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fills {
    /// The notes its view gives at the call's place, each with its text, as the port's rules ask.
    Notes,
    /// The same rows, each offering a verb of ANOTHER pack: the board leaves the section out.
    VerbOfAnotherPack,
    /// The notes, each with one text cell 20,000 bytes longer than the row ceiling's half: the cell is cut to a preview.
    OneLongText,
    /// The notes, each with two such cells: the row is over the ceiling, and the section shows its counts.
    TwoLongTexts,
    /// The first of the notes so many times over, each time a row and a row that needs attention.
    OneNoteTimes(usize),
    /// It refuses.
    Refuses,
}

pub struct Shelf(Declaration, Fills);

/// A stand-in pack that fills `board.section` as a filler's builder is told to: one read verb for the one
/// operation, the port in `ports_filled`, the entry's power and the core's read power asked for the pack itself.
pub fn shelf(pack: Name, fills: Fills) -> (Declaration, Shelf) {
    let (entry, open, form) = (under(&pack, "board_section"), under(&pack, "open"), under(&pack, "form.open"));
    let mut d = Declaration::new(pack.clone(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(entry.clone(), form::SECTION_REQUEST, form::SECTION_ANSWER).filling(port::SECTION, port::FILL), VerbDecl::read(open, form.clone(), form)];
    d.ports_filled = vec![port::SECTION];
    d.grant_asked.powers = [entry, powers::READ].into_iter().collect();
    d.words.error_words = vec![under(&pack, "refuses")];
    (d.clone(), Shelf(d, fills))
}

impl CompiledBody for Shelf {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let refuses = || Refusal::new(under(&self.0.name, "refuses"), "the stand-in filler refuses");
        if self.1 == Fills::Refuses {
            return Err(refuses());
        }
        let request: SectionRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| refuses())?.args).map_err(|_| refuses())?;
        // On the state part: the notes at the call's place. On the query part: those of them that hold the last
        // word of the new message (a stand-in for a section that is read for the message).
        let filter = Filter { kinds: vec![proofs_test_client::kinds::NOTE], inside: Some(cx.place), written: Window::ALWAYS };
        let text_of = |row: &core_pack_api::rows::store::Row| row.read::<RecordBody>().map(|body| body.text).unwrap_or_default();
        let asked_word = request.message.as_deref().and_then(|message| message.split_whitespace().last()).unwrap_or_default().trim_end_matches('?').to_string();
        let mut seen = core.memory().read_rows(view, &TABLE_RECORD, &filter, 0);
        seen.retain(|seen| request.part == Part::State || (!asked_word.is_empty() && text_of(&seen.row).contains(&asked_word)));
        let mut attention = Vec::new();
        if let Fills::OneNoteTimes(times) = self.1 {
            seen = seen.iter().take(1).cycle().take(times).cloned().collect();
            attention = seen.iter().map(|seen| seen.key.clone()).collect();
        }
        let verb = if self.1 == Fills::VerbOfAnotherPack { Name::new("notes.note.archive") } else { under(&self.0.name, "open") };
        let long = |row: &core_pack_api::rows::store::Row| CellValue::Text(format!("{} {}", text_of(row), "x".repeat(20_000)));
        let cells = |row: &core_pack_api::rows::store::Row| match self.1 {
            Fills::OneLongText => vec![Cell { label: "text".into(), value: long(row) }],
            Fills::TwoLongTexts => vec![Cell { label: "text".into(), value: long(row) }, Cell { label: "more".into(), value: long(row) }],
            _ => vec![Cell { label: "text".into(), value: CellValue::Text(text_of(row)) }],
        };
        let rows: Vec<TypedRow> = seen.iter().take(request.rows_max as usize).map(|seen| TypedRow { key: seen.key.clone(), cells: cells(&seen.row), verbs: vec![verb.clone()], pinned: false }).collect();
        let answer = SectionAnswer {
            rows,
            total: seen.len() as u64,
            counts: vec![Count {
                label: "open".into(),
                count: seen.len() as u64,
                rows: attention,
            }],
        };
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The stand-in pack that folds: its name, its one verb (also its job), and the table of what each firing was
/// answered.
pub const FOLDER: Name = Name::new("folder");
pub const FOLDER_FOLD: Name = Name::new("folder.fold_turns");
pub const FOLDER_ANSWERS: Name = Name::new("folder.answer");

/// What `board.frame.fold` answered one firing of the stand-in's job.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
pub enum FoldAnswer {
    Done(Folded),
    Refused(String),
}

pub struct Folder(Declaration);

/// A stand-in for the pack that folds the log, as `board.frame.fold` meets it in a vault: a pack whose OWN job,
/// fired at a tick under the pack's own Grant, calls the fold for every note its view gives as a turn. It asks at
/// install for its job's power, the fold's power and the core's read power.
pub fn folder() -> (Declaration, Folder) {
    let mut d = Declaration::new(FOLDER, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(FOLDER_ANSWERS, FOLDER_ANSWERS, Shape::Table)];
    d.effects = vec![EffectDecl { name: under(&FOLDER, "answer_rows"), guarded: false }];
    d.verbs = vec![VerbDecl::write(FOLDER_FOLD, under(&FOLDER, "form.none"), under(&FOLDER, "form.answer"), classes::REVERSIBLE_WORK, Undo::Unstated, &[under(&FOLDER, "answer_rows")])];
    d.jobs = vec![JobDecl::new(FOLDER_FOLD, When::Every { period_ms: 60_000 }).on_the_home_machine().may_be_taken_again()];
    d.grant_asked.powers = [FOLDER_FOLD, pack_context_board::verbs::FRAME_FOLD, powers::READ].into_iter().collect();
    (d.clone(), Folder(d))
}

impl CompiledBody for Folder {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let filter = Filter { kinds: vec![proofs_test_client::kinds::NOTE], inside: None, written: Window::ALWAYS };
        let turns: Vec<RowKey> = core.memory().read_rows(view, &TABLE_RECORD, &filter, 0).into_iter().map(|seen| seen.key).collect();
        let args = postcard::to_allocvec(&FoldArgs { reader: None, run: run(), turns }).expect("plain data");
        let answer = match core.call_verb(&pack_context_board::verbs::FRAME_FOLD, &ActInput { args, ..ActInput::default() }.encode()) {
            InnerCall::Done(output) => FoldAnswer::Done(postcard::from_bytes(&output).expect("the fold's output")),
            InnerCall::Refused(refusal) => FoldAnswer::Refused(refusal.word.as_str().to_string()),
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => FoldAnswer::Refused("done, and its answer is not at hand".into()),
        };
        let batch = Batch::new().put(Draft::of(RowKey::new(FOLDER_ANSWERS, cx.at.0.to_be_bytes().to_vec()), FOLDER_ANSWERS, cx.place, &answer));
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the board, the notes pack and these stand-in fillers: each installed with the core's verb
/// and one tick, nothing by hand.
pub fn vault(fillers: &[(Name, Fills)]) -> Vault {
    vault_of(fillers, false)
}

/// The same vault with the stand-in pack that folds, installed last in the same way.
pub fn vault_with_a_folding_pack(fillers: &[(Name, Fills)]) -> Vault {
    vault_of(fillers, true)
}

fn vault_of(fillers: &[(Name, Fills)], folds: bool) -> Vault {
    let mut build = Build::default().with_pack(pack_context_board::declaration(), pack_context_board::body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body());
    let mut declarations = vec![pack_context_board::declaration(), proofs_test_client::declaration()];
    for (pack, fills) in fillers {
        let (declaration, body) = shelf(pack.clone(), *fills);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    if folds {
        let (declaration, body) = folder();
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

/// A stand-in pack that has pages, each an entity with a document of text, and no body: the Owner writes them with the
/// core's own verbs of Memory.
fn pages() -> Declaration {
    let text = Shape::Entity { document: Some(DocumentForm::Text) };
    let mut page = KindDecl::new(Name::new("pages.page"), TABLE_ENTITY, text);
    page.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    let mut d = Declaration::new(Name::new("pages"), Version::new(0, 1, 0));
    d.kinds = vec![page];
    d
}

/// The vault of [`vault`] with no filler, and with the stand-in pack that has pages.
pub fn vault_with_pages() -> Vault {
    let (board, notes) = (pack_context_board::declaration(), proofs_test_client::declaration());
    let build = Build::default()
        .with_pack(board.clone(), pack_context_board::body())
        .with_pack(notes.clone(), proofs_test_client::body())
        .with_declaration(pages());
    let mut vault = Vault::open(build);
    for declaration in [board, notes, pages()] {
        vault.install(&declaration);
    }
    vault
}

/// The Owner puts a page with no words yet at home, named by the act that puts it; its row.
pub fn page(vault: &mut Vault, label: &str) -> RowKey {
    let page = PutEntityInput {
        kind: Name::new("pages.page"),
        origin: Vec::new(),
        label: label.into(),
        fields: Default::default(),
        level: level::PRIVATE,
        written_from: Vec::new(),
    };
    vault.owner_at(PUT_ENTITY, &page, home())
}

/// The Owner writes `words` into a page after its first `offset` characters, from the rows `written_from`.
pub fn writes(
    vault: &mut Vault,
    page: &RowKey,
    offset: usize,
    words: &str,
    written_from: &[RowKey],
) {
    let edit = EditDocumentInput {
        entity: EntityId(Id::from_stored(&page.key).expect("an entity's key is its id")),
        offset,
        remove: 0,
        insert: words.into(),
        source: Source::UserStated,
        written_from: written_from.to_vec(),
    };
    let _: RowKey = vault.owner_at(EDIT_DOCUMENT, &edit, home());
}

/// The Owner pins `row` at `place`.
pub fn pin(vault: &mut Vault, row: &RowKey, reason: &str, place: Place) {
    let pin = PinArgs { row: row.clone(), reason: reason.into() };
    let _: Pinned = vault.owner(pack_context_board::verbs::PIN_PUT, &pin, place);
}

/// The Owner's call of a verb that may wait for his own confirm (a one-way verb): its output when it was done at
/// once, `None` when it was held and he confirmed it.
pub fn owner_confirming<T: Serialize, O: DeserializeOwned>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> Option<O> {
    match vault.owner_answer(verb.clone(), args, place) {
        CallAnswer::Done { output, .. } => Some(proofs_host::decode(&output)),
        CallAnswer::Held { .. } => {
            vault.confirm_the_one_open_ask();
            None
        }
        other => panic!("the Owner's call of {verb} is done or held for his confirm: {other:?}"),
    }
}

/// The Owner sets one of the board's keys at the vault, with the core's verb and his own confirm when it is asked.
pub fn owner_sets(vault: &mut Vault, key: Name, value: core_pack_api::decls::setting::Value) {
    match vault.set(None, key.clone(), value) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(vault.confirm_the_one_open_ask()),
        other => panic!("the Owner sets {key}: {other:?}"),
    }
}

/// The Owner switches the board off with the core's own verb: its body runs no more, its rows stay.
pub fn switch_the_board_off(vault: &mut Vault) {
    let off = vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_context_board::PACK, core_vault::log::log_place());
    proofs_host::done(off, &core_pack::verbs::SWITCH_OFF);
}

/// The Owner writes a note at `place`; the key of its record.
pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(proofs_test_client::verbs::PUT, &PutArgs { text: text.to_string() }, place);
    record_key(RecordId(put.note))
}

/// The tests' one run.
pub fn run() -> Id {
    Id::of(TEST, &[b"run"])
}

/// The arguments of a build for the step named `step` of the tests' one run.
pub fn step(step: &str, part: Part, filler: Option<Name>) -> BuildArgs {
    BuildArgs { run: run(), step: Id::of(TEST, &[b"step", step.as_bytes()]), turn: None, part, message: (part == Part::Query).then(|| "what about the seeds?".to_string()), budget_tokens: None, base: None, filler }
}

/// Every line of a frame, as text.
pub fn lines(frame: &Frame) -> Vec<String> {
    frame.sections.iter().flat_map(|section| section.lines.iter().map(|line| line.text.clone())).collect()
}

/// How many rows the Store holds in one table (a scan of every stored row after a close; the vault is opened again).
pub fn rows_in(vault: &mut Vault, table: &Name) -> usize {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| &key.table == table).count();
    vault.reopen();
    rows
}

/// The tables, each with its kind, whose stored rows hold `value` in a body or a key; the vault is opened again.
pub fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}
