//! The set-up of the board's tests: a vault with the board, the notes pack (rows to show) and a stand-in pack
//! that fills the port `board.section` with the notes its own view gives.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::memory::{Filter, RecordBody, RecordId, TABLE_RECORD, record_key};
use core_pack_api::rows::scope::{Place, Window};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, VerbDecl, Version};
use pack_context_board::forms::{BuildArgs, Cell, CellValue, Count, Frame, Part, SectionAnswer, SectionRequest, TypedRow, names as form};
use pack_context_board::port;
use pack_notes::forms::{PutArgs, PutOutput};
use proofs_host::{Build, Vault};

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

/// The stand-in filler's pack name, and so the key of its section.
pub const SHELF: Name = Name::new("shelf");
const SHELF_ENTRY: Name = Name::new("shelf.board_section");
/// The verb a line of the stand-in's section offers.
pub const SHELF_OPEN: Name = Name::new("shelf.open");

/// How the stand-in filler answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fills {
    /// The notes its view gives at the call's place, each with its text, as the port's rules ask.
    Notes,
    /// The same rows, each offering a verb of ANOTHER pack: the board leaves the section out.
    VerbOfAnotherPack,
    /// It refuses.
    Refuses,
}

pub struct Shelf(Declaration, Fills);

pub fn shelf(fills: Fills) -> (Declaration, Shelf) {
    let mut d = Declaration::new(SHELF, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(SHELF_ENTRY, form::SECTION_REQUEST, form::SECTION_ANSWER).filling(port::SECTION, port::FILL), VerbDecl::read(SHELF_OPEN, form::FRAME_REF, form::FRAME)];
    d.ports_filled = vec![port::SECTION];
    d.grant_asked.powers = [SHELF_ENTRY, powers::READ].into_iter().collect();
    d.words.error_words = vec![Name::new("shelf.refuses")];
    (d.clone(), Shelf(d, fills))
}

impl CompiledBody for Shelf {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let refuses = || Refusal::new(Name::new("shelf.refuses"), "the stand-in filler refuses");
        if self.1 == Fills::Refuses {
            return Err(refuses());
        }
        let request: SectionRequest = postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| refuses())?.args).map_err(|_| refuses())?;
        // The notes ride the state part; on the query part the stand-in has nothing.
        let filter = Filter { kinds: vec![pack_notes::kinds::NOTE], inside: Some(cx.place), written: Window::ALWAYS };
        let seen = if request.part == Part::State { core.memory().read_rows(view, &TABLE_RECORD, &filter, 0) } else { Vec::new() };
        let verb = if self.1 == Fills::VerbOfAnotherPack { Name::new("notes.note.archive") } else { SHELF_OPEN };
        let rows: Vec<TypedRow> = seen.iter().take(request.rows_max as usize).map(|seen| TypedRow { key: seen.key.clone(), cells: vec![Cell { label: "text".into(), value: CellValue::Text(seen.row.read::<RecordBody>().map(|body| body.text).unwrap_or_default()) }], verbs: vec![verb.clone()], pinned: false }).collect();
        let answer = SectionAnswer { rows, total: seen.len() as u64, counts: vec![Count { label: "open".into(), count: seen.len() as u64, rows: Vec::new() }] };
        Ok(Answer { output: postcard::to_allocvec(&answer).expect("plain data"), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with the board, the notes pack and, when asked, the stand-in filler: each installed with the
/// core's verb and one tick, nothing by hand.
pub fn vault(filler: Option<Fills>) -> Vault {
    let mut build = Build::default().with_pack(pack_context_board::declaration(), pack_context_board::body()).with_pack(pack_notes::declaration(), pack_notes::body());
    let mut declarations = vec![pack_context_board::declaration(), pack_notes::declaration()];
    if let Some(fills) = filler {
        let (declaration, body) = shelf(fills);
        build = build.with_pack(declaration.clone(), body);
        declarations.push(declaration);
    }
    let mut vault = Vault::open(build);
    for declaration in &declarations {
        vault.install(declaration);
    }
    vault
}

/// The Owner writes a note at `place`; the key of its record.
pub fn note(vault: &mut Vault, text: &str, place: Place) -> RowKey {
    let put: PutOutput = vault.owner(pack_notes::verbs::PUT, &PutArgs { text: text.to_string() }, place);
    record_key(RecordId(put.note))
}

/// The arguments of a build for the step named `step` of the tests' one run.
pub fn step(step: &str, part: Part, filler: Option<Name>) -> BuildArgs {
    BuildArgs { run: Id::of(TEST, &[b"run"]), step: Id::of(TEST, &[b"step", step.as_bytes()]), turn: None, part, message: (part == Part::Query).then(|| "what about the seeds?".to_string()), budget_tokens: None, base: None, filler }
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
