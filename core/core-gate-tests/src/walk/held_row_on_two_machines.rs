//! The probe of the held row on the SECOND machine (design "The row only named holders read", 2a "The replica" and
//! 2c "A second machine learns the holders row with the row"): machine 1 holds member A's diary page, of a kind that
//! declares `ReaderRule::Holders`; machine 2 holds a full copy of the vault and receives
//! the units of machine 1 in an order each test chooses. B reads on machine 2 through the real Gate, by B's own
//! signed act: the page's row, its words, and what the shared index tells B (a search's hits and scores, and counts),
//! which must be the same bits with and without A's page. Each test proves one order of arrival.

use super::bench::{Folders, args, home, open_with, opened};
use super::item_04_machines::bench_b::{Joined, in_step, pair_through_the_entries, set_residence, yours};
use crate::g1::{at, call, call_framed, call_signed_at, done};
use crate::open::{OpenArgs, Start, StoreAt, vault_place};
use crate::types::CallAnswer;
use crate::Gate;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_decls::setting::Value;
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_memory::Body;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_people::PersonId;
use core_replica::{CarriedRow, Unit};
use core_rows::document::DocumentId;
use core_rows::memory::{EntityId, Holder, Holders, NewEntity, Source, TABLE_HOLDERS, WriteContext, Writer, WriterClass};
use core_rows::store::{DocumentForm, KindDecl, ReaderRule, Row, RowKey, Shape, View};
use core_secret::{KeyHandle, Keystore};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const DIARY: Name = Name::new("diary");
const PAGE: Name = Name::new("diary.page");
const PUT: Name = Name::new("diary.put");
const PEEK: Name = Name::new("diary.peek");
const NOTE: Name = Name::new("diary.note");
const SHELVE: Name = Name::new("diary.shelve");
const RECALL: Name = Name::new("diary.recall");
const RECALLED: Name = Name::new("diary.recalled");
const REMARK: Name = Name::new("diary.remark");
const UNSHELVE: Name = Name::new("diary.unshelve");
const NOTE_KIND: Name = Name::new("diary.open_note");
const DROP: Name = Name::new("diary.drop");
const WORDS: &str = "a private line about the harbour";
/// The words of B's own open note: they share "harbour" with A's page, so B's search scores over the same postings.
const OPEN_WORDS: &str = "an open line about the harbour";

/// The page: an entity with a text document, words indexed, read by its holders alone.
fn page_kind() -> KindDecl {
    let indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    KindDecl { indexed, readers: ReaderRule::Holders, ..KindDecl::new(PAGE, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) }
}

/// A record written from the page: read by the band, its words held where its source is held.
fn recalled_kind() -> KindDecl {
    KindDecl::new(RECALLED, core_rows::memory::TABLE_RECORD, Shape::Record)
}

/// A remark about the page: a claim read by the band, held where its subject is held.
fn remark_kind() -> KindDecl {
    KindDecl::new(REMARK, core_rows::memory::TABLE_CLAIM, Shape::Claim)
}

/// B's open note: an entity with a text document, words indexed, read by the band.
fn note_kind() -> KindDecl {
    let indexed = core_rows::store::Indexed { words: true, vector: false, graph: false };
    KindDecl { indexed, ..KindDecl::new(NOTE_KIND, core_rows::memory::TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) }) }
}

fn declaration() -> Declaration {
    let mut d = Declaration::new(DIARY, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let (form, keep) = (Name::new("diary.form"), Name::new("diary.keep"));
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    d.kinds = vec![page_kind(), note_kind(), recalled_kind(), remark_kind()];
    let write = |verb: Name| VerbDecl::write(verb.clone(), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb }, std::slice::from_ref(&keep));
    d.verbs = vec![write(PUT), write(DROP), write(NOTE), write(RECALL), write(REMARK), write(SHELVE), write(UNSHELVE), VerbDecl::read(PEEK, form.clone(), form)];
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(powers::WORK);
    d
}

fn page_key() -> RowKey {
    core_memory::shapes::entity_key(page())
}

fn page() -> EntityId {
    core_memory::entity_id(&PAGE, b"a-diary")
}

/// What `diary.peek` gives back: the page's row by `View::get`, its words by the text door, and what the shared index
/// tells the reader: the hits of a search for the page's words (each key with its score's exact bits), the entities
/// the reader counts, and the index entries its view gives.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Peek {
    get: bool,
    read_at: Option<String>,
    hits: Vec<(Vec<u8>, u32)>,
    count: usize,
    entries: usize,
    /// The texts of the records the reader is given.
    records: Vec<String>,
    /// The values of the claims the reader is given.
    claims: Vec<String>,
}

impl Peek {
    /// The page as the peek reads it: its row, and its words.
    fn page(&self) -> (bool, Option<&str>) {
        (self.get, self.read_at.as_deref())
    }
}

struct DiaryBody;

impl CompiledBody for DiaryBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        let writer = WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at };
        if *name == PUT {
            let new = NewEntity { origin: b"a-diary".to_vec(), place: cx.place, label: "a page".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(WORDS.into()), source: Source::UserStated, written_from: Vec::new() };
            let (_, batch) = memory.put_entity(view, &page_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        if *name == NOTE {
            let new = NewEntity { origin: cx.actor.id.to_stored().to_vec(), place: cx.place, label: "a note".into(), fields: Default::default(), level: core_rows::scope::level::PRIVATE, document: Some(OPEN_WORDS.into()), source: Source::UserStated, written_from: Vec::new() };
            let (_, batch) = memory.put_entity(view, &note_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        if *name == RECALL {
            let new = core_rows::memory::NewRecord {
                place: cx.place,
                text: WORDS.into(),
                fields: Default::default(),
                source: Source::UserStated,
                level: core_rows::scope::level::PRIVATE,
                written_from: vec![page_key()],
                origin: b"a-recall".to_vec(),
                occurred: None,
            };
            let (_, batch) = memory.put_record(view, &recalled_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        if *name == REMARK {
            let new = core_rows::memory::NewClaim { subject: page(), predicate: REMARK, value: WORDS.into(), holds: core_rows::scope::Window::ALWAYS, place: cx.place, source: Source::UserStated, stake: core_rows::memory::Stake::Ordinary, level: core_rows::scope::level::PRIVATE, written_from: Vec::new(), origin: b"a-remark".to_vec() };
            let (_, batch) = memory.state_claim(view, &remark_kind(), &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        if *name == SHELVE {
            return Ok(Answer { batch: memory.archive(view, &writer, &page_key())?, ..Answer::default() });
        }
        if *name == UNSHELVE {
            return Ok(Answer { batch: memory.restore(view, &writer, &page_key())?, ..Answer::default() });
        }
        if *name == DROP {
            return Ok(Answer { batch: memory.delete_own_kind(view, &writer, &page_key())?, ..Answer::default() });
        }
        let query = core_rows::memory::Query { words: Some("harbour".into()), limit: 10, ..Default::default() };
        let hits = memory.plain_search(view, &query).into_iter().map(|found| (found.hit.row.key.clone(), found.hit.score.to_bits())).collect();
        let count = memory.read_rows(view, &core_rows::memory::TABLE_ENTITY, &core_rows::memory::Filter::default(), 0).len();
        let entries = view.scan(&core_memory::index::TABLE_ROW, b"").len();
        let records = memory.read_rows(view, &core_rows::memory::TABLE_RECORD, &core_rows::memory::Filter::default(), 0).into_iter().filter_map(|seen| seen.row.body::<core_rows::memory::RecordBody>().map(|b| b.text)).collect();
        let claims = memory.read_rows(view, &core_rows::memory::TABLE_CLAIM, &core_rows::memory::Filter::default(), 0).into_iter().filter_map(|seen| seen.row.body::<core_rows::memory::ClaimBody>().map(|b| b.value)).collect();
        let peek = Peek { get: view.get(&page_key()).is_some(), read_at: memory.read_at(view, DocumentId::head(page()), None).map(|read| read.text), hits, count, entries, records, claims };
        Ok(Answer { output: postcard::to_allocvec(&peek).expect("a peek encodes"), ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn with_diary(a: &mut OpenArgs) {
    a.compiled = vec![declaration()];
    a.bodies = vec![Arc::new(DiaryBody)];
}

/// A member, invited by a link and accepted on its own device's proof, with the member role at home.
struct Member {
    person: PersonId,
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
    let role = crate::core_body::part_b::grant::RoleArgs { holder: core_decls::grant::Holder::person(invited.person), role: core_decls::grant::roles::MEMBER, reach: Reach::At(home()) };
    done(call(gate, &format!("member role for {label}"), "grant.give_role", &role, home(), at(ms + 20)));
    Member { person: invited.person, device, key }
}

/// The Owner adds the diary's verbs to the member role.
fn member_role_with_the_diary(gate: &mut Gate, ms: u64) {
    let view = gate.store.snapshot();
    let in_force = core_setting::value_in_force(&view, &gate.tables.keys, &core_grant::KEY_ROLE_TABLE, &core_setting::ReadAt::vault()).expect("the role table reads").value;
    let Value::Map(mut roles) = in_force else { panic!("the role table is a map") };
    let Some(Value::List(member)) = roles.get_mut(core_decls::grant::roles::MEMBER.as_str()) else { panic!("a member row") };
    member.extend([PUT, PEEK, DROP, NOTE, RECALL, REMARK, SHELVE, UNSHELVE].map(Value::Name));
    let wider = core_decls::setting::SlotValue { key: core_grant::KEY_ROLE_TABLE, place: core_setting::SettingPlace::Vault, value: Value::Map(roles) };
    done(call(gate, "member role with the diary", "setting.set", &wider, vault_place(), at(ms)));
}

fn as_member(gate: &mut Gate, m: &Member, name: &str, verb: &Name, ms: u64) -> CallAnswer {
    call_signed_at(gate, &m.device, &m.key, name, verb, ActInput::default(), home(), at(ms))
}

fn peek(gate: &mut Gate, m: &Member, name: &str, ms: u64) -> Peek {
    postcard::from_bytes(&done(as_member(gate, m, name, &PEEK, ms)).0).expect("a peek")
}

/// Machine 1 (the Owner's, rooted) with the diary, members A and B at home; machine 2 joined with a Grant on the whole
/// vault, holding a full copy; B writes its own open note, and the two are in step; then A writes its held page on
/// machine 1, which machine 2 has not received. `b_sees_one` and `b_sees_two` are what B's peek gives on each machine
/// before A's page: what it must still give after it, hits, scores and counts to the bit.
struct TwoMachines {
    one: Gate,
    two: Joined,
    a: Member,
    b: Member,
    b_sees_one: Peek,
    b_sees_two: Peek,
    #[allow(dead_code)]
    folders: Folders,
}

fn install_the_diary(one: &mut Gate, ms: u64) {
    let frame = ActInput { args: declaration().encode(), ..ActInput::default() };
    done(call_framed(one, "install diary", &Name::new("pack.install"), frame, vault_place(), at(ms)));
    member_role_with_the_diary(one, ms + 20);
    one.tick(at(ms + 50), crate::tick::TickBudget::default());
}

impl TwoMachines {
    fn new() -> TwoMachines {
        TwoMachines::opened(true)
    }

    fn opened(install_first: bool) -> TwoMachines {
        let folders = Folders::new();
        let mut one = opened(open_with(&folders, Start::OwnersKey, at(1_000), with_diary));
        let a = invite_member(&mut one, "member-a", 1_200);
        let b = invite_member(&mut one, "member-b", 1_300);
        if install_first {
            install_the_diary(&mut one, 1_500);
        }
        let joining = Folders::new();
        let ks = Keystore::open(&joining.keys()).expect("the joining machine's keystore");
        let mut join_args = args(StoreAt::Folder(joining.store()), ks, Start::Joining, at(2_900));
        if install_first {
            with_diary(&mut join_args);
        }
        let mut two = Joined { gate: opened(Gate::open(join_args)), folders: joining };
        let answer = yours(&one);
        let m = pair_through_the_entries(&mut one, &mut two.gate, answer, Reach::Vault, 3_000);
        done(set_residence(&mut one, m, ResidenceLevel::FullCopy, 3_100));
        in_step(&mut one, &mut two.gate, 3_200);
        two.gate.tick(at(3_300), crate::tick::TickBudget::default());
        if !install_first {
            install_the_diary(&mut one, 3_400);
            let mut both = TwoMachines { one, two, a, b, b_sees_one: Peek::default(), b_sees_two: Peek::default(), folders };
            done(as_member(&mut both.one, &both.a, "A writes its page", &PUT, 4_000));
            return both;
        }
        done(as_member(&mut one, &b, "B writes its open note", &NOTE, 3_400));
        in_step(&mut one, &mut two.gate, 3_500);
        let b_sees_one = peek(&mut one, &b, "B peeks on machine 1 before the page", 3_600);
        let b_sees_two = peek(&mut two.gate, &b, "B peeks on machine 2 before the page", 3_610);
        assert!(!b_sees_two.hits.is_empty() && b_sees_two.count > 0, "B's own note is a hit and a count on machine 2: {b_sees_two:?}");
        let mut both = TwoMachines { one, two, a, b, b_sees_one, b_sees_two, folders };
        done(as_member(&mut both.one, &both.a, "A writes its page", &PUT, 4_000));
        assert_eq!(peek(&mut both.one, &both.a, "A reads on machine 1", 4_010).read_at.as_deref(), Some(WORDS), "the writer reads its page on machine 1");
        assert!(both.two.gate.store.snapshot().get(&page_key()).is_none(), "machine 2 has not received the page");
        both
    }

    /// Machine 1's units for machine 2 now, decoded.
    fn units_for_two(&self, ms: u64) -> Vec<Unit> {
        let two = MachineId(self.two.gate.machine);
        self.one.units_for(two, at(ms)).iter().map(|u| core_replica::decode(u).expect("a unit decodes")).collect()
    }

    /// Machine 2 takes in `units` from machine 1, as they are.
    fn two_receives(&mut self, units: &[Unit], ms: u64) -> crate::receive::ReceiveReport {
        let one = MachineId(self.one.machine);
        self.two.gate.receive(one, units.iter().map(core_replica::encode).collect(), at(ms))
    }

    fn b_on_two(&mut self, ms: u64) -> Peek {
        peek(&mut self.two.gate, &self.b, "B peeks on machine 2", ms)
    }

    fn a_on_two(&mut self, ms: u64) -> Peek {
        peek(&mut self.two.gate, &self.a, "A reads on machine 2", ms)
    }

    /// Every holders list machine 2 holds, as (the row it is about, its holders).
    fn lists_on_two(&self) -> Vec<(RowKey, Holders)> {
        lists_on(&self.two.gate)
    }

    /// The Owner erases `key` on machine 1: the held erase, his confirm, and the tick that runs it.
    fn owner_erases_on_one(&mut self, key: &RowKey, place: core_rows::scope::Place, ms: u64) {
        let CallAnswer::Held { receipt, .. } = call(&mut self.one, "the Owner erases", "memory.erase", key, place, at(ms)) else { panic!("an erase waits for the Owner's own confirm") };
        let (row, _) = crate::call::read_held(&self.one.store.snapshot(), &crate::judge::held_of(receipt.call)).expect("the held erase is a row");
        let go = crate::core_body::part_b::checkin::AnswerArgs { ask: row.ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: row.effect };
        done(call(&mut self.one, "the Owner confirms the erase", "checkin.answer", &go, vault_place(), at(ms + 100)));
        self.one.tick(at(ms + 90_000_000), crate::tick::TickBudget::default());
    }
}

fn lists_on(gate: &Gate) -> Vec<(RowKey, Holders)> {
    let view = gate.store.snapshot();
    view.scan(&TABLE_HOLDERS, b"")
        .into_iter()
        .filter_map(|(key, row)| Some((core_memory::row_of_holders_key(&RowKey::new(TABLE_HOLDERS, key))?, row.body::<Holders>()?)))
        .collect()
}

/// A unit's own row's key, for a row unit and a mark unit (the mark's row key).
fn key_of(unit: &Unit) -> Option<&RowKey> {
    match unit {
        Unit::Row(c) => Some(&c.key),
        Unit::DeleteMark(m) | Unit::EraseMark(m) => Some(&m.key),
        Unit::Catalogue(c) => Some(&c.key),
        Unit::Act(_) => None,
    }
}

/// (d) A delete of the held page by its writer, then an erase of it by the Owner, each arriving on machine 2 alone:
/// does the list go with the row?
#[test]
fn a_delete_and_an_erase_of_the_held_page_arriving_on_machine_2_take_its_list() {
    let mut both = TwoMachines::new();
    in_step(&mut both.one, &mut both.two.gate, 5_000);
    let list = core_memory::holders_key(&page_key());
    assert!(both.two.gate.store.snapshot().get(&list).is_some(), "machine 2 holds the page's list");
    done(as_member(&mut both.one, &both.a, "A deletes its page", &DROP, 6_000));
    let marks: Vec<Unit> = both.units_for_two(6_100).into_iter().filter(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_))).collect();
    let report = both.two_receives(&marks, 6_200);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(both.two.gate.store.snapshot().get(&page_key()).is_none(), "the delete took the page on machine 2");
    assert!(both.two.gate.store.snapshot().get(&list).is_none(), "and its list with it");
    both.owner_erases_on_one(&page_key(), home(), 7_000);
    let marks: Vec<Unit> = both.units_for_two(90_010_000).into_iter().filter(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_))).collect();
    let report = both.two_receives(&marks, 90_010_100);
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    assert!(both.two.gate.store.snapshot().get(&list).is_none(), "the erase leaves no list on machine 2");
    assert_eq!(lists_on(&both.two.gate).len(), 0, "machine 2 holds no holders list at all");
}

/// The unit of the row at `key` among machine 1's units for machine 2, with every holders row beside it replaced by
/// `list` (a sender that forges or changes the list).
fn unit_with_list(units: &[Unit], key: &RowKey, list: Option<(RowKey, Row)>) -> Unit {
    let Some(Unit::Row(c)) = units.iter().find(|u| matches!(u, Unit::Row(c) if c.key == *key)) else { panic!("machine 1 sends the row at {key:?}") };
    let with = c.with.iter().filter(|(k, _)| k.table != TABLE_HOLDERS).cloned().chain(list).collect();
    Unit::Row(CarriedRow::new(c.key.clone(), c.row.clone(), c.merge, with).using(c.uses.clone()))
}

/// A holders row for the row at `key`: `named`, at `place`, under `stamp`.
fn forged_list(key: &RowKey, named: Vec<Holder>, place: core_rows::scope::Place, stamp: core_rows::store::Stamp) -> (RowKey, Row) {
    (core_memory::holders_key(key), Row::new(core_rows::memory::KIND_HOLDERS, place, stamp, core_memory::stored::bytes(&Holders { named })))
}

/// Piece 2 of the mend: machine 2 takes a holders list only as Memory's move makes it. Each forged list below rides
/// beside its row in that row's unit and is refused by word, and machine 2 holds what it held: a list that names B
/// (under A's stamp, and under B's own beside A's birth write), a list beside B's open note (a kind that is not held),
/// the true list at another place, and a later list that drops A, whose erase does not stand here.
#[test]
fn a_holders_list_that_memorys_move_does_not_make_is_refused_on_machine_2() {
    let mut both = TwoMachines::new();
    let units = both.units_for_two(5_000);
    let true_list = both.one.store.snapshot().get(&core_memory::holders_key(&page_key())).expect("machine 1 holds the page's list");
    let page_row = both.one.store.snapshot().get(&page_key()).expect("the page");
    let (a, b) = (Holder::Person(both.a.person.0), Holder::Person(both.b.person.0));
    let elsewhere = vault_place();
    assert_ne!(elsewhere, true_list.place, "the vault's place is not the page's");
    let later = core_rows::store::Stamp { when: core_rows::scope::Moment(true_list.stamp.when.0 + 1_000), ..true_list.stamp };
    let note = units.iter().find_map(|u| match u {
        Unit::Row(c) if c.row.kind == NOTE_KIND => Some((c.key.clone(), c.row.clone())),
        _ => None,
    });
    let (note_key, note_row) = note.expect("machine 1 sends B's note");
    let forged = [
        ("names B under A's stamp", unit_with_list(&units, &page_key(), Some(forged_list(&page_key(), vec![b.clone()], true_list.place, true_list.stamp)))),
        ("names B under B's stamp", unit_with_list(&units, &page_key(), Some(forged_list(&page_key(), vec![b.clone()], true_list.place, core_rows::store::Stamp { who: both.b.person.0, ..page_row.stamp })))),
        ("beside a row whose kind is not held", unit_with_list(&units, &note_key, Some(forged_list(&note_key, vec![b.clone()], note_row.place, note_row.stamp)))),
        ("at another place", unit_with_list(&units, &page_key(), Some(forged_list(&page_key(), vec![a.clone()], elsewhere, true_list.stamp)))),
    ];
    for (what, unit) in &forged {
        let report = both.two_receives(std::slice::from_ref(unit), 5_100);
        let words: Vec<Name> = report.refused.iter().map(|r| r.word.clone()).collect();
        assert_eq!(words, [core_replica::words::HOLDERS_NOT_AS_MEMORY_MADE], "a list that {what} is refused by word");
        assert_eq!(both.lists_on_two(), Vec::new(), "no list stands on machine 2 after a list that {what}");
    }
    in_step(&mut both.one, &mut both.two.gate, 5_200);
    let held = both.lists_on_two();
    let drops_a = unit_with_list(&units, &page_key(), Some(forged_list(&page_key(), Vec::new(), true_list.place, later)));
    let report = both.two_receives(&[drops_a], 5_300);
    let words: Vec<Name> = report.refused.iter().map(|r| r.word.clone()).collect();
    assert_eq!(words, [core_replica::words::HOLDERS_NOT_AS_MEMORY_MADE], "a later list that drops A, whose erase does not stand here, is refused");
    assert_eq!(both.lists_on_two(), held, "machine 2 keeps the list it held");
    assert_eq!((both.b_on_two(5_400), both.a_on_two(5_410).page()), (both.b_sees_two.clone(), (true, Some(WORDS))), "B is given nothing and A reads on machine 2");
}
