use super::bench::{Folders, home, with_pack, done_as};
use super::item_04_machines::bench_b::{Joined, in_step, pair_through_the_entries, set_residence, yours};
use crate::g1::{at, call, done};
use crate::open::{Start, vault_place};
use crate::{CallAnswer, Gate};
use core_base::register::Name;
use core_decls::grant::powers;
use crate::g1::{invite_member, extend_member_role, install_pack};
use crate::laboratory::{Device as Member, Pack, call_on_at, declared, human_writer, pack_of, says, text_kind, writes};
use core_grant::Reach;
use core_machine::{MachineId, ResidenceLevel};
use core_memory::Body;
use core_pack_api::{Answer, Declaration};
use core_replica::{CarriedRow, Unit};
use core_rows::document::DocumentId;
use core_rows::memory::{EntityId, Holder, Holders, TABLE_HOLDERS};
use core_rows::store::{ReaderRule, Row, RowKey, View};
use serde::{Deserialize, Serialize};

const DIARY: Name = Name::new("diary");
const PAGE: Name = Name::new("diary.page");
const PUT: Name = Name::new("diary.put");
const PEEK: Name = Name::new("diary.peek");
const NOTE: Name = Name::new("diary.note");
const NOTE_KIND: Name = Name::new("diary.open_note");
const DROP: Name = Name::new("diary.drop");
const WORDS: &str = "a private line about the harbour";
const OPEN_WORDS: &str = "an open line about the harbour";

fn declaration() -> Declaration {
    let mut d = declared(DIARY, &[PEEK]);
    d.kinds = vec![text_kind(PAGE).read_by(ReaderRule::Holders), text_kind(NOTE_KIND)];
    d.verbs.extend([PUT, DROP, NOTE].map(|verb| writes(&DIARY, &verb)));
    d.grant_asked.powers.extend([powers::READ, powers::WORK]);
    d
}

fn page_key() -> RowKey {
    core_memory::shapes::entity_key(page())
}

fn page() -> EntityId {
    core_memory::entity_id(&PAGE, b"a-diary")
}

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

fn diary() -> Pack {
    pack_of(declaration(), |run| {
        let (cx, view, core) = (run.cx, run.view, run.core);
        let memory = core.memory();
        let writer = human_writer(cx);
        if *run.verb == PUT || *run.verb == NOTE {
            let (kind, origin, label, text) = if *run.verb == PUT {
                (text_kind(PAGE).read_by(ReaderRule::Holders), b"a-diary".to_vec(), "a page", WORDS)
            } else {
                (text_kind(NOTE_KIND), cx.actor.id.to_stored().to_vec(), "a note", OPEN_WORDS)
            };
            let new = run.entity(origin, label, Some(text.into()));
            let (_, batch) = memory.put_entity(view, &kind, &writer, new)?;
            return Ok(Answer { batch, ..Answer::default() });
        }
        if *run.verb == DROP {
            return Ok(Answer { batch: memory.delete_own_kind(view, &writer, &page_key())?, ..Answer::default() });
        }
        assert_eq!(run.verb, &PEEK);
        let query = core_rows::memory::Query { words: Some("harbour".into()), limit: 10, ..Default::default() };
        let hits = memory.plain_search(view, &query).into_iter().map(|found| (found.hit.row.key.clone(), found.hit.score.to_bits())).collect();
        let count = memory.read_rows(view, &core_rows::memory::TABLE_ENTITY, &core_rows::memory::Filter::default(), 0).len();
        let entries = view.scan(&core_memory::index::TABLE_ROW, b"").len();
        let records = memory.read_rows(view, &core_rows::memory::TABLE_RECORD, &core_rows::memory::Filter::default(), 0).into_iter().filter_map(|seen| seen.row.body::<core_rows::memory::RecordBody>().map(|b| b.text)).collect();
        let claims = memory.read_rows(view, &core_rows::memory::TABLE_CLAIM, &core_rows::memory::Filter::default(), 0).into_iter().filter_map(|seen| seen.row.body::<core_rows::memory::ClaimBody>().map(|b| b.value)).collect();
        let peek = Peek { get: view.get(&page_key()).is_some(), read_at: memory.read_at(view, DocumentId::head(page()), None).map(|read| read.text), hits, count, entries, records, claims };
        Ok(says(&peek))
    })
}

fn peek(gate: &mut Gate, who: &Member, ms: u64) -> Peek {
    done_as(call_on_at(gate, who, PEEK, &(), home(), ms))
}

struct TwoMachines {
    one: Gate,
    two: Joined,
    a: Member,
    b: Member,
    b_sees_two: Peek,
    _folders: Folders,
}

impl TwoMachines {
    fn new() -> TwoMachines {
        let folders = Folders::new();
        let mut one = with_pack(&folders, Start::OwnersKey, diary(), at(1_000));
        let a = invite_member(&mut one, "member-a", home(), 1_200);
        let b = invite_member(&mut one, "member-b", home(), 1_300);
        install_pack(&mut one, &declaration(), 1_500);
        extend_member_role(&mut one, &[PUT, PEEK, DROP, NOTE], 1_520);
        one.tick(at(1_550), crate::tick::TickBudget::default());
        let joining = Folders::new();
        let gate = with_pack(&joining, Start::Joining, diary(), at(2_900));
        let mut two = Joined { gate, _folders: joining };
        let answer = yours(&one);
        let m = pair_through_the_entries(&mut one, &mut two.gate, answer, Reach::Vault, 3_000);
        done(set_residence(&mut one, m, ResidenceLevel::FullCopy, 3_100));
        in_step(&mut one, &mut two.gate, 3_200);
        two.gate.tick(at(3_300), crate::tick::TickBudget::default());
        done(call_on_at(&mut one, &b, NOTE, &(), home(), 3_400));
        in_step(&mut one, &mut two.gate, 3_500);

        let b_sees_two = peek(&mut two.gate, &b, 3_610);
        assert!(!b_sees_two.hits.is_empty() && b_sees_two.count > 0, "B's own note is a hit and a count on machine 2: {b_sees_two:?}");
        let mut both = TwoMachines { one, two, a, b, b_sees_two, _folders: folders };
        done(call_on_at(&mut both.one, &both.a, PUT, &(), home(), 4_000));
        assert_eq!(peek(&mut both.one, &both.a, 4_010).read_at.as_deref(), Some(WORDS), "the writer reads its page on machine 1");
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
        peek(&mut self.two.gate, &self.b, ms)
    }

    fn a_on_two(&mut self, ms: u64) -> Peek {
        peek(&mut self.two.gate, &self.a, ms)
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
        .map(|(key, row)| {
            let named = core_memory::row_of_holders_key(&RowKey::new(TABLE_HOLDERS, key)).expect("holder key");
            (named, row.body::<Holders>().expect("holders"))
        })
        .collect()
}

#[test]
fn a_delete_and_an_erase_of_the_held_page_arriving_on_machine_2_take_its_list() {
    let mut both = TwoMachines::new();
    in_step(&mut both.one, &mut both.two.gate, 5_000);
    let list = core_memory::holders_key(&page_key());
    assert!(both.two.gate.store.snapshot().get(&list).is_some(), "machine 2 holds the page's list");
    let apply_marks = |both: &mut TwoMachines, ms| {
        let marks: Vec<_> = both.units_for_two(ms).into_iter()
            .filter(|u| matches!(u, Unit::DeleteMark(_) | Unit::EraseMark(_))).collect();
        let report = both.two_receives(&marks, ms + 100);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        let rows = both.two.gate.store.snapshot();
        assert!(rows.get(&page_key()).is_none());
        assert!(rows.get(&list).is_none());
    };
    done(call_on_at(&mut both.one, &both.a, DROP, &(), home(), 6_000));
    apply_marks(&mut both, 6_100);
    both.owner_erases_on_one(&page_key(), home(), 7_000);
    apply_marks(&mut both, 90_010_000);
    assert_eq!(lists_on(&both.two.gate).len(), 0, "machine 2 holds no holders list at all");
}

fn unit_with_list(units: &[Unit], key: &RowKey, list: Option<(RowKey, Row)>) -> Unit {
    let Some(Unit::Row(c)) = units.iter().find(|u| matches!(u, Unit::Row(c) if c.key == *key)) else { panic!("machine 1 sends the row at {key:?}") };
    let with = c.with.iter().filter(|(k, _)| k.table != TABLE_HOLDERS).cloned().chain(list).collect();
    Unit::Row(CarriedRow::new(c.key.clone(), c.row.clone(), c.merge, with).using(c.uses.clone()))
}

fn forged_list(key: &RowKey, named: Vec<Holder>, place: core_rows::scope::Place, stamp: core_rows::store::Stamp) -> (RowKey, Row) {
    (core_memory::holders_key(key), Row::new(core_rows::memory::KIND_HOLDERS, place, stamp, core_memory::stored::bytes(&Holders { named })))
}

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
