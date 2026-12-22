//! The probe of NOTE-N9 (a row given to its writer and the vault's Owner, whose access was logged) and of its family (G82, TALK-N1, FED-N2, NOTE-N2, G95):
//! through the real Gate on a rooted vault, two members A and B at one place; A writes a diary page through the
//! pack `diary`, B reads it by every read path this crate reaches. Each test is named `todays_limit_...` and holds
//! what happens TODAY, one path each, so the mend turns each one (its assertion becomes "B is given nothing").
//!
//! Since the first build run of the row only named holders read, the page's kind declares `ReaderRule::Holders`:
//! Memory writes the page's holders row (it names its writer) beside it, and every read and write of Memory's judges the
//! row by it. Each test keeps its name and holds the new condition: B is given nothing, B's write is refused and A's
//! page reads as A wrote it. Since the owner's ruling PERSONBAND-OWNER-READ (the mend's run), the Owner is given the
//! row and his edit lands. Its second half had each such access leave a record the page's holder reads
//! (`memory.owner_access`; tests in `owner_access`); since the row `owner-reads-write-no-access-record` no access
//! leaves one, and a test that counted records after the Owner's act counts none, under the name it had.
//! Before the first run the page declared nothing and every member at the place read it.

use crate::g1::{at, call, call_framed, call_signed_at, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::types::{CallAnswer, Ports};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::setting::Value;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::document::DocumentId;
use core_rows::memory::{EntityId, NewEntity, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::Place;
use core_rows::store::{DocumentForm, KindDecl, ReaderRule, Shape, View};
use core_secret::{KeyHandle, Keystore};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const DIARY: Name = Name::new("diary");
const PAGE: Name = Name::new("diary.page");
const PUT: Name = Name::new("diary.put");
const PEEK: Name = Name::new("diary.peek");
const SCRIBBLE: Name = Name::new("diary.scribble");
const CHANGE: Name = Name::new("diary.change");
/// A second pack whose acts the diary's page kind admits as a writer of its documents (`KindDecl::writer_admission`).
const QUILL: Name = Name::new("quill");
const QUILL_SCRIBBLE: Name = Name::new("quill.scribble");
const LEDGER: Name = Name::new("ledger");
const WORDS: &str = "a private line about the harbour";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.personband"), &[b"home world"]))
}

/// A diary page: an entity with a text document whose words the word index holds. It declares no reader: no rule
/// of a Memory kind exists today.
fn page_kind() -> KindDecl {
    let indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    let marked = Some(core_rows::layout::DocumentLayout::MarkedText);
    let held = ReaderRule::Holders;
    KindDecl { indexed, writer_admission: vec![QUILL], document_layout: marked, readers: held, ..KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) }
}

fn declaration(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let of = |item: &str| Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack");
    let (form, keep) = (of("form"), of("keep"));
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    if pack == DIARY {
        d.kinds = vec![page_kind(), served_floor::note_kind()];
        let write = |verb: Name| VerbDecl::write(verb.clone(), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb }, std::slice::from_ref(&keep));
        d.verbs = vec![write(PUT), write(SCRIBBLE), write(CHANGE), VerbDecl::read(PEEK, form.clone(), form)];
    } else if pack == QUILL {
        d.verbs = vec![VerbDecl::write(QUILL_SCRIBBLE, form.clone(), form, core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: QUILL_SCRIBBLE }, std::slice::from_ref(&keep))];
    } else {
        // The narrowest reader rule there is: a plain table whose rows the subject of their key and the Owner read.
        d.kinds = vec![KindDecl::new(of("entry"), of("entry"), Shape::Table).read_by(ReaderRule::SubjectAndOwner)];
        d.verbs = vec![VerbDecl::read(of("look"), form.clone(), form)];
    }
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(powers::WORK);
    d
}

fn page(name: &str) -> EntityId {
    core_memory::entity_id(&PAGE, name.as_bytes())
}

/// What `diary.peek` hands back: what B's act was given of the page by each door of its body.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Peek {
    /// `View::get` of the page's entity row: whether it was given.
    get: bool,
    /// `View::scan` of the entity table: how many rows at the asked page's key (0 or 1).
    scan: usize,
    /// `View::scan_range` of the entity table: how many rows at the asked page's key (0 or 1).
    scan_range: usize,
    /// `MemoryCalls::read_at` of the page's head: its text.
    read_at: Option<String>,
    /// `MemoryCalls::read_many_at` of the page's head: its text.
    read_many_at: Option<String>,
}

/// What `diary.change` tries on a page through the pack's Memory door, as B's act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Move {
    /// `MemoryCalls::put_entity` at the page's id, at the private band: a put over the page.
    PutOver,
    /// The same at the sealed band: a seal of the page.
    PutSealed,
    /// The same at the public band: a change of the page's band.
    PutPublic,
    /// `MemoryCalls::fork_at` of the page's head at the version the door reads (none: the empty version).
    Fork,
    /// `MemoryCalls::import` of the line named into the page's head (a fork B made of it, or for a page B is not
    /// shown, the page's own head).
    Import(DocumentId),
    /// `MemoryCalls::edit_layout`: a mark over the page's marked text.
    Layout,
    /// `MemoryCalls::archive` of the page's row.
    Archive,
    /// `MemoryCalls::delete_own_kind` of the page's row.
    DeleteOwnKind,
    /// A new page `second-` + the page's name put by the door, its holders row written again to name a second
    /// holder (this person) beside the writer.
    SecondHolder(Id),
    /// A holders row put by hand over the page's standing list, naming this person beside the writer.
    RewriteList(Id),
    /// A bare delete of the page's holders row.
    DeleteList,
    /// A holders row put by hand, as Memory's move would write it, for a page no row of the batch gives birth to.
    ListAlone,
    /// A raw draft of a new held page `raw-` + the page's name, with no holders row.
    RawPage,
    /// A rewrite of the page by the door, and beside it the page's index entries made by hand: Memory's own upkeep
    /// for the page's kind as if it declared no holders.
    IndexByHand,
    /// A raw draft of the page's entity row at the page's own key, with no expectation: a put over the page.
    RawOver,
    /// A raw archive mark at the page's archive key.
    RawArchive,
    /// The core's log verb `memory.owner_access`, called by the body for the page (`true`) or for every row.
    ReadLog(bool),
    /// An access record put by hand at the key the Gate would give the act `call`'s read of the page.
    ForgeRecord(Id),
    /// A bare delete of the access record of the act `call`'s read of the page.
    DeleteRecord(Id),
    /// A plain row of the diary's own table (`diary.note`) put at the number given, from what is named
    /// ([`served_floor::NoteFrom`]): the served floor's probe.
    Note(served_floor::NoteFrom, u8),
    /// Whether the act's view gives the plain row at the number given, as the act's output (`true` or `false`).
    PeekNote(u8),
    /// The page's row, as the view gives it, enqueued as the bytes of a piece of work (a carrier into a later act).
    WorkFromPage,
}

struct DiaryBody(Name);

impl CompiledBody for DiaryBody {
    fn pin(&self) -> Pin {
        declaration(self.0.clone()).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("diary.bad_input"), "no page named");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        if *name == CHANGE {
            let (named, step): (String, Move) = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
            return change(cx, view, core, named, step);
        }
        let named: String = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let memory = core.memory();
        let entity = page(&named);
        if *name == PUT {
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            // A page named `sealed-...` is stamped at the sealed band, the one band whose row its writer opens.
            let level = if named.starts_with("sealed-") { core_rows::scope::level::SEALED } else { core_rows::scope::level::PRIVATE };
            let new = NewEntity { origin: named.into_bytes(), place: cx.place, label: "a page".into(), fields: Default::default(), level, document: Some(WORDS.into()), source: Source::UserStated, written_from: Vec::new() };
            let (_, batch) = memory.put_entity(view, &page_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        let asked = core_memory::shapes::entity_key(entity);
        let head = DocumentId::head(entity);
        if *name == SCRIBBLE || *name == QUILL_SCRIBBLE {
            // The text door's edit: the words " (scribbled)" added at the end of the page's head, as it reads now.
            let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
            let read = memory.read_at(view, head, None).ok_or_else(|| Refusal::new(Name::new("diary.not_given"), "the door gave no document"))?;
            let end = read.cursor(read.text.chars().count());
            let change = core_rows::document::TextChange { from: end.clone(), to: end, insert: " (scribbled)".into() };
            let (_, batch) = memory.edit(view, &page_kind(), &writer, head, &read.version, vec![change], Source::UserStated, &[])?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        let of_page = |rows: Vec<(Vec<u8>, core_rows::store::Row)>| rows.into_iter().filter(|(key, _)| *key == asked.key).count();
        let peek = Peek {
            get: view.get(&asked).is_some(),
            scan: of_page(view.scan(&core_rows::memory::TABLE_ENTITY, b"")),
            scan_range: of_page(view.scan_range(&core_rows::memory::TABLE_ENTITY, b"", None, 1_000)),
            read_at: memory.read_at(view, head, None).map(|read| read.text),
            read_many_at: memory.read_many_at(view, &[(head, None)]).into_iter().flatten().next().map(|read| read.text),
        };
        Ok(Answer { output: postcard::to_allocvec(&peek).expect("a peek encodes"), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The body of `diary.change`: one move of the Memory door on the page `named`, as the act's writer.
fn change(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, named: String, step: Move) -> Result<Answer, Refusal> {
    let memory = core.memory();
    let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
    let (entity, kind) = (page(&named), page_kind());
    let (asked, head) = (core_memory::shapes::entity_key(entity), DocumentId::head(entity));
    let version = memory.read_at(view, head, None).map(|read| read.version).unwrap_or_default();
    let put = |level: u8| {
        let new = NewEntity { origin: named.clone().into_bytes(), place: cx.place, label: "B's page".into(), fields: Default::default(), level, document: Some("B's words".into()), source: Source::UserStated, written_from: Vec::new() };
        memory.put_entity(view, &kind, &writer, new).map(|(_, batch)| batch)
    };
    let batch = match step {
        Move::PutOver => put(core_rows::scope::level::PRIVATE)?,
        Move::PutSealed => put(core_rows::scope::level::SEALED)?,
        Move::PutPublic => put(core_rows::scope::level::PUBLIC)?,
        Move::Fork => {
            let (line, batch) = memory.fork_at(view, &kind, &writer, head, &version)?;
            return Ok(Answer { batch, output: postcard::to_allocvec(&line).expect("a line's id encodes"), ..Answer::default() });
        }
        Move::Import(from) => {
            let at = memory.read_at(view, from, None).map(|read| read.version).unwrap_or_default();
            memory.import(view, &kind, &writer, head, from, &at)?.1
        }
        Move::Layout => {
            let at = memory.read_layout(view, &kind, head, None, None).map(|read| read.version).unwrap_or_default();
            let mark = core_rows::layout::LayoutChange::Mark { chars: Vec::new(), mark: Name::new("diary.bold"), value: Some("on".into()) };
            memory.edit_layout(view, &kind, &writer, head, &at, vec![mark], Source::UserStated, &[])?.1
        }
        Move::Archive => memory.archive(view, &writer, &asked)?,
        Move::DeleteOwnKind => memory.delete_own_kind(view, &writer, &asked)?,
        Move::SecondHolder(second) => {
            let new = NewEntity { origin: format!("second-{named}").into_bytes(), place: cx.place, label: "a page".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(WORDS.into()), source: Source::UserStated, written_from: Vec::new() };
            let (_, mut batch) = memory.put_entity(view, &kind, &writer, new)?;
            for want in &mut batch.wants {
                if let core_rows::store::Want::Put(d) = want && d.key.table == core_rows::memory::TABLE_HOLDERS {
                    let two = core_rows::memory::Holders { named: vec![core_rows::memory::Holder::Person(cx.actor.id), core_rows::memory::Holder::Person(second)] };
                    *d = core_rows::store::Draft::of(d.key.clone(), d.kind.clone(), d.place, &two);
                }
            }
            batch
        }
        Move::RewriteList(second) => {
            let two = core_rows::memory::Holders { named: vec![core_rows::memory::Holder::Person(cx.actor.id), core_rows::memory::Holder::Person(second)] };
            core_rows::store::Batch::new().put(core_rows::store::Draft::of(core_memory::holders_key(&asked), core_rows::memory::KIND_HOLDERS, cx.place, &two))
        }
        Move::DeleteList => core_rows::store::Batch::new().delete(core_memory::holders_key(&asked)),
        Move::ListAlone => {
            let at = core_memory::holders_key(&core_memory::shapes::entity_key(page(&format!("alone-{named}"))));
            let first = core_rows::memory::Holders::of_writer(cx.actor.id);
            core_rows::store::Batch::new().expect(at.clone(), core_rows::store::Expected::Absent).put(core_rows::store::Draft::of(at, core_rows::memory::KIND_HOLDERS, cx.place, &first))
        }
        Move::RawPage => {
            let at = core_memory::shapes::entity_key(page(&format!("raw-{named}")));
            let mut body = core_rows::memory::EntityBody::new(PAGE, "a raw page");
            body.level = core_rows::scope::level::PRIVATE;
            core_rows::store::Batch::new().expect(at.clone(), core_rows::store::Expected::Absent).put(core_rows::store::Draft::of(at, PAGE, cx.place, &body))
        }
        Move::IndexByHand => {
            let new = NewEntity { origin: named.clone().into_bytes(), place: cx.place, label: "a page".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(WORDS.into()), source: Source::UserStated, written_from: Vec::new() };
            let (_, batch) = memory.put_entity(view, &kind, &writer, new)?;
            let mut open = core_base::register::RegisterBuilder::new("kind");
            open.declare(&DIARY, PAGE, KindDecl { readers: ReaderRule::Undeclared, ..page_kind() }).expect("one kind");
            // The entries alone, without the expectations the upkeep read them under: a body puts what it likes.
            let entries = core_rows::store::Batch { expects: Vec::new(), ..core_memory::index_arrived(view, &asked, &open.close()) };
            assert!(entries.wants.iter().any(|want| matches!(want, core_rows::store::Want::Put(d) if d.key.table != core_rows::memory::TABLE_ENTITY)), "the hand made an index entry");
            batch.and(entries)
        }
        Move::RawOver => {
            let mut body = core_rows::memory::EntityBody::new(PAGE, "B's raw page");
            body.level = core_rows::scope::level::PRIVATE;
            core_rows::store::Batch::new().put(core_rows::store::Draft::of(asked.clone(), PAGE, cx.place, &body))
        }
        Move::RawArchive => {
            let mark = core_memory::marks::ArchiveMark { at: cx.at };
            core_rows::store::Batch::new().put(core_rows::store::Draft::of(core_memory::archive_key_of(&asked), core_rows::memory::KIND_ARCHIVE_MARK, cx.place, &mark))
        }
        Move::ReadLog(one) => {
            let input = ActInput { args: postcard::to_allocvec(&one.then(|| asked.clone())).expect("a row key encodes"), ..ActInput::default() }.encode();
            return match core.call_verb(&Name::new("memory.owner_access"), &input) {
                core_pack_api::InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                other => Err(Refusal::new(Name::new("diary.not_given"), format!("the log verb answered {other:?}"))),
            };
        }
        Move::ForgeRecord(call) => {
            let record = core_rows::memory::OwnerAccess { row: asked.clone(), act: core_rows::memory::OwnerAct::Read, at: cx.at, call };
            core_rows::store::Batch::new().put(core_rows::store::Draft::of(core_memory::owner_access_key(&asked, call, record.act), core_rows::memory::KIND_OWNER_ACCESS, cx.place, &record))
        }
        Move::DeleteRecord(call) => core_rows::store::Batch::new().delete(core_memory::owner_access_key(&asked, call, core_rows::memory::OwnerAct::Read)),
        Move::Note(from, at) => served_floor::note(cx, view, core, &named, from, at)?,
        Move::WorkFromPage => {
            let bytes = view.get(&asked).ok_or_else(|| Refusal::new(Name::new("diary.not_given"), "the view gave no page"))?.body;
            let work = vec![core_pack_api::EnqueueWork { kind: Name::new("diary.later"), key: b"later".to_vec(), bytes }];
            return Ok(Answer { work, ..Answer::default() });
        }
        Move::PeekNote(at) => return Ok(Answer { output: postcard::to_allocvec(&view.get(&served_floor::note_key(at)).is_some()).expect("a bool encodes"), ..Answer::default() }),
    };
    Ok(Answer { batch, ..Answer::default() })
}

/// A member: invited by a link, accepted on its own device's proof, given the member role at home.
struct Member {
    device: Keystore,
    key: KeyHandle,
    person: Id,
}

fn invite_member(gate: &mut Gate, label: &str, ms: u64) -> Member {
    use crate::core_body::part_b::people::{InviteArgs, Invited};
    let invite = InviteArgs { kind: core_people::PersonKind::Human, label: label.into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let handed: crate::call::HandedValue = postcard::from_bytes(&done(call(gate, &format!("invite {label}"), "people.invite", &invite, vault_place(), at(ms))).0).expect("the handed value");
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
    let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let mut device = Keystore::in_memory();
    let key = device.generate();
    done(crate::call::invitee::accept_on_own_proof(gate, &device, &key, invited.invitation, secret, &format!("{label} accepts"), vault_place(), at(ms + 10)).expect("the accept is prepared"));
    let role = crate::core_body::part_b::grant::RoleArgs { holder: core_decls::grant::Holder::person(invited.person), role: core_decls::grant::roles::MEMBER, reach: core_grant::Reach::At(home()) };
    done(call(gate, &format!("member role for {label}"), "grant.give_role", &role, home(), at(ms + 20)));
    Member { device, key, person: core_decls::grant::Holder::person(invited.person).id }
}

/// The Owner adds the diary's two verbs to the member role (Setting's own verb), as an Owner who lets members keep
/// a diary does.
fn member_role_with_the_diary(gate: &mut Gate, ms: u64) {
    let view = gate.store.snapshot();
    let in_force = core_setting::value_in_force(&view, &gate.tables.keys, &core_grant::KEY_ROLE_TABLE, &core_setting::ReadAt::vault()).expect("the role table reads").value;
    let Value::Map(mut roles) = in_force else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.extend([PUT, PEEK, SCRIBBLE, CHANGE, QUILL_SCRIBBLE].map(Value::Name));
    let wider = core_decls::setting::SlotValue { key: core_grant::KEY_ROLE_TABLE, place: core_setting::SettingPlace::Vault, value: Value::Map(roles) };
    done(call(gate, "member role with the diary", "setting.set", &wider, vault_place(), at(ms)));
}

fn as_member<T: Serialize>(gate: &mut Gate, m: &Member, name: &str, verb: &Name, form: &T, ms: u64) -> CallAnswer {
    let frame = ActInput { args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_signed_at(gate, &m.device, &m.key, name, verb, frame, home(), at(ms))
}

/// [`as_member`] for a verb of the core whose frame names its place.
fn as_member_at<T: Serialize>(gate: &mut Gate, m: &Member, name: &str, verb: &Name, form: &T, ms: u64) -> CallAnswer {
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(form).expect("a test form encodes"), ..ActInput::default() };
    call_signed_at(gate, &m.device, &m.key, name, verb, frame, home(), at(ms))
}

fn output<T: serde::de::DeserializeOwned>(answer: CallAnswer) -> T {
    postcard::from_bytes(&done(answer).0).expect("the answer's form")
}

/// The open of a rooted vault whose build carries `packs`.
fn open_carrying(dir: &tempfile::TempDir, packs: &[Name]) -> Result<Gate, Refusal> {
    let args = OpenArgs {
        store: StoreAt::Folder(dir.path().join("vault")),
        keystore: Keystore::open(&dir.path().join("keys")).expect("the keystore opens"),
        compiled: packs.iter().cloned().map(declaration).collect(),
        bodies: packs.iter().cloned().map(|p| Arc::new(DiaryBody(p)) as Arc<dyn CompiledBody + Send + Sync>).collect(),
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: at(1_000),
    };
    Gate::open(args)
}

/// The rooted vault with `diary` installed, members A and B at home, and A's page written by A.
fn a_wrote_a_page(dir: &tempfile::TempDir) -> (Gate, Member, Member) {
    let (mut gate, a, b) = two_members(dir);
    done(as_member(&mut gate, &a, "A writes its page", &PUT, &"a-diary".to_string(), 2_000));
    let own = output::<Peek>(as_member(&mut gate, &a, "A reads its own page", &PEEK, &"a-diary".to_string(), 2_010));
    assert_eq!(own.read_at.as_deref(), Some(WORDS), "the writer reads its own page: the row is there");
    (gate, a, b)
}

/// A record of the Owner's access as a standing vault keeps it: the Gate wrote one for each held row the Owner read
/// or wrote until the row `owner-reads-write-no-access-record`, and writes none now. It lands as it did then, by the
/// Gate's own commit in the Owner's name, with its receipt line; it names the call of the receipt handed back.
fn a_record_stood(
    gate: &mut Gate,
    name: &str,
    row: core_rows::store::RowKey,
    act: core_rows::memory::OwnerAct,
    ms: u64,
) -> crate::types::Receipt {
    use crate::types::{CallId, Origin, ReceiptEnd};
    let call = CallId::of(&[name.as_bytes()]);
    let when = core_rows::scope::Moment(ms);
    let record = core_rows::memory::OwnerAccess { row, act, at: when, call: call.0 };
    let step = core_memory::owner_access_step(&record, home());
    let owner = gate.first_person().expect("the vault has its Owner");
    let owner = core_decls::grant::Holder::person(owner);
    let verb = Name::new("memory.read_row");
    let end = ReceiptEnd::Applied;
    let plan = crate::open::plan_of(call, verb, owner, Origin::Host, end, step);
    let landed = crate::commit::commit_at(gate, plan, at(ms));
    landed.expect("the record lands").receipt
}

/// The rooted vault with `diary` and `quill` installed, members A and B at home, and nothing written by either.
fn two_members(dir: &tempfile::TempDir) -> (Gate, Member, Member) {
    let mut gate = open_carrying(dir, &[DIARY, QUILL]).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    let a = invite_member(&mut gate, "member-a", 1_200);
    let b = invite_member(&mut gate, "member-b", 1_300);
    let frame = ActInput { args: declaration(DIARY).encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install diary", &Name::new("pack.install"), frame, vault_place(), at(1_500)));
    let frame = ActInput { args: declaration(QUILL).encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install quill", &Name::new("pack.install"), frame, vault_place(), at(1_510)));
    member_role_with_the_diary(&mut gate, 1_520);
    let report = gate.tick(at(1_550), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    (gate, a, b)
}

fn b_peeks(gate: &mut Gate, b: &Member) -> Peek {
    output(as_member(gate, b, "B peeks at A's page", &PEEK, &"a-diary".to_string(), 3_000))
}

#[test]
fn todays_limit_a_pack_body_get_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert!(!b_peeks(&mut gate, &b).get, "View::get gives B's act nothing of A's held page");
}

#[test]
fn todays_limit_a_pack_body_scan_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).scan, 0, "View::scan gives B's act nothing of A's held page");
}

#[test]
fn todays_limit_a_pack_body_scan_range_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).scan_range, 0, "View::scan_range gives B's act nothing of A's held page");
}

#[test]
fn todays_limit_the_text_door_read_at_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).read_at, None, "read_at gives B none of A's words");
}

#[test]
fn todays_limit_the_text_door_read_many_at_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).read_many_at, None, "read_many_at gives B none of A's words");
}

#[test]
fn todays_limit_memorys_read_document_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let text: Option<String> = output(as_member(&mut gate, &b, "B reads A's document", &Name::new("memory.read_document"), &page("a-diary"), 3_100));
    assert_eq!(text, None, "memory.read_document gives B none of A's words");
}

#[test]
fn todays_limit_memorys_read_by_kind_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let kind = crate::core_body::part_a::memory::KindSelection { kind: PAGE, limit: 0 };
    let rows: Vec<crate::core_body::part_a::memory::SeenRow> = output(as_member(&mut gate, &b, "B lists pages", &Name::new("memory.read_by_kind"), &kind, 3_100));
    assert!(rows.is_empty(), "memory.read_by_kind gives B no page row of A's");
}

#[test]
fn todays_limit_memorys_search_finds_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = output(as_member(&mut gate, &b, "B searches", &Name::new("memory.search"), &query, 3_100));
    assert!(hits.is_empty(), "memory.search finds B nothing of A's held page");
}

#[test]
fn todays_limit_the_owner_reads_the_page_a_member_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_wrote_a_page(&dir);
    let text: Option<String> = output(call(&mut gate, "the Owner reads A's document", "memory.read_document", &page("a-diary"), home(), at(3_100)));
    assert_eq!(text.as_deref(), Some(WORDS), "the Owner is given a member's held page (PERSONBAND-OWNER-READ)");
}

#[test]
fn todays_limit_the_narrowest_reader_rule_is_refused_at_the_open_of_a_build_that_carries_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let refusal = open_carrying(&dir, &[DIARY, LEDGER]).err().expect("TODAY: a build with a SubjectAndOwner kind does not open");
    assert_eq!(refusal.word, Name::new("pack.reader_rule_unfit"), "{refusal}");
}

/// [`a_wrote_a_page`], and A's second page `sealed-a`, stamped by A's own pack act at the sealed band: the one band
/// whose row its writer opens (`core_scope::reader::sealed_row_opened_by_its_writer`) beside the Owner.
fn a_sealed_a_page(dir: &tempfile::TempDir) -> (Gate, Member, Member) {
    let (mut gate, a, b) = a_wrote_a_page(dir);
    done(as_member(&mut gate, &a, "A writes a sealed page", &PUT, &"sealed-a".to_string(), 4_000));
    let own = output::<Peek>(as_member(&mut gate, &a, "A reads its sealed page", &PEEK, &"sealed-a".to_string(), 4_010));
    assert_eq!(own.read_at.as_deref(), Some(WORDS), "the writer opens its own sealed page");
    (gate, a, b)
}

/// The nearest "writer and the Owner" there is today: a sealed page is given to no other member by the five doors of
/// a pack's body this file reaches (a hook's view and a hearing are not probed here).
#[test]
fn todays_limit_a_page_its_writer_stamps_sealed_is_withheld_from_b_by_get_scan_and_the_text_door() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_sealed_a_page(&dir);
    let peek: Peek = output(as_member(&mut gate, &b, "B peeks at A's sealed page", &PEEK, &"sealed-a".to_string(), 4_100));
    assert_eq!(peek, Peek::default(), "TODAY: B is given none of the sealed page");
}

#[test]
fn todays_limit_a_page_its_writer_stamps_sealed_is_not_found_by_bs_search() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_sealed_a_page(&dir);
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = output(as_member(&mut gate, &b, "B searches", &Name::new("memory.search"), &query, 4_100));
    let sealed = core_memory::shapes::entity_key(page("sealed-a"));
    assert!(hits.iter().all(|hit| hit.key != sealed) && hits.is_empty(), "B's search finds neither of A's held pages: {hits:?}");
}

/// What NOTE-N9 must turn and G82 and TALK-N1 must keep: the Owner opens a sealed page a member wrote.
#[test]
fn todays_limit_the_owner_opens_a_page_a_member_stamped_sealed() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_sealed_a_page(&dir);
    let text: Option<String> = output(call(&mut gate, "the Owner reads A's sealed page", "memory.read_document", &page("sealed-a"), home(), at(4_100)));
    assert_eq!(text.as_deref(), Some(WORDS), "the Owner opens a member's held page, sealed too (PERSONBAND-OWNER-READ)");
}

// The write side (the lead's answer of 02:35): what B can CHANGE of A's page. A row a caller is not shown should be
// a row it cannot write by any path; today a member writes a page it is shown, whoever wrote it.

fn a_reads(gate: &mut Gate, a: &Member) -> Peek {
    output(as_member(gate, a, "A reads its page after B", &PEEK, &"a-diary".to_string(), 6_000))
}

#[test]
fn todays_limit_the_text_door_edit_lets_b_change_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let answer = as_member(&mut gate, &b, "B scribbles on A's page", &SCRIBBLE, &"a-diary".to_string(), 5_000);
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == Name::new("diary.not_given")), "the text door gives B no document to edit: {answer:?}");
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
}

#[test]
fn todays_limit_memorys_edit_document_lets_b_change_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "B was here. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let answer = as_member_at(&mut gate, &b, "B edits A's document", &Name::new("memory.edit_document"), &edit, 5_000);
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == core_memory::words::NO_SUCH_ROW), "B's edit is answered as for a row that is not there: {answer:?}");
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
}

#[test]
fn todays_limit_memorys_archive_lets_b_take_the_page_a_wrote_out_of_as_own_reads() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let answer = as_member_at(&mut gate, &b, "B archives A's page", &Name::new("memory.archive"), &core_memory::shapes::entity_key(page("a-diary")), 5_000);
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == core_memory::words::NO_SUCH_ROW), "B's archive is answered as for a row that is not there: {answer:?}");
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page stays in A's own reads");
}

/// The write side's worst path today: B is shown NOTHING of A's sealed page (the tests above), yet Memory's own edit
/// verb takes B's edit of it: the edit is judged by something other than the view B reads by. And after it A, the writer,
/// is given its page's row but no longer its text: B's edit blinds A to A's own sealed page.
#[test]
fn todays_limit_memorys_edit_document_lets_b_change_a_sealed_page_b_is_not_shown() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_sealed_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("sealed-a"), offset: 0, remove: 0, insert: "B was here. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let answer = as_member_at(&mut gate, &b, "B edits A's sealed document", &Name::new("memory.edit_document"), &edit, 5_000);
    let after: Peek = output(as_member(&mut gate, &a, "A reads its sealed page after B", &PEEK, &"sealed-a".to_string(), 6_000));
    // Piece 0: the edit verb reads its target through B's own reader first, and B is shown nothing of the page.
    assert!(matches!(&answer, CallAnswer::Refused { refusal, .. } if refusal.word == core_memory::words::NO_SUCH_ROW), "B's edit of a page B is not shown is answered as for a row that is not there: {answer:?}");
    assert_eq!(after, as_a_wrote_it(), "A's sealed page reads as A wrote it");
}


// Piece 0 of the first build run (B's write moves the design run did not reach): each on A's private page and on
// A's sealed page, B acting through its own act. A row a caller is not shown must be a row it cannot write by any
// path; today the pack's Memory door judges by the act's view (the sealed page is refused, the private one is
// shown and so written), and the core's own verbs judge by the act's place alone.

/// One move of B's: through the diary's Memory door, through the admitted writer `quill`, or a verb of the core
/// with the level a put names.
#[derive(Clone, Copy, Debug)]
enum Step {
    Door(Move),
    Quill,
    Core(&'static str, u8),
}

/// What became of B's move on a page, and what A and B are given of the page after it.
struct AfterB {
    answer: CallAnswer,
    a: Peek,
    b: Peek,
}

impl AfterB {
    fn word(&self) -> Option<Name> {
        match &self.answer {
            CallAnswer::Refused { refusal, .. } => Some(refusal.word.clone()),
            _ => None,
        }
    }
}

/// What A is given of its page by the five doors of a body, as A wrote it.
fn as_a_wrote_it() -> Peek {
    Peek { get: true, scan: 1, scan_range: 1, read_at: Some(WORDS.into()), read_many_at: Some(WORDS.into()) }
}

/// On a fresh rooted vault where A wrote `a-diary` and `sealed-a` and B its own `b-diary`: B's `step` on A's page
/// `named`, then A's and B's peeks of it.
fn b_moves(named: &str, step: Step) -> AfterB {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_sealed_a_page(&dir);
    done(as_member(&mut gate, &b, "B writes its own page", &PUT, &"b-diary".to_string(), 4_500));
    let key = core_memory::shapes::entity_key(page(named));
    let answer = match step {
        Step::Door(Move::Import(_)) => {
            let fork = as_member(&mut gate, &b, "B forks A's page", &CHANGE, &(named.to_string(), Move::Fork), 4_900);
            let line = match fork {
                CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("a line's id"),
                _ => DocumentId::head(page(named)),
            };
            as_member(&mut gate, &b, "B imports into A's page", &CHANGE, &(named.to_string(), Move::Import(line)), 5_000)
        }
        Step::Door(step) => as_member(&mut gate, &b, "B moves on A's page", &CHANGE, &(named.to_string(), step), 5_000),
        Step::Quill => as_member(&mut gate, &b, "B scribbles through quill", &QUILL_SCRIBBLE, &named.to_string(), 5_000),
        Step::Core("memory.put_entity", level) => {
            let input = crate::core_body::part_a::memory::PutEntityInput { kind: PAGE, origin: named.as_bytes().to_vec(), label: "B's page".into(), fields: Default::default(), level, written_from: Vec::new() };
            as_member_at(&mut gate, &b, "B puts over A's page", &Name::new("memory.put_entity"), &input, 5_000)
        }
        Step::Core("memory.redact", _) => as_member_at(&mut gate, &b, "B redacts A's page", &Name::new("memory.redact"), &crate::core_body::part_a::memory::Redaction { key, text: "gone".into() }, 5_000),
        Step::Core(verb, _) => as_member_at(&mut gate, &b, "B moves on A's page", &Name::parse(verb).expect("a verb's name"), &key, 5_000),
    };
    let a_peek = output(as_member(&mut gate, &a, "A reads its page after B", &PEEK, &named.to_string(), 6_000));
    let b_peek = output(as_member(&mut gate, &b, "B reads A's page after its move", &PEEK, &named.to_string(), 6_010));
    AfterB { answer, a: a_peek, b: b_peek }
}

/// B's move on both of A's held pages: refused with `word`, A's page as A wrote it, B given nothing of it.
fn refused_on_both_pages(step: Step, word: Name) {
    for named in ["a-diary", "sealed-a"] {
        let after = b_moves(named, step);
        assert_eq!((after.word(), &after.a, &after.b), (Some(word.clone()), &as_a_wrote_it(), &Peek::default()), "{step:?} on {named}");
    }
}

#[test]
fn todays_limit_bs_put_through_the_door_writes_over_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::PutOver), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_put_at_the_sealed_band_takes_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::PutSealed), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_put_at_the_public_band_moves_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::PutPublic), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_fork_at_forks_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::Fork), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_import_brings_a_line_into_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::Import(DocumentId::head(page("a-diary")))), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_layout_edit_marks_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::Layout), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_bs_archive_through_the_door_takes_the_page_a_wrote_out_of_as_reads() {
    refused_on_both_pages(Step::Door(Move::Archive), core_memory::words::NO_SUCH_ROW);
}

#[test]
fn todays_limit_bs_delete_of_own_kind_deletes_the_page_a_wrote() {
    refused_on_both_pages(Step::Door(Move::DeleteOwnKind), core_memory::words::NOT_SHOWN);
}

#[test]
fn todays_limit_an_admitted_writer_of_another_pack_changes_the_page_a_wrote() {
    refused_on_both_pages(Step::Quill, Name::new("diary.not_given"));
}

/// The core's `memory.put_entity` reads its target through B's own reader first (piece 0): a page B is not shown is
/// answered as for a row that is not there, whatever band B names.
#[test]
fn todays_limit_memorys_put_entity_lets_b_rewrite_the_page_a_wrote() {
    refused_on_both_pages(Step::Core("memory.put_entity", core_rows::scope::level::PRIVATE), core_memory::words::NO_SUCH_ROW);
}

#[test]
fn todays_limit_memorys_put_entity_lets_b_seal_the_page_a_wrote() {
    refused_on_both_pages(Step::Core("memory.put_entity", core_rows::scope::level::SEALED), core_memory::words::NO_SUCH_ROW);
}

#[test]
fn todays_limit_memorys_put_entity_lets_b_change_the_band_of_the_page_a_wrote() {
    refused_on_both_pages(Step::Core("memory.put_entity", core_rows::scope::level::PUBLIC), core_memory::words::NO_SUCH_ROW);
}

#[test]
fn todays_limit_memorys_archive_lets_b_take_a_sealed_page_b_is_not_shown() {
    refused_on_both_pages(Step::Core("memory.archive", 0), core_memory::words::NO_SUCH_ROW);
}

/// The member role holds neither the power to delete nor to erase: B's delete, erase and redaction are refused by
/// the Grant, on both pages. B's delete of its own: B is shown neither held page, so it is answered as for a row that
/// is not there (piece 0: the core's verb reads its target through the caller's own reader first). A caller who
/// holds the power is judged by the row's read as well.
#[test]
fn todays_limit_memorys_delete_erase_and_redact_are_refused_to_b_by_the_grant() {
    for (named, own_word) in [("a-diary", "memory.no_such_row"), ("sealed-a", "memory.no_such_row")] {
        for (verb, word) in [("memory.delete", "grant.missing_power"), ("memory.erase", "grant.missing_power"), ("memory.redact", "grant.missing_power"), ("memory.delete_own", own_word)] {
            let after = b_moves(named, Step::Core(verb, 0));
            assert_eq!((after.word(), after.a.get), (Some(Name::parse(word).expect("a word")), true), "{verb} on {named}");
        }
    }
}

// The proofs of the holders rule (the first build run): the writer still reads, and B's answers do not depend on
// whether A's held rows exist (the NI-1 shape of `core_scope::reader`).

/// A held page's writer is given it by every door of a body and by Memory's own read verbs. Search is the one path
/// that gives the writer nothing: a held row enters no shared index (this run's choice; an index by holder is later).
#[test]
fn the_writer_of_a_held_page_still_reads_it_on_every_path_but_search() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's five doors give A its page");
    let text: Option<String> = output(as_member(&mut gate, &a, "A reads its document", &Name::new("memory.read_document"), &page("a-diary"), 6_100));
    assert_eq!(text.as_deref(), Some(WORDS), "memory.read_document gives A its words");
    let kind = crate::core_body::part_a::memory::KindSelection { kind: PAGE, limit: 0 };
    let rows: Vec<crate::core_body::part_a::memory::SeenRow> = output(as_member(&mut gate, &a, "A lists pages", &Name::new("memory.read_by_kind"), &kind, 6_110));
    assert_eq!(rows.len(), 1, "memory.read_by_kind gives A its page row");
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = output(as_member(&mut gate, &a, "A searches", &Name::new("memory.search"), &query, 6_120));
    assert!(hits.is_empty(), "a held row enters no shared index: A's search does not find it either");
}

/// The writer still writes its own held page through the door and through Memory's edit verb.
#[test]
fn the_writer_of_a_held_page_still_edits_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    done(as_member(&mut gate, &a, "A scribbles on its page", &SCRIBBLE, &"a-diary".to_string(), 5_000));
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "Dear diary, ".into(), source: Source::UserStated, written_from: Vec::new() };
    done(as_member_at(&mut gate, &a, "A edits its document", &Name::new("memory.edit_document"), &edit, 5_100));
    assert_eq!(a_reads(&mut gate, &a).read_at, Some(format!("Dear diary, {WORDS} (scribbled)")), "both of A's edits land on A's page");
}

/// B's answers, path by path, in one vault before A writes two held pages and after: B's own page, written first,
/// is there to be found. Every answer B is given after is the same bytes as before (the NI-1 shape: a vault with
/// the held rows and one without give B the same answers).
#[test]
fn b_is_given_the_same_bytes_whether_or_not_as_held_pages_exist() {
    fn answers(gate: &mut Gate, b: &Member, ms: u64) -> Vec<Vec<u8>> {
        let mut given = Vec::new();
        for named in ["a-diary", "sealed-a"] {
            given.push(done(as_member(gate, b, "B peeks", &PEEK, &named.to_string(), ms)).0);
            given.push(done(as_member(gate, b, "B reads the document", &Name::new("memory.read_document"), &page(named), ms + 10)).0);
            let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page(named), offset: 0, remove: 0, insert: "B was here. ".into(), source: Source::UserStated, written_from: Vec::new() };
            let refused = |answer: CallAnswer| match answer { CallAnswer::Refused { refusal, .. } => refusal.word.as_str().as_bytes().to_vec(), other => panic!("B's write landed: {other:?}") };
            given.push(refused(as_member_at(gate, b, "B edits", &Name::new("memory.edit_document"), &edit, ms + 20)));
            given.push(refused(as_member(gate, b, "B scribbles", &SCRIBBLE, &named.to_string(), ms + 30)));
            given.push(refused(as_member_at(gate, b, "B archives", &Name::new("memory.archive"), &core_memory::shapes::entity_key(page(named)), ms + 40)));
        }
        let kind = crate::core_body::part_a::memory::KindSelection { kind: PAGE, limit: 0 };
        given.push(done(as_member(gate, b, "B lists pages", &Name::new("memory.read_by_kind"), &kind, ms + 50)).0);
        let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
        given.push(done(as_member(gate, b, "B searches", &Name::new("memory.search"), &query, ms + 60)).0);
        // PERSONBAND-OWNER-READ: B's read of the Owner's access log, whole and of A's page, by B and by B's body.
        given.push(done(as_member(gate, b, "B reads the log", &Name::new("memory.owner_access"), &None::<core_rows::store::RowKey>, ms + 70)).0);
        given.push(done(as_member(gate, b, "B reads A's page's log", &Name::new("memory.owner_access"), &Some(core_memory::shapes::entity_key(page("a-diary"))), ms + 80)).0);
        given.push(done(as_member(gate, b, "B's body reads A's page's log", &CHANGE, &("a-diary".to_string(), Move::ReadLog(true)), ms + 90)).0);
        given
    }
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = two_members(&dir);
    done(as_member(&mut gate, &b, "B writes its own page", &PUT, &"b-diary".to_string(), 1_900));
    let without = answers(&mut gate, &b, 2_000);
    done(as_member(&mut gate, &a, "A writes its page", &PUT, &"a-diary".to_string(), 3_000));
    done(as_member(&mut gate, &a, "A writes a sealed page", &PUT, &"sealed-a".to_string(), 3_100));
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's held page is there");
    // The Owner reads and edits A's pages, and no record of it is written.
    for (named, ms) in [("a-diary", 3_200), ("sealed-a", 3_300)] {
        let words: Option<String> = output(call(
            &mut gate,
            &format!("the Owner reads {named}"),
            "memory.read_document",
            &page(named),
            home(),
            at(ms),
        ));
        assert_eq!(words.as_deref(), Some(WORDS), "the words of {named}");
        let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page(named), offset: 0, remove: 0, insert: "Seen. ".into(), source: Source::UserStated, written_from: Vec::new() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("an edit encodes"), ..ActInput::default() };
        done(call_framed(&mut gate, &format!("the Owner edits {named}"), &Name::new("memory.edit_document"), frame, home(), at(ms + 50)));
    }
    let logged = |gate: &Gate| core_memory::owner_access_of(&gate.store.snapshot(), None).len();
    assert_eq!(logged(&gate), 0, "the Owner's reads and edits leave no record");
    // A standing vault keeps the records of such acts, so four stand here too: B's answers show nothing of them.
    for (named, ms) in [("a-diary", 3_400), ("sealed-a", 3_500)] {
        let row = core_memory::shapes::entity_key(page(named));
        let (read, edit) = (core_rows::memory::OwnerAct::Read, core_rows::memory::OwnerAct::Edit);
        a_record_stood(&mut gate, &format!("a read of {named} before"), row.clone(), read, ms);
        a_record_stood(&mut gate, &format!("an edit of {named} before"), row, edit, ms + 50);
    }
    assert_eq!(logged(&gate), 4, "the records that stood before are there");
    let with = answers(&mut gate, &b, 4_000);
    assert_eq!(with.len(), without.len());
    for (at, (one, other)) in with.iter().zip(&without).enumerate() {
        assert_eq!(one, other, "B's answer number {at} differs with A's held pages");
    }
    assert!(without.iter().any(|answer| answer.len() > 40), "B's own page is found: the answers are not all empty");
}

/// The erase of a held row is the Owner's too (the design, chapter 2c; PERSONBAND-OWNER-READ): his erase reaches A's
/// page, and the page's holders row goes with it, as does an access record that stood before.
#[test]
fn the_owner_erases_a_held_page_and_its_holders_row_goes_with_it() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    let key = core_memory::shapes::entity_key(page("a-diary"));
    assert!(gate.store.snapshot().get(&core_memory::holders_key(&key)).is_some(), "Memory wrote the page's holders row");
    let words: Option<String> = output(call(
        &mut gate,
        "the Owner reads A's page before the erase",
        "memory.read_document",
        &page("a-diary"),
        home(),
        at(4_900),
    ));
    assert_eq!(words.as_deref(), Some(WORDS), "A's words before the erase");
    let logged = |gate: &Gate| {
        let snapshot = gate.store.snapshot();
        core_memory::owner_access_of(&snapshot, Some(&key)).len()
    };
    assert_eq!(logged(&gate), 0, "the Owner's read leaves no record");
    let read = core_rows::memory::OwnerAct::Read;
    a_record_stood(&mut gate, "a read of A's page before", key.clone(), read, 4_950);
    assert_eq!(logged(&gate), 1, "a record of the page stood before the erase");
    let CallAnswer::Held { receipt, .. } = call(&mut gate, "the Owner erases A's page", "memory.erase", &key, home(), at(5_000)) else { panic!("an erase waits for the Owner's own confirm: it was not refused") };
    let (row, _) = crate::call::read_held(&gate.store.snapshot(), &crate::judge::held_of(receipt.call)).expect("the held erase is a row");
    let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
    done(call(&mut gate, "the Owner confirms the erase", "checkin.answer", &go, vault_place(), at(5_100)));
    gate.tick(at(90_000_000), crate::tick::TickBudget::default());
    assert_eq!(a_reads(&mut gate, &a), Peek::default(), "the page is gone from A's reads");
    assert!(gate.store.snapshot().get(&core_memory::holders_key(&key)).is_none(), "its holders row went with it");
    assert_eq!(core_memory::owner_access_of(&gate.store.snapshot(), Some(&key)), Vec::new(), "and so did every access record of it");
}

// The mend of the first run (Sun 6 Dec 2026): what the readings found, each a test, and the owner's ruling
// PERSONBAND-OWNER-READ, its first half.

fn claim_about(subject: EntityId) -> crate::core_body::part_a::memory::StateClaimInput {
    crate::core_body::part_a::memory::StateClaimInput { kind: core_memory::shapes::KIND_CLAIM, subject, predicate: Name::new("test.mentions"), value: "the harbour".into(), holds: core_rows::scope::Window::ALWAYS, source: Source::UserStated, stake: core_memory::Stake::Ordinary, level: 0, written_from: Vec::new(), origin: b"a claim of B's".to_vec() }
}

fn refusal_word(answer: &CallAnswer) -> Option<Name> {
    match answer {
        CallAnswer::Refused { refusal, .. } => Some(refusal.word.clone()),
        _ => None,
    }
}

/// A claim is a write on its subject (reading 1's HIGH): B's claim about A's held page and about A's sealed page is
/// answered as B's claim about a page that was never written, and A's page reads as A wrote it.
#[test]
fn bs_claim_about_as_held_or_sealed_page_is_answered_as_for_a_page_not_there() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_sealed_a_page(&dir);
    let absent = refusal_word(&as_member_at(&mut gate, &b, "B claims about no page", &Name::new("memory.state_claim"), &claim_about(page("never-written")), 5_000));
    assert_eq!(absent, Some(core_memory::words::NO_SUCH_ROW), "a claim about a page not there is refused");
    for (named, ms) in [("a-diary", 5_100), ("sealed-a", 5_200)] {
        let word = refusal_word(&as_member_at(&mut gate, &b, "B claims about A's page", &Name::new("memory.state_claim"), &claim_about(page(named)), ms));
        assert_eq!(word, absent, "B's claim about {named} is answered as for a page not there");
    }
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
}

/// A row written from a source is a write that hangs on it (reading 2's MED): B's record written from A's held page
/// is refused with the word of a source not shown, the word of a source not there.
#[test]
fn bs_record_written_from_as_held_page_is_refused_as_one_from_a_row_not_there() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let from = |named: &str| crate::core_body::part_a::memory::PutRecordInput { kind: core_memory::shapes::KIND_RECORD, text: "a summary".into(), fields: Default::default(), source: Source::Inferred, level: 0, written_from: vec![core_memory::shapes::entity_key(page(named))], origin: named.as_bytes().to_vec() };
    let absent = refusal_word(&as_member_at(&mut gate, &b, "B writes from no page", &Name::new("memory.put_record"), &from("never-written"), 5_000));
    let held = refusal_word(&as_member_at(&mut gate, &b, "B writes from A's page", &Name::new("memory.put_record"), &from("a-diary"), 5_100));
    assert_eq!(held, Some(core_memory::words::SOURCE_NOT_SHOWN), "B's record from A's held page is refused");
    assert_eq!(held, absent, "the same word as a source not there");
}

/// A's act, a move of the diary's body that writes a holders row or a held row by hand: refused at the commit by
/// word, and B is given nothing of A's pages after it.
fn as_hand_is_refused(step: Move, b_peeks_at: &str) {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let answer = as_member(&mut gate, &a, "A's body writes by hand", &CHANGE, &("a-diary".to_string(), step), 5_000);
    assert_eq!(refusal_word(&answer), Some(crate::words::NOT_YOUR_TABLE), "{step:?} is refused at the commit: {answer:?}");
    for named in ["a-diary", b_peeks_at] {
        let peek: Peek = output(as_member(&mut gate, &b, "B peeks", &PEEK, &named.to_string(), 6_000));
        assert_eq!(peek, Peek::default(), "B is given nothing of {named} after {step:?}");
    }
    assert_eq!(a_reads(&mut gate, &a), as_a_wrote_it(), "A's page reads as A wrote it");
}

/// The holders row only as Memory's move made it (both readings' HIGH; the first run's NEED-NOW 1): a body that names
/// a second holder at the write, rewrites a standing list, deletes a list bare, or writes a list with no row beside
/// it, is refused by word.
#[test]
fn a_holders_row_not_made_by_memorys_move_is_refused_at_the_commit() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (_, _, b) = two_members(&dir);
    for step in [Move::SecondHolder(b.person), Move::RewriteList(b.person), Move::DeleteList, Move::ListAlone] {
        as_hand_is_refused(step, "second-a-diary");
    }
}

/// A row of a `Holders` kind is born only with its list (reading 1's HIGH): a pack body's raw draft of its held kind,
/// with no holders row, is refused by word.
#[test]
fn a_raw_draft_of_a_held_kind_with_no_list_is_refused_at_the_commit() {
    as_hand_is_refused(Move::RawPage, "raw-a-diary");
}

/// PERSONBAND-OWNER-READ, its first half: the Owner's edit of a member's held page lands, and A reads it.
#[test]
fn the_owners_edit_of_a_members_held_page_lands() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, _b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "Seen. ".into(), source: Source::UserStated, written_from: Vec::new() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("an edit encodes"), ..ActInput::default() };
    done(call_framed(&mut gate, "the Owner edits A's page", &Name::new("memory.edit_document"), frame, home(), at(5_000)));
    assert_eq!(a_reads(&mut gate, &a).read_at, Some(format!("Seen. {WORDS}")), "the Owner's edit lands on A's page");
}

/// The seam of the ruling: every giving of a held row to the Owner passes `core_scope::reader::owner_access`, and the
/// act that gives it leaves NO row in Memory's tables (it left one before, its access record in
/// `memory.owner_access`); no row of Memory's is added or changed by that read.
#[test]
fn the_owner_reads_as_held_page_and_one_access_record_stands() {
    fn memory_rows(gate: &Gate) -> Vec<(RowKey, Id)> {
        let snapshot = gate.store.snapshot();
        snapshot.raw_rows().filter(|(key, _)| key.table.is_under(&core_rows::memory::MEMORY)).map(|(key, row)| (key.clone(), row.version())).collect()
    }
    use core_rows::store::RowKey;
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_wrote_a_page(&dir);
    let before = memory_rows(&gate);
    let text: Option<String> = output(call(&mut gate, "the Owner reads A's document", "memory.read_document", &page("a-diary"), home(), at(5_000)));
    assert_eq!(text.as_deref(), Some(WORDS), "the Owner reads A's held page");
    let after = memory_rows(&gate);
    let added: Vec<&(RowKey, Id)> = after.iter().filter(|row| !before.contains(row)).collect();
    assert_eq!(added.len(), 0, "no row is added: {added:?}");
    let log = core_rows::memory::TABLE_OWNER_ACCESS;
    assert!(after.iter().all(|(key, _)| key.table != log), "no access record stands");
    assert!(before.iter().all(|row| after.contains(row)), "no other row of Memory's changes");
}

/// A receipt line whose row the one judge withholds (reading 2's MED): B is handed no key of a row of A's held page
/// in A's commit (the page, its document, its lineage, its holders row), though each line's place and band admit B.
#[test]
fn b_is_handed_no_receipt_line_of_as_commit_on_as_held_page() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = two_members(&dir);
    let (_, receipt) = done(as_member(&mut gate, &a, "A writes its page", &PUT, &"a-diary".to_string(), 2_000));
    let read = gate.read_state(at(3_000));
    let holder = |m: &Member| core_decls::grant::Holder { kind: core_decls::grant::HolderKind::Person, id: m.person };
    let seen = |m: &Member| crate::commit::receipt_as_seen(&read.snapshot, &receipt.id, &crate::judge::reader_at(&read, &holder(m), &home()).expect("a member reads at home")).expect("the receipt's head").changed;
    assert!(seen(&a).iter().any(|key| *key == core_memory::shapes::entity_key(page("a-diary"))), "A is handed the line of its page");
    let memorys = |keys: Vec<core_rows::store::RowKey>| keys.into_iter().filter(|key| key.table.is_under(&core_rows::memory::MEMORY)).collect::<Vec<_>>();
    assert!(memorys(seen(&a)).len() > 1, "A is handed the lines of its page's rows");
    assert_eq!(memorys(seen(&b)), Vec::new(), "B is handed no key and no kind of a row of A's held page (the Gate's own rows of the call stay)");
}

/// An index entry of a held row (reading 2's MED): Memory writes none, and a body's own entry of its held page, made
/// beside a rewrite of it, is refused at the commit by word; B's search finds nothing of A's page after it.
#[test]
fn a_bodys_own_index_entry_of_its_held_page_is_refused_at_the_commit() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let answer = as_member(&mut gate, &a, "A's body indexes its page by hand", &CHANGE, &("a-diary".to_string(), Move::IndexByHand), 5_000);
    assert_eq!(refusal_word(&answer), Some(crate::words::NOT_YOUR_TABLE), "{answer:?}");
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = output(as_member(&mut gate, &b, "B searches", &Name::new("memory.search"), &query, 6_000));
    assert!(hits.is_empty(), "B's search finds nothing of A's held page: {hits:?}");
}

/// The third run (Sun 6 Dec 2026): the second reading's lines and the Owner's access record.
mod owner_access;
mod served_floor;
