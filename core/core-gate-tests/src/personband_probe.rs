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

// The write side (the lead's answer of 02:35): what B can CHANGE of A's page. A row a caller is not shown should be
// a row it cannot write by any path; today a member writes a page it is shown, whoever wrote it.

fn a_reads(gate: &mut Gate, a: &Member) -> Peek {
    output(as_member(gate, a, "A reads its page after B", &PEEK, &"a-diary".to_string(), 6_000))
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

/// What A is given of its page by the five doors of a body, as A wrote it.
fn as_a_wrote_it() -> Peek {
    Peek { get: true, scan: 1, scan_range: 1, read_at: Some(WORDS.into()), read_many_at: Some(WORDS.into()) }
}

// The proofs of the holders rule (the first build run): the writer still reads, and B's answers do not depend on
// whether A's held rows exist (the NI-1 shape of `core_scope::reader`).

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
        let query = crate::core_body::part_a::memory::SearchQuery {
            words: Some("harbour".into()),
            vector: None,
            tables: vec![core_rows::memory::TABLE_ENTITY],
            limit: 0,
            inside: Vec::new(),
        };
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

// The mend of the first run (Sun 6 Dec 2026): what the readings found, each a test, and the owner's ruling
// PERSONBAND-OWNER-READ, its first half.

fn refusal_word(answer: &CallAnswer) -> Option<Name> {
    match answer {
        CallAnswer::Refused { refusal, .. } => Some(refusal.word.clone()),
        _ => None,
    }
}

/// The third run (Sun 6 Dec 2026): the second reading's lines and the Owner's access record.
mod owner_access;
mod served_floor;
