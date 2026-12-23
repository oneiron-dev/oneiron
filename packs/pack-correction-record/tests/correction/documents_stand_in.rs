//! A small test pack IN THE PLACE OF `document-editing`, which is not built yet. It writes the rows that only that
//! pack writes, in the form its brief gives (section 2): a fork is a record of Memory's (`documents.fork`) holding a
//! version's text, and `documents.read` reads it back as the caller may read it. A version of a document is one fork
//! here, number 1, and any other number is refused: reading an EARLIER version of one document is need G28 of the
//! core, which this stand-in does not pretend to meet. `DocumentAt` and `DocumentText` are shapes this pack chose
//! from that brief's one line, not `document-editing`'s published forms.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, NewRecord, RecordBody, RecordId, Source, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::store::{KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version, Words, read_input};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("documents");
pub const FORK: Name = Name::new("documents.fork");
pub const READ: Name = Name::new("documents.read");
const KIND: Name = Name::new("documents.fork");
const ROWS: Name = Name::new("documents.rows");
const NOT_SHOWN: Name = Name::new("documents.not_shown");

#[derive(Serialize, Deserialize)]
pub struct ForkArgs {
    pub text: String,
    /// The sensitivity level of the version (`core_pack_api::rows::scope::level`).
    pub level: u8,
}

/// The form `pack-correction-record` reads a version with (its `NAMES[document-editing]` places).
#[derive(Serialize, Deserialize)]
pub struct DocumentAt {
    pub row: RowKey,
    pub version: u64,
}

#[derive(Serialize, Deserialize)]
pub struct DocumentText {
    pub text: String,
}

fn kind() -> KindDecl {
    KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(KIND, TABLE_RECORD, Shape::Record) }
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 0, 1));
    d.body = BodyForm::Compiled;
    d.kinds = vec![kind()];
    d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
    d.verbs = vec![
        VerbDecl::write(FORK, Name::new("documents.form.fork_args"), Name::new("documents.form.forked"), REVERSIBLE_WORK, Undo::Unstated, &[ROWS]),
        // Its brief: "place from the input (the entity's place)".
        VerbDecl { place: PlaceFrom::Input, ..VerbDecl::read(READ, Name::new("documents.form.document_at"), Name::new("documents.form.document_text")) },
    ];
    d.grant_asked = core_pack_api::GrantAsked { powers: [core_pack_api::decls::grant::powers::READ].into_iter().collect() };
    d.words = Words { purposes: Vec::new(), receipt_words: Vec::new(), error_words: vec![NOT_SHOWN], role_presets: Vec::new() };
    d
}

/// The key of a fork's row, from the id `documents.fork` answers.
pub fn fork_key(id: Id) -> RowKey {
    record_key(RecordId(id))
}

pub struct DocumentsStandIn(Pin);

impl DocumentsStandIn {
    pub fn new() -> DocumentsStandIn {
        DocumentsStandIn(declaration().pin())
    }
}

impl CompiledBody for DocumentsStandIn {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        let decl = declaration();
        let verb = decl.verbs.iter().find(|v| &v.name == name).expect("a verb of the stand-in");
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &FORK {
            let fork: ForkArgs = postcard::from_bytes(&args).expect("fork args");
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            let new = NewRecord {
                place: cx.place,
                text: fork.text,
                fields: Default::default(),
                source: Source::UserStated,
                level: fork.level,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, &kind(), &writer, new)?;
            Ok(Answer { output: postcard::to_allocvec(&id).expect("an id"), batch, ..Answer::default() })
        } else {
            let at: DocumentAt = postcard::from_bytes(&args).expect("read args");
            // A fork here is one version, number 1: a version this stand-in does not hold is not shown.
            let row = memory.read_row(view, &at.row).filter(|row| row.kind == KIND && at.version == 1).ok_or_else(|| Refusal::new(NOT_SHOWN, "no such version is shown"))?;
            let record: RecordBody = postcard::from_bytes(&row.body).expect("a record of Memory's");
            Ok(Answer { output: postcard::to_allocvec(&DocumentText { text: record.text }).expect("text"), ..Answer::default() })
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
