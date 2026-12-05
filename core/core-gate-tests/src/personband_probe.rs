//! The probe of NOTE-N9 (a row given to its WRITER alone) and of its family (G82, TALK-N1, FED-N2, NOTE-N2, G95):
//! through the real Gate on a rooted vault, two members A and B at one place; A writes a diary page through the
//! pack `diary`, B reads it by every read path this crate reaches. Each test is named `todays_limit_...` and holds
//! what happens TODAY, one path each, so the mend turns each one (its assertion becomes "B is given nothing").
//!
//! The nearest declaration of "writer-only" that exists today: none of a kind. `ReaderRule::SubjectAndOwner` is the
//! narrowest rule and is refused at the install for every kind (the last test); a Memory entity carries no reader
//! rule at all; a page is stored at Memory's level `PRIVATE` at the call's place, which every member whose scope
//! reaches the place at that band reads. So the page here declares nothing, as the real notes pack's diary does.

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
const LEDGER: Name = Name::new("ledger");
const WORDS: &str = "a private line about the harbour";

fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("test.gate.personband"), &[b"home world"]))
}

/// A diary page: an entity with a text document whose words the word index holds. It declares no reader: no rule
/// of a Memory kind exists today.
fn page_kind() -> KindDecl {
    let indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    KindDecl { indexed, ..KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) }
}

fn declaration(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let of = |item: &str| Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack");
    let (form, keep) = (of("form"), of("keep"));
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    if pack == DIARY {
        d.kinds = vec![page_kind()];
        d.verbs = vec![VerbDecl::write(PUT, form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: PUT }, std::slice::from_ref(&keep)), VerbDecl::write(SCRIBBLE, form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: SCRIBBLE }, std::slice::from_ref(&keep)), VerbDecl::read(PEEK, form.clone(), form)];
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

struct DiaryBody(Name);

impl CompiledBody for DiaryBody {
    fn pin(&self) -> Pin {
        declaration(self.0.clone()).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("diary.bad_input"), "no page named");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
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
        if *name == SCRIBBLE {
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

/// A member: invited by a link, accepted on its own device's proof, given the member role at home.
struct Member {
    device: Keystore,
    key: KeyHandle,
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
    Member { device, key }
}

/// The Owner adds the diary's two verbs to the member role (Setting's own verb), as an Owner who lets members keep
/// a diary does.
fn member_role_with_the_diary(gate: &mut Gate, ms: u64) {
    let view = gate.store.snapshot();
    let in_force = core_setting::value_in_force(&view, &gate.tables.keys, &core_grant::KEY_ROLE_TABLE, &core_setting::ReadAt::vault()).expect("the role table reads").value;
    let Value::Map(mut roles) = in_force else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.extend([PUT, PEEK, SCRIBBLE].map(Value::Name));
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
    let mut gate = open_carrying(dir, &[DIARY]).unwrap_or_else(|r| panic!("the vault opens: {r}"));
    assert!(gate.folded.rooted, "the vault is rooted");
    let a = invite_member(&mut gate, "member-a", 1_200);
    let b = invite_member(&mut gate, "member-b", 1_300);
    let frame = ActInput { args: declaration(DIARY).encode(), ..ActInput::default() };
    done(call_framed(&mut gate, "install diary", &Name::new("pack.install"), frame, vault_place(), at(1_500)));
    member_role_with_the_diary(&mut gate, 1_520);
    let report = gate.tick(at(1_550), crate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    done(as_member(&mut gate, &a, "A writes its page", &PUT, &"a-diary".to_string(), 2_000));
    let own = output::<Peek>(as_member(&mut gate, &a, "A reads its own page", &PEEK, &"a-diary".to_string(), 2_010));
    assert_eq!(own.read_at.as_deref(), Some(WORDS), "the writer reads its own page: the row is there");
    (gate, a, b)
}

fn b_peeks(gate: &mut Gate, b: &Member) -> Peek {
    output(as_member(gate, b, "B peeks at A's page", &PEEK, &"a-diary".to_string(), 3_000))
}

#[test]
fn todays_limit_a_pack_body_get_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert!(b_peeks(&mut gate, &b).get, "TODAY: View::get hands B's act A's page row");
}

#[test]
fn todays_limit_a_pack_body_scan_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).scan, 1, "TODAY: View::scan hands B's act A's page row");
}

#[test]
fn todays_limit_a_pack_body_scan_range_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).scan_range, 1, "TODAY: View::scan_range hands B's act A's page row");
}

#[test]
fn todays_limit_the_text_door_read_at_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).read_at.as_deref(), Some(WORDS), "TODAY: read_at hands B A's words");
}

#[test]
fn todays_limit_the_text_door_read_many_at_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    assert_eq!(b_peeks(&mut gate, &b).read_many_at.as_deref(), Some(WORDS), "TODAY: read_many_at hands B A's words");
}

#[test]
fn todays_limit_memorys_read_document_gives_b_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let text: Option<String> = output(as_member(&mut gate, &b, "B reads A's document", &Name::new("memory.read_document"), &page("a-diary"), 3_100));
    assert_eq!(text.as_deref(), Some(WORDS), "TODAY: memory.read_document hands B A's words");
}

#[test]
fn todays_limit_memorys_read_by_kind_gives_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let kind = crate::core_body::part_a::memory::KindSelection { kind: PAGE, limit: 0 };
    let rows: Vec<crate::core_body::part_a::memory::SeenRow> = output(as_member(&mut gate, &b, "B lists pages", &Name::new("memory.read_by_kind"), &kind, 3_100));
    assert_eq!(rows.len(), 1, "TODAY: memory.read_by_kind hands B A's page row");
}

#[test]
fn todays_limit_memorys_search_finds_b_the_page_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, b) = a_wrote_a_page(&dir);
    let query = crate::core_body::part_a::memory::SearchQuery { words: Some("harbour".into()), vector: None, tables: vec![core_rows::memory::TABLE_ENTITY], limit: 0 };
    let hits: Vec<crate::core_body::part_a::memory::SearchHit> = output(as_member(&mut gate, &b, "B searches", &Name::new("memory.search"), &query, 3_100));
    assert_eq!(hits.len(), 1, "TODAY: memory.search finds B A's page by a word of it");
}

#[test]
fn todays_limit_the_owner_reads_the_page_a_member_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_wrote_a_page(&dir);
    let text: Option<String> = output(call(&mut gate, "the Owner reads A's document", "memory.read_document", &page("a-diary"), home(), at(3_100)));
    assert_eq!(text.as_deref(), Some(WORDS), "TODAY: the Owner reads a member's diary page; the notes brief says nobody but its writer");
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
    assert!(hits.len() == 1 && hits.iter().all(|hit| hit.key != sealed), "TODAY: B's search finds A's private page and not the sealed one: {hits:?}");
}

/// What NOTE-N9 must turn and G82 and TALK-N1 must keep: the Owner opens a sealed page a member wrote.
#[test]
fn todays_limit_the_owner_opens_a_page_a_member_stamped_sealed() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, _a, _b) = a_sealed_a_page(&dir);
    let text: Option<String> = output(call(&mut gate, "the Owner reads A's sealed page", "memory.read_document", &page("sealed-a"), home(), at(4_100)));
    assert_eq!(text.as_deref(), Some(WORDS), "TODAY: the Owner opens it; the notes brief says nobody but its writer");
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
    done(as_member(&mut gate, &b, "B scribbles on A's page", &SCRIBBLE, &"a-diary".to_string(), 5_000));
    let after = a_reads(&mut gate, &a).read_at.unwrap_or_default();
    assert_eq!(after, format!("{WORDS} (scribbled)"), "TODAY: B's edit through the text door lands in A's page");
}

#[test]
fn todays_limit_memorys_edit_document_lets_b_change_the_words_a_wrote() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    let edit = crate::core_body::part_a::memory::EditDocumentInput { entity: page("a-diary"), offset: 0, remove: 0, insert: "B was here. ".into(), source: Source::UserStated, written_from: Vec::new() };
    done(as_member_at(&mut gate, &b, "B edits A's document", &Name::new("memory.edit_document"), &edit, 5_000));
    let after = a_reads(&mut gate, &a).read_at.unwrap_or_default();
    assert_eq!(after, format!("B was here. {WORDS}"), "TODAY: memory.edit_document by B lands in A's page");
}

#[test]
fn todays_limit_memorys_archive_lets_b_take_the_page_a_wrote_out_of_as_own_reads() {
    let dir = tempfile::tempdir().expect("a temporary folder");
    let (mut gate, a, b) = a_wrote_a_page(&dir);
    done(as_member_at(&mut gate, &b, "B archives A's page", &Name::new("memory.archive"), &core_memory::shapes::entity_key(page("a-diary")), 5_000));
    assert_eq!(a_reads(&mut gate, &a), Peek::default(), "TODAY: B's archive takes A's page out of A's own reads");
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
    assert!(matches!(answer, CallAnswer::Done { .. }), "TODAY: B's edit of a page B is not shown lands: {answer:?}");
    assert_eq!((after.get, after.read_at), (true, None), "TODAY: after B's edit A is given its sealed page's row and not its text");
}
