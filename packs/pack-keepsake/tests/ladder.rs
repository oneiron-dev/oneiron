//! Archive and restore move one bit of a kept model and undo each other. Delete takes the model
//! with every part, one way. A watch between the pack and the real core sees what each act asks.

mod support;

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting;
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt, ReceiptEnd};
use core_grant::Reach;
use core_memory::lineage::lineage_of;
use core_memory::marks::{Mark, mark_of};
use core_memory::words::NOT_SHOWN;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, SourcesOf, SourcesSeen,
    TABLE_ENTITY, WriteContext, Writer,
};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expectation, Expected, KindDecl, Row, RowKey, View, Want,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint,
    InnerCall, Pin, PortAnswer, PortCall,
};
use pack_keepsake::custody::{draft_key, kept_key};
use pack_keepsake::forms::{
    Base, CopyReply, ListReply, PlaceArgs, ReadReply, Reply, ReplyState, Stated, WhichArgs,
};
use pack_keepsake::{
    NO_DELETE, PACK, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, body, declaration, kinds, verbs,
    words,
};
use proofs_host::calling_pack::{self, Called};
use proofs_host::{Build, LetIn, Vault, decode, done, host_account, refused};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use support::{decision, gguf_v3, proposal, require_yes};

const LADDER: [Name; 3] = [verbs::ARCHIVE, verbs::RESTORE, verbs::DELETE];

/// What the pack asked the core to do.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Stage,
    Open(RowKey),
    /// A row to put, and the sources named for it.
    Put(RowKey, Vec<RowKey>),
    Delete(RowKey),
    /// A move no keepsake verb makes.
    Other(&'static str),
}

#[derive(Default)]
struct Log {
    asked: Vec<Asked>,
    /// The batch of the last answer.
    batch: Batch,
    /// Told to the pack in place of what the core says of a row's sources.
    sources: Option<(Option<SourcesSeen>, Option<SourcesOf>)>,
    /// Leaves the archive bit out of every root put, as the pack did before it had one.
    no_bit: bool,
    /// The core answers a delete as one whose whole reach it cannot take.
    short_reach: bool,
}

/// The real body, over the real core, with a log between the two.
#[derive(Clone, Default)]
struct Watch(Arc<Mutex<Log>>);

impl Watch {
    fn take(&self) -> (Vec<Asked>, Batch) {
        let mut log = self.0.lock().unwrap();
        (
            std::mem::take(&mut log.asked),
            std::mem::take(&mut log.batch),
        )
    }

    fn tell(&self, sources: Option<(Option<SourcesSeen>, Option<SourcesOf>)>) {
        self.0.lock().unwrap().sources = sources;
    }
}

impl CompiledBody for Watch {
    fn pin(&self) -> Pin {
        body().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mut answer = body().call(name, cx, view, input, &Watched { core, log: &self.0 })?;
        let mut log = self.0.lock().unwrap();
        if log.no_bit {
            for want in &mut answer.batch.wants {
                if let Want::Put(draft) = want
                    && draft.kind == kinds::KEPT
                {
                    draft.body = without_bit(&draft.body);
                }
            }
        }
        log.batch = answer.batch.clone();
        Ok(answer)
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(name, cx, view, point)
    }
}

struct Watched<'a> {
    core: &'a dyn CoreCalls,
    log: &'a Mutex<Log>,
}

impl Watched<'_> {
    fn note(&self, asked: Asked) {
        self.log.lock().unwrap().asked.push(asked);
    }
}

impl CoreCalls for Watched<'_> {
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.note(Asked::Other("call_verb"));
        self.core.call_verb(verb, input)
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.note(Asked::Other("call_port"));
        self.core.call_port(call, request, bound)
    }

    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(call)
    }

    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        self.core.act_random()
    }

    fn called_by_a_body(&self) -> bool {
        self.core.called_by_a_body()
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.note(Asked::Stage);
        self.core.stage_blob(bytes)
    }

    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.note(Asked::Open(row.clone()));
        self.core.read_blob(view, row, hash, range)
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

impl MemoryCalls for Watched<'_> {
    fn put_record(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.note(Asked::Other("put_record"));
        self.core.memory().put_record(view, kind, cx, new)
    }

    fn archive(&self, view: &dyn View, cx: &WriteContext, key: &RowKey) -> Result<Batch, Refusal> {
        self.note(Asked::Other("archive"));
        self.core.memory().archive(view, cx, key)
    }

    fn put_table_row(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        cx: &WriteContext,
        row: Draft,
        written_from: &[RowKey],
    ) -> Result<Batch, Refusal> {
        assert_eq!(Some(cx.writer), self.core.memory().writer());
        self.note(Asked::Put(row.key.clone(), written_from.to_vec()));
        self.core
            .memory()
            .put_table_row(view, kind, cx, row, written_from)
    }

    fn delete_own_kind(
        &self,
        view: &dyn View,
        cx: &WriteContext,
        key: &RowKey,
    ) -> Result<Batch, Refusal> {
        assert_eq!(Some(cx.writer), self.core.memory().writer());
        self.note(Asked::Delete(key.clone()));
        if self.log.lock().unwrap().short_reach {
            return Err(Refusal::new(NOT_SHOWN, "a part is not shown"));
        }
        self.core.memory().delete_own_kind(view, cx, key)
    }

    fn writer(&self) -> Option<Writer> {
        self.core.memory().writer()
    }

    fn sources_seen(&self, view: &dyn View, row: &RowKey) -> Option<SourcesSeen> {
        match &self.log.lock().unwrap().sources {
            Some((seen, _)) if row.table == kinds::KEPT => *seen,
            _ => self.core.memory().sources_seen(view, row),
        }
    }

    fn sources_of(&self, view: &dyn View, row: &RowKey) -> Option<SourcesOf> {
        match &self.log.lock().unwrap().sources {
            Some((_, named)) if row.table == kinds::KEPT => named.clone(),
            _ => self.core.memory().sources_of(view, row),
        }
    }

    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.core.memory().read_row(view, key)
    }

    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        self.core.memory().read_rows(view, table, filter, limit)
    }

    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        self.core.memory().plain_search(view, query)
    }
}

fn home() -> Place {
    core_vault::log::log_place()
}

fn test_id(label: &str) -> Id {
    Id::of(Purpose::new("keepsake.ladder_test"), &[label.as_bytes()])
}

fn open() -> (Vault, Watch) {
    let watch = Watch::default();
    let mut vault = Vault::open(Build::default().with_pack(declaration(), watch.clone()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    (vault, watch)
}

fn set(vault: &mut Vault, key: Name, value: bool) {
    let answer = vault.set(None, key, Value::Bool(value));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn switch(vault: &mut Vault, verb: &'static str) {
    let verb = Name::new(verb);
    done(vault.owner_answer(verb.clone(), &PACK, home()), &verb);
}

fn person(who: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, who)
}

/// A dedicated room, and one member of it who is shown its rows from the start and no one's
/// own row, since those are kept at home.
fn room_with(vault: &mut Vault, label: &str) -> (Place, LetIn) {
    let room = Place {
        relationship: Axis::One(test_id("room")),
        ..home()
    };
    let frame = |args: Vec<u8>| ActInput {
        place: Some(room),
        args,
        ..ActInput::default()
    };
    let nothing = frame(postcard::to_allocvec(&Nothing).unwrap());
    let made = vault.owner_frame(scope::MAKE_ROOM, nothing, room);
    let made: Id = decode(&done(made, &scope::MAKE_ROOM).0);
    let member = vault.let_in(label, Some(room));
    let add = RoomAdd {
        room: made,
        who: member.person.0,
        history: History::Full,
        role: None,
    };
    let add = frame(postcard::to_allocvec(&add).unwrap());
    let added = vault.owner_frame(scope::ADD_TO_ROOM, add, room);
    vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    (room, member)
}

fn propose(vault: &mut Vault, name: &str, parents: Vec<Id>, file: &[u8], place: Place) -> Reply {
    let mut args = proposal(name, parents, file.to_vec());
    args.stated = Some(Stated {
        base: Base::FromScratch,
        recipe: "stated-recipe".into(),
        training_settings: String::new(),
        trainer_revision: String::new(),
        seed: Some(0),
        ran_on: String::new(),
    });
    vault.owner(verbs::PROPOSE, &args, place)
}

fn keep(vault: &mut Vault, name: &str, parents: Vec<Id>, file: &[u8], place: Place) -> Id {
    let kept = propose(vault, name, parents, file, place);
    assert_eq!(kept.state, ReplyState::Kept);
    kept.id
}

fn vote(
    vault: &mut Vault,
    who: &LetIn,
    verb: Name,
    id: Id,
    text: &str,
    place: Place,
) -> ReplyState {
    let answer = vault.call_as(&who.key, verb.clone(), &decision(id, text), place);
    decode::<Reply>(&done(answer, &verb).0).state
}

fn read(vault: &mut Vault, id: Id, place: Place) -> ReadReply {
    vault.owner(verbs::READ, &WhichArgs { id }, place)
}

fn listed(vault: &mut Vault, archived: bool, place: Place) -> Vec<Id> {
    let list: ListReply = vault.owner(verbs::LIST, &PlaceArgs { archived }, place);
    list.items.iter().map(|item| item.id).collect()
}

/// One of the three verbs, which is done: for the Owner, or for the person named.
fn run(vault: &mut Vault, who: Option<&LetIn>, verb: &Name, id: Id, place: Place) -> Receipt {
    let which = WhichArgs { id };
    let answer = match who {
        Some(who) => vault.call_as(&who.key, verb.clone(), &which, place),
        None => vault.owner_answer(verb.clone(), &which, place),
    };
    let (output, receipt) = done(answer, verb);
    assert_eq!(output, postcard::to_allocvec(&which).unwrap());
    assert_eq!((receipt.end, receipt.place), (ReceiptEnd::Applied, place));
    receipt
}

/// One of the three verbs, which is refused to the Owner.
fn refuse(vault: &mut Vault, verb: &Name, id: Id, place: Place) -> Refusal {
    refused(vault.owner_answer(verb.clone(), &WhichArgs { id }, place))
}

fn row(vault: &mut Vault, key: &RowKey) -> Option<Row> {
    vault.host().gate().store_snapshot().get(key)
}

fn root(vault: &mut Vault, id: Id) -> Row {
    row(vault, &kept_key(id)).expect("the model is kept")
}

/// Every part of the model: its links and the later answers.
fn parts(vault: &mut Vault, id: Id) -> BTreeMap<RowKey, Row> {
    let mut prefix = id.to_stored().to_vec();
    prefix.push(b'/');
    let snap = vault.host().gate().store_snapshot();
    snap.scan(&kinds::DECISION, &prefix)
        .into_iter()
        .map(|(key, row)| (RowKey::new(kinds::DECISION, key), row))
        .collect()
}

fn link(id: Id, slot: u64) -> RowKey {
    let mut key = id.to_stored().to_vec();
    key.extend_from_slice(b"/p/");
    key.extend_from_slice(&slot.to_be_bytes());
    RowKey::new(kinds::DECISION, key)
}

fn sources(vault: &mut Vault, id: Id) -> BTreeSet<RowKey> {
    lineage_of(&vault.host().gate().store_snapshot(), &kept_key(id))
        .map(|lineage| lineage.written_from)
        .unwrap_or_default()
}

fn check_file(vault: &mut Vault, bytes: &[u8], uses: u64) {
    let hash = BlobHash::of(bytes);
    let on_disk = vault.large_bytes_holding(bytes);
    assert_eq!(on_disk.len(), usize::from(uses != 0), "{on_disk:?}");
    let store = vault.machine.closed_store();
    assert_eq!(store.blob_uses(&hash), uses);
    assert_eq!(
        store.blob(&hash).unwrap().as_deref(),
        (uses != 0).then_some(bytes)
    );
    drop(store);
    vault.reopen();
}

/// The name of the archive bit in a root's stored form, and the bool after it.
const BIT: &[u8] = b"\xa8archived";
const OFF: u8 = 0xc2;
const ON: u8 = 0xc3;

fn bit_at(stored: &[u8]) -> Option<usize> {
    let name = stored.windows(BIT.len()).position(|w| w == BIT)?;
    Some(name + BIT.len())
}

fn is_archived(row: &Row) -> bool {
    match row.body[bit_at(&row.body).expect("the root names its bit")] {
        OFF => false,
        ON => true,
        other => panic!("not a bool: {other:#x}"),
    }
}

/// The same stored root with the bit turned.
fn turned(stored: &[u8]) -> Vec<u8> {
    let mut stored = stored.to_vec();
    let at = bit_at(&stored).expect("the root names its bit");
    stored[at] ^= OFF ^ ON;
    stored
}

/// The same stored root as it was written before the bit: a map with one field fewer.
fn without_bit(stored: &[u8]) -> Vec<u8> {
    let mut stored = stored.to_vec();
    let after = bit_at(&stored).expect("the root names its bit");
    stored.drain(after - BIT.len()..=after);
    stored[1] -= 1;
    stored
}

#[test]
fn each_verb_takes_its_own_grant_and_no_role_gives_one() {
    let (mut vault, _) = open();
    let owner = vault.owner_person().0;
    let member = vault.let_in("Linnet", Some(home()));
    for (mine, label) in LADDER.into_iter().zip(["Sorrel", "Teasel", "Yarrow"]) {
        let holder = vault.let_in(label, Some(home()));
        vault.give(
            Holder::person(holder.person),
            None,
            &[mine.clone()],
            Reach::At(home()),
        );
        let id = keep(&mut vault, label, vec![owner], &gguf_v3(b"own"), home());
        if mine == verbs::RESTORE {
            run(&mut vault, None, &verbs::ARCHIVE, id, home());
        }
        let before = root(&mut vault, id);
        let which = WhichArgs { id };
        for verb in LADDER {
            for who in [&member, &holder] {
                if std::ptr::eq(who, &holder) && verb == mine {
                    continue;
                }
                let denial = refused(vault.call_as(&who.key, verb.clone(), &which, home()));
                assert_eq!(denial.word, Name::new("grant.missing_power"), "{verb}");
            }
        }
        assert_eq!(root(&mut vault, id), before);
        // Whether a person's own delete is asked about first is the Gate's to say, by its class.
        let answer = vault.call_as(&holder.key, mine.clone(), &which, home());
        vault.done_or_confirmed(answer, &mine);
        let after = row(&mut vault, &kept_key(id));
        assert_eq!(
            after.as_ref().map(is_archived),
            (mine != verbs::DELETE).then_some(mine == verbs::ARCHIVE)
        );
    }
}

#[test]
fn a_flip_turns_one_bit_and_a_repeat_writes_nothing() {
    let (mut vault, watch) = open();
    let parent = vault.let_in("Lark", Some(home()));
    let file = gguf_v3(b"one bit");
    let id = keep(&mut vault, "Bit", vec![parent.person.0], &file, home());
    vote(&mut vault, &parent, verbs::YES, id, "gladly", home());
    let kept = root(&mut vault, id);
    assert!(!is_archived(&kept));
    let kept_parts = parts(&mut vault, id);
    assert_eq!(kept_parts.len(), 3);
    let first_read = read(&mut vault, id, home());
    assert!(!first_read.archived && first_read.stated.is_some());

    for (verb, archived) in [(verbs::ARCHIVE, true), (verbs::RESTORE, false)] {
        let before = root(&mut vault, id);
        watch.take();
        let receipt = run(&mut vault, None, &verb, id, home());
        let (asked, batch) = watch.take();
        assert_eq!(asked, [Asked::Put(kept_key(id), vec![])]);
        assert!(batch.uses.is_empty());
        assert!(batch.expects.contains(&Expectation {
            key: kept_key(id),
            is: Expected::Version(before.version()),
        }));
        assert!(receipt.changed.contains(&kept_key(id)));
        let after = root(&mut vault, id);
        assert_eq!(is_archived(&after), archived);
        assert_eq!(after.body, turned(&before.body));
        assert_eq!(
            (&after.kind, after.place, &after.readers),
            (&before.kind, before.place, &before.readers)
        );
        for _ in 0..2 {
            let receipt = run(&mut vault, None, &verb, id, home());
            assert_eq!(watch.take(), (vec![], Batch::new()));
            assert!(!receipt.changed.contains(&kept_key(id)));
            vault.reopen();
            assert_eq!(root(&mut vault, id), after);
        }
        assert_eq!(
            read(&mut vault, id, home()),
            ReadReply {
                archived,
                ..first_read.clone()
            }
        );
        check_file(&mut vault, &file, 1);
    }
    assert_eq!(root(&mut vault, id).body, kept.body);
    assert_eq!(parts(&mut vault, id), kept_parts);
}

#[test]
fn the_list_is_drafts_and_active_or_archived_alone_and_a_draft_takes_no_ladder_verb() {
    let (mut vault, watch) = open();
    let owner = vault.owner_person().0;
    let model = |vault: &mut Vault, name: &str| {
        propose(vault, name, vec![owner], &gguf_v3(name.as_bytes()), home()).id
    };
    let kept: Vec<Id> = ["a", "b", "c", "d", "e"]
        .map(|n| model(&mut vault, n))
        .into();
    require_yes(&mut vault);
    let drafts = [model(&mut vault, "f"), model(&mut vault, "g")];
    set(&mut vault, PARENTS_YES_REQUIRED, false);
    let (away, active) = kept.split_at(3);
    for id in away {
        run(&mut vault, None, &verbs::ARCHIVE, *id, home());
    }
    let sorted = |ids: &[&[Id]]| BTreeSet::from_iter(ids.concat()).into_iter().collect();
    let (current, archived): (Vec<Id>, Vec<Id>) = (sorted(&[active, &drafts]), sorted(&[away]));
    for _ in 0..2 {
        assert_eq!(listed(&mut vault, false, home()), current);
        assert_eq!(listed(&mut vault, true, home()), archived);
        vault.reopen();
    }
    assert_eq!(
        serde_json::from_value::<PlaceArgs>(serde_json::json!({})).unwrap(),
        PlaceArgs { archived: false }
    );
    let list: ListReply = vault.owner(verbs::LIST, &PlaceArgs { archived: true }, home());
    for item in list.items {
        assert_eq!(item, read(&mut vault, item.id, home()).summary);
    }

    // A draft, an unknown id and a model of another place get one answer, and it says no more.
    let elsewhere = Place {
        relationship: Axis::One(test_id("elsewhere")),
        ..home()
    };
    let draft = row(&mut vault, &draft_key(drafts[0]));
    let (one, before) = (kept[0], root(&mut vault, kept[0]));
    watch.take();
    for verb in LADDER {
        let denial = refuse(&mut vault, &verb, drafts[0], home());
        assert_eq!(denial.word, words::UNAVAILABLE);
        assert_eq!(refuse(&mut vault, &verb, test_id("no"), home()), denial);
        assert_eq!(refuse(&mut vault, &verb, one, elsewhere), denial);
        let whole = postcard::to_allocvec(&WhichArgs { id: one }).unwrap();
        let mut trailing = whole.clone();
        trailing.push(0);
        for args in [vec![], whole[1..].to_vec(), trailing] {
            let frame = ActInput {
                args,
                ..ActInput::default()
            };
            let denial = refused(vault.owner_frame(verb.clone(), frame, home()));
            assert_eq!(denial.word, words::INVALID);
        }
    }
    assert_eq!(watch.take(), (vec![], Batch::new()));
    assert_eq!(row(&mut vault, &draft_key(drafts[0])), draft);
    assert_eq!(root(&mut vault, one), before);
    assert!(!read(&mut vault, drafts[0], home()).archived);

    // The three archived come back in place.
    for id in away {
        run(&mut vault, None, &verbs::RESTORE, *id, home());
    }
    assert_eq!(listed(&mut vault, false, home()), sorted(&[&kept, &drafts]));
    assert!(listed(&mut vault, true, home()).is_empty());
}

#[test]
fn an_archived_file_is_not_opened_and_restore_gives_the_same_bytes() {
    let (mut vault, watch) = open();
    let parent = vault.let_in("Fern", Some(home()));
    let guest = vault.let_in("Dunnock", Some(home()));
    vault.give(
        Holder::person(guest.person),
        None,
        &[verbs::COPY],
        Reach::At(home()),
    );
    let file = gguf_v3(b"kept \0 whole \xff");
    let id = keep(&mut vault, "Shelf", vec![parent.person.0], &file, home());
    let which = WhichArgs { id };
    let ways = [(&parent, verbs::PARENT_COPY), (&guest, verbs::COPY)];
    let take = |vault: &mut Vault| {
        for (who, verb) in &ways {
            let answer = vault.call_as(&who.key, verb.clone(), &which, home());
            let copy: CopyReply = decode(&done(answer, verb).0);
            assert_eq!(copy.bytes, file);
            assert!(!copy.record.archived);
        }
    };
    let log = |vault: &mut Vault| {
        let snap = vault.host().gate().store_snapshot();
        snap.scan(&kinds::COPY_RECORD, b"").len()
    };
    take(&mut vault);
    run(&mut vault, None, &verbs::ARCHIVE, id, home());
    watch.take();
    for (who, verb) in &ways {
        let denial = refused(vault.call_as(&who.key, verb.clone(), &which, home()));
        assert_eq!(denial.word, words::UNAVAILABLE);
    }
    assert_eq!(watch.take(), (vec![], Batch::new()));
    assert_eq!(log(&mut vault), 2);

    // Its record is still read, and its parents still answer.
    for (verb, text) in [(verbs::NO, "not now"), (verbs::YES, "yes again")] {
        assert_eq!(
            vote(&mut vault, &parent, verb, id, text, home()),
            ReplyState::Kept
        );
    }
    let away = read(&mut vault, id, home());
    assert!(away.archived);
    assert_eq!((away.decisions.len(), away.copies.len()), (2, 2));
    assert_eq!(away.words, "yes again");

    run(&mut vault, None, &verbs::RESTORE, id, home());
    let back = ReadReply {
        archived: false,
        ..away
    };
    assert_eq!(read(&mut vault, id, home()), back);
    watch.take();
    take(&mut vault);
    assert_eq!(watch.take().0, vec![Asked::Open(kept_key(id)); 2]);
    assert_eq!(log(&mut vault), 4);
    check_file(&mut vault, &file, 1);
}

#[test]
fn a_flip_keeps_the_tie_frozen_at_keep_with_parents_withheld_and_parts_missing() {
    for tied in [false, true] {
        let (mut vault, watch) = open();
        let owner = vault.owner_person().0;
        let parent = vault.let_in("Lark", Some(home()));
        let (room, dweller) = room_with(&mut vault, "Wren");
        vault.give(
            Holder::person(dweller.person),
            None,
            &[verbs::ARCHIVE, verbs::RESTORE],
            Reach::At(room),
        );
        set(&mut vault, PARENT_ERASE_TAKES_IT, tied);
        let both = vec![owner, parent.person.0];
        let file = gguf_v3(b"tied or free");
        let [away, back] =
            ["away", "back"].map(|name| keep(&mut vault, name, both.clone(), &file, room));
        // From here the live setting says the opposite.
        set(&mut vault, PARENT_ERASE_TAKES_IT, !tied);
        let people: BTreeSet<RowKey> = both.iter().filter(|_| tied).map(|p| person(*p)).collect();
        for id in [away, back] {
            assert_eq!(sources(&mut vault, id), people);
            // One link goes by itself. The model stays, with a gap among its parts.
            vault.erase(&link(id, 1), room);
            assert_eq!(parts(&mut vault, id).len(), 1);
        }
        let left_parts = [away, back].map(|id| parts(&mut vault, id));
        for (who, sees_parents) in [(None, true), (Some(&dweller), false), (None, true)] {
            for id in [away, back] {
                for verb in [verbs::ARCHIVE, verbs::RESTORE] {
                    watch.take();
                    run(&mut vault, who, &verb, id, room);
                    let named = people.iter().filter(|_| sees_parents).cloned().collect();
                    assert_eq!(watch.take().0, [Asked::Put(kept_key(id), named)]);
                    assert_eq!(sources(&mut vault, id), people);
                }
            }
        }
        run(&mut vault, Some(&dweller), &verbs::ARCHIVE, away, room);
        assert_eq!([away, back].map(|id| parts(&mut vault, id)), left_parts);
        let roots = [away, back].map(|id| root(&mut vault, id));
        check_file(&mut vault, &file, 2);

        switch(&mut vault, "pack.switch_off");
        vault.erase(&person(parent.person.0), home());
        for (id, kept) in [away, back].into_iter().zip(roots) {
            let now = row(&mut vault, &kept_key(id));
            assert_eq!(now, (!tied).then_some(kept));
            let erased = mark_of(&vault.host().gate().store_snapshot(), &kept_key(id));
            assert_eq!(matches!(erased, Some(Mark::Erased { .. })), tied);
            if tied {
                assert!(parts(&mut vault, id).is_empty());
            }
        }
        check_file(&mut vault, &file, if tied { 0 } else { 2 });
        switch(&mut vault, "pack.switch_on");
        assert_eq!(
            listed(&mut vault, true, room),
            if tied { vec![] } else { vec![away] }
        );
        if !tied {
            run(&mut vault, None, &verbs::RESTORE, away, room);
            let copy: CopyReply = vault.owner(verbs::COPY, &WhichArgs { id: away }, room);
            assert_eq!(copy.bytes, file);
        }
    }
}

#[test]
fn a_tied_model_is_written_only_while_every_parent_is_accounted_for() {
    let (mut vault, watch) = open();
    let owner = vault.owner_person().0;
    let parent = vault.let_in("Teasel", Some(home())).person.0;
    let file = gguf_v3(b"accounted for");
    let free = keep(&mut vault, "Free", vec![owner, parent], &file, home());
    set(&mut vault, PARENT_ERASE_TAKES_IT, true);
    let tied = keep(&mut vault, "Tied", vec![owner, parent], &file, home());
    let [a, b]: [RowKey; 2] = Vec::from_iter(sources(&mut vault, tied))
        .try_into()
        .unwrap();
    let told = |[shown, withheld, gone]: [usize; 3], keys: &[&RowKey], not_shown: usize| {
        let seen = SourcesSeen {
            shown,
            withheld,
            gone,
        };
        let named = SourcesOf {
            shown: keys.iter().map(|key| (*key).clone()).collect(),
            not_shown,
        };
        (Some(seen), Some(named))
    };
    let whole = told([2, 0, 0], &[&a, &b], 0);
    let doubtful = [
        (None, None),
        (whole.0, None),
        (None, whole.1),
        told([1, 0, 1], &[&a], 1),
        told([0, 1, 1], &[], 2),
        told([1, 0, 0], &[&a], 0),
        told([2, 1, 0], &[&a, &b], 1),
        told([2, 0, 0], &[&a], 1),
        told([1, 1, 0], &[&a, &b], 0),
        told([2, 0, 0], &[&a, &a], 0),
        told([2, 0, 0], &[&a, &link(tied, 1)], 0),
    ];
    for verb in [verbs::ARCHIVE, verbs::RESTORE] {
        let before = root(&mut vault, tied);
        watch.take();
        for answers in &doubtful {
            watch.tell(Some(answers.clone()));
            let denial = refuse(&mut vault, &verb, tied, home());
            assert_eq!(denial.word, words::UNAVAILABLE, "{answers:?}");
            assert_eq!(watch.take(), (vec![], Batch::new()), "{answers:?}");
        }
        assert_eq!(root(&mut vault, tied), before);
        // A model its parents do not take asks for no parent at all.
        run(&mut vault, None, &verb, free, home());
        assert_eq!(watch.take().0, [Asked::Put(kept_key(free), vec![])]);
        watch.tell(None);
        run(&mut vault, None, &verb, tied, home());
        let named = vec![a.clone(), b.clone()];
        assert_eq!(watch.take().0, [Asked::Put(kept_key(tied), named)]);
    }
}

#[test]
fn the_live_block_stops_delete_by_name_and_nothing_else() {
    let (mut vault, watch) = open();
    let parent = vault.let_in("Tansy", Some(home()));
    vault.give(
        Holder::person(parent.person),
        None,
        &[setting::SET],
        Reach::Vault,
    );
    for value in [true, false] {
        let denied = vault.set_signed(Some(parent.key), NO_DELETE, Value::Bool(value));
        assert_eq!(refused(denied).word, Name::new("setting.risky_needs_owner"));
    }
    let file = gguf_v3(b"blocked");
    let mine = vec![parent.person.0];
    let id = keep(&mut vault, "Before", mine.clone(), &file, home());
    set(&mut vault, NO_DELETE, true);
    let while_on = keep(&mut vault, "While on", mine.clone(), &file, home());
    require_yes(&mut vault);
    let drafts = ["Ended", "Promoted"].map(|name| {
        let draft = propose(&mut vault, name, mine.clone(), &file, home());
        assert_eq!(draft.state, ReplyState::Proposed);
        draft.id
    });
    // The block is no term of a keep, whichever way it stood.
    let frozen = [id, while_on].map(|id| read(&mut vault, id, home()).settings_at_keep);
    assert!(frozen.iter().flatten().all(|s| !s.contains_key(&NO_DELETE)));
    assert_eq!(frozen[0], frozen[1]);

    for verb in [verbs::ARCHIVE, verbs::RESTORE] {
        let (before, before_parts) = (root(&mut vault, id), parts(&mut vault, id));
        watch.take();
        let denial = refuse(&mut vault, &verbs::DELETE, id, home());
        assert_eq!(denial.word, words::UNAVAILABLE);
        assert!(denial.why.contains(NO_DELETE.as_str()), "{denial:?}");
        assert_eq!(watch.take(), (vec![], Batch::new()));
        // It says as much of a model that is not there.
        assert_eq!(
            refuse(&mut vault, &verbs::DELETE, test_id("no"), home()),
            denial
        );
        assert_eq!(root(&mut vault, id), before);
        assert_eq!(parts(&mut vault, id), before_parts);
        run(&mut vault, None, &verb, id, home());
    }
    // Either last answer to a draft still clears it away.
    let answers = [
        (verbs::NO, ReplyState::Ended),
        (verbs::YES, ReplyState::Kept),
    ];
    for (draft, (verb, state)) in drafts.into_iter().zip(answers) {
        let answered = vote(&mut vault, &parent, verb, draft, "done", home());
        assert_eq!(answered, state);
        assert!(row(&mut vault, &draft_key(draft)).is_none());
    }
    check_file(&mut vault, &file, 3);
    // The Owner erases an active and an archived model with the pack off.
    run(&mut vault, None, &verbs::ARCHIVE, while_on, home());
    switch(&mut vault, "pack.switch_off");
    for erased in [while_on, drafts[1]] {
        vault.erase(&kept_key(erased), home());
        assert!(row(&mut vault, &kept_key(erased)).is_none());
        assert!(parts(&mut vault, erased).is_empty());
    }
    check_file(&mut vault, &file, 1);
    switch(&mut vault, "pack.switch_on");

    // Still on after all that, then off: the next delete goes through.
    refuse(&mut vault, &verbs::DELETE, id, home());
    set(&mut vault, NO_DELETE, false);
    run(&mut vault, None, &verbs::DELETE, id, home());
    check_file(&mut vault, &file, 0);
}

#[test]
fn delete_takes_the_model_its_parts_and_only_its_own_use_of_the_file() {
    for tied in [false, true] {
        let (mut vault, watch) = open();
        let parent = vault.let_in("Clover", Some(home()));
        set(&mut vault, PARENT_ERASE_TAKES_IT, tied);
        let file = gguf_v3(b"used twice");
        let [active, archived] = ["first-caption", "second-caption"]
            .map(|name| keep(&mut vault, name, vec![parent.person.0], &file, home()));
        for id in [active, archived] {
            vote(&mut vault, &parent, verbs::NO, id, "spoken-words", home());
            let which = WhichArgs { id };
            let copied = vault.call_as(&parent.key, verbs::PARENT_COPY, &which, home());
            done(copied, &verbs::PARENT_COPY);
        }
        vault.erase(&link(archived, 1), home());
        run(&mut vault, None, &verbs::ARCHIVE, archived, home());
        let copies = vault.host().gate().store_snapshot();
        let copies = copies.scan(&kinds::COPY_RECORD, b"");
        assert_eq!(copies.len(), 2);

        // A delete that the core cannot take whole is refused in the core's own word.
        let whole = (root(&mut vault, active), parts(&mut vault, active));
        watch.0.lock().unwrap().short_reach = true;
        let denial = refuse(&mut vault, &verbs::DELETE, active, home());
        assert_eq!(denial.word, NOT_SHOWN);
        watch.0.lock().unwrap().short_reach = false;
        assert_eq!((root(&mut vault, active), parts(&mut vault, active)), whole);
        check_file(&mut vault, &file, 2);

        for (id, part_count, uses) in [(active, 3, 1), (archived, 2, 0)] {
            let before = root(&mut vault, id);
            let taken = parts(&mut vault, id);
            assert_eq!(taken.len(), part_count);
            watch.take();
            let receipt = run(&mut vault, None, &verbs::DELETE, id, home());
            let (asked, batch) = watch.take();
            assert_eq!(asked, [Asked::Delete(kept_key(id))]);
            assert!(batch.uses.is_empty());
            assert!(batch.expects.contains(&Expectation {
                key: kept_key(id),
                is: Expected::Version(before.version()),
            }));
            check_file(&mut vault, &file, uses);
            vault.ticks(8);
            let snap = vault.host().gate().store_snapshot();
            for key in taken.keys().chain([&kept_key(id)]) {
                assert!(receipt.changed.contains(key), "{key:?}");
                assert!(snap.get(key).is_none(), "{key:?}");
                assert!(lineage_of(&snap, key).is_none(), "{key:?}");
                let mark = mark_of(&snap, key);
                assert!(
                    matches!(
                        mark,
                        Some(Mark::Deleted {
                            by_retention: false,
                            ..
                        })
                    ),
                    "{mark:?}"
                );
            }
            assert!(parts(&mut vault, id).is_empty());
            for verb in LADDER.into_iter().chain([verbs::READ, verbs::COPY]) {
                let denial = refuse(&mut vault, &verb, id, home());
                assert_eq!(denial.word, words::UNAVAILABLE, "{verb}");
            }
            for selector in [false, true] {
                assert!(!listed(&mut vault, selector, home()).contains(&id));
            }
        }
        for private in [
            "first-caption",
            "second-caption",
            "spoken-words",
            "stated-recipe",
        ] {
            let left = vault.tables_holding(private.as_bytes());
            assert!(left.is_empty(), "{private}: {left:?}");
        }
        vault.reopen();
        // The people stand, and the log of copies already given says what it said.
        assert!(row(&mut vault, &person(parent.person.0)).is_some());
        let snap = vault.host().gate().store_snapshot();
        assert_eq!(snap.scan(&kinds::COPY_RECORD, b""), copies);
    }
}

#[test]
fn a_paired_machine_follows_archive_restore_and_delete() {
    let (mut first, _) = open();
    let parent = first.let_in("Ivy", Some(home()));
    first.give(
        Holder::person(parent.person),
        None,
        &[verbs::ARCHIVE, verbs::RESTORE],
        Reach::Vault,
    );
    // A row at home, where the vault's own log stands, travels without its lineage.
    let place = first.start_project("Sketchbook", home().world);
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let file = gguf_v3(b"on two machines");
    set(&mut first, PARENT_ERASE_TAKES_IT, true);
    let mine = vec![parent.person.0];
    let id = keep(&mut first, "Paired", mine, &file, place);
    vote(&mut first, &parent, verbs::YES, id, "on both", place);
    first.exchange_with(&mut second);

    let agree = |first: &mut Vault, second: &mut Vault, archived: bool| {
        let (here, there) = (root(first, id), root(second, id));
        assert_eq!(here, there);
        assert_eq!(is_archived(&here), archived);
        assert_eq!(
            sources(first, id),
            BTreeSet::from([person(parent.person.0)])
        );
        assert_eq!(sources(second, id), sources(first, id));
        assert_eq!(parts(second, id), parts(first, id));
        for vault in [first, second] {
            for selector in [false, true] {
                let args = PlaceArgs { archived: selector };
                let answer = vault.call_as(&parent.key, verbs::LIST, &args, place);
                let list: ListReply = decode(&done(answer, &verbs::LIST).0);
                assert_eq!(list.items.len(), usize::from(selector == archived));
            }
            check_file(vault, &file, 1);
        }
    };
    agree(&mut first, &mut second, false);
    run(&mut first, None, &verbs::ARCHIVE, id, place);
    first.exchange_with(&mut second);
    agree(&mut first, &mut second, true);
    let copy = second.call_as(&parent.key, verbs::PARENT_COPY, &WhichArgs { id }, place);
    assert_eq!(refused(copy).word, words::UNAVAILABLE);
    // The way back starts on the other machine.
    run(&mut second, Some(&parent), &verbs::RESTORE, id, place);
    first.exchange_with(&mut second);
    agree(&mut first, &mut second, false);
    run(&mut second, Some(&parent), &verbs::ARCHIVE, id, place);
    first.exchange_with(&mut second);
    agree(&mut first, &mut second, true);

    let mut taken: Vec<RowKey> = parts(&mut first, id).into_keys().collect();
    assert_eq!(taken.len(), 3);
    taken.push(kept_key(id));
    run(&mut first, None, &verbs::DELETE, id, place);
    first.exchange_after_an_erase_with(&mut second);
    for vault in [&mut first, &mut second] {
        let snap = vault.host().gate().store_snapshot();
        for key in &taken {
            assert!(snap.get(key).is_none(), "{key:?}");
            let mark = mark_of(&snap, key);
            assert!(matches!(mark, Some(Mark::Deleted { .. })), "{mark:?}");
        }
        assert!(snap.get(&person(parent.person.0)).is_some());
        drop(snap);
        assert!(vault.tables_holding(b"on both").is_empty());
        check_file(vault, &file, 0);
    }
}

#[test]
fn a_model_kept_before_the_bit_is_active_and_takes_every_verb() {
    for tied in [false, true] {
        let (mut vault, watch) = open();
        set(&mut vault, PARENT_ERASE_TAKES_IT, tied);
        let owner = vault.owner_person().0;
        let file = gguf_v3(b"an older root");
        watch.0.lock().unwrap().no_bit = true;
        let id = keep(&mut vault, "Older", vec![owner], &file, home());
        watch.0.lock().unwrap().no_bit = false;
        let old = root(&mut vault, id);
        assert_eq!(bit_at(&old.body), None);
        assert!(!read(&mut vault, id, home()).archived);
        assert_eq!(listed(&mut vault, false, home()), [id]);
        watch.take();
        run(&mut vault, None, &verbs::RESTORE, id, home());
        assert_eq!(watch.take(), (vec![], Batch::new()));
        assert_eq!(root(&mut vault, id), old);
        for (verb, archived) in [(verbs::ARCHIVE, true), (verbs::RESTORE, false)] {
            run(&mut vault, None, &verb, id, home());
            let now = root(&mut vault, id);
            assert_eq!(is_archived(&now), archived);
            assert_eq!(without_bit(&now.body), old.body);
            assert_eq!(sources(&mut vault, id).len(), usize::from(tied));
        }
        let copy: CopyReply = vault.owner(verbs::COPY, &WhichArgs { id }, home());
        assert_eq!(copy.bytes, file);
        run(&mut vault, None, &verbs::DELETE, id, home());
        check_file(&mut vault, &file, 0);
    }
}

#[test]
fn no_pack_calls_these_verbs_for_a_person_and_no_person_for_another() {
    for verb in LADDER {
        let (caller, caller_body) = calling_pack::calling(verb.clone());
        let mut vault = Vault::open_hosted(
            Build::default()
                .with_pack(declaration(), body())
                .with_pack(caller.clone(), caller_body),
        );
        vault.install(&declaration());
        vault.install(&caller);
        vault.never_ask_for_reversible_work();
        let one = vault.let_in_by_account("Plover", Some(home()));
        let other = vault.let_in_by_account("Robin", Some(home()));
        for person in [one, other] {
            vault.give(
                Holder::person(person),
                None,
                &[calling_pack::CALL, verb.clone()],
                Reach::At(home()),
            );
        }
        vault.give(
            pack_holder(&calling_pack::PACK),
            None,
            &[verb.clone()],
            Reach::At(home()),
        );
        let file = gguf_v3(b"in person");
        let id = keep(&mut vault, "In person", vec![one.0], &file, home());
        if verb == verbs::RESTORE {
            run(&mut vault, None, &verbs::ARCHIVE, id, home());
        }
        let (before, before_parts) = (root(&mut vault, id), parts(&mut vault, id));
        let which = WhichArgs { id };

        let nested = vault.signed_in(one, calling_pack::CALL, &which, home());
        if verb == verbs::DELETE {
            // The Gate holds a pack's delete for the Owner before the body is asked.
            assert!(matches!(nested, CallAnswer::Held { .. }), "{nested:?}");
        } else {
            let called: Called = decode(&done(nested, &calling_pack::CALL).0);
            assert_eq!(called.done, None);
            assert_eq!(called.refused.as_deref(), Some(words::UNAVAILABLE.as_str()));
        }

        let call = CallId::of(&[b"for another", verb.as_str().as_bytes()]);
        let challenge = vault.host().challenge(call);
        let presented = vault
            .host()
            .gate()
            .vouch_for_sign_in(&challenge, one, host_account("Plover"))
            .unwrap();
        let input = ActInput {
            args: postcard::to_allocvec(&which).unwrap(),
            ..ActInput::default()
        };
        let answer = vault.host().call(CallReq {
            call,
            verb: verb.clone(),
            input: input.encode(),
            presented,
            for_whom: Some(Holder::person(other)),
            place: home(),
        });
        assert!(!matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
        assert_eq!(root(&mut vault, id), before);
        assert_eq!(parts(&mut vault, id), before_parts);
    }
}
