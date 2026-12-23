//! Archive and restore move one bit of a kept model and undo each other. Delete takes the model
//! with every part, one way. A watch between the pack and the real core sees what each act asks.

mod support;

use core_gate::core_body::part_a::setting;
use core_gate::types::{Receipt, ReceiptEnd};
use core_grant::Reach;
use core_memory::lineage::lineage_of;
use core_memory::words::NOT_SHOWN;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen, SourcesOf, SourcesSeen,
    TABLE_ENTITY, WriteContext, Writer,
};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View, Want,
};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall,
    Pin, PortAnswer, PortCall,
};
use pack_keepsake::custody::kept_key;
use pack_keepsake::forms::{
    Base, ListReply, PlaceArgs, ReadReply, Reply, ReplyState, Stated, WhichArgs,
};
use pack_keepsake::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use support::{decision, gguf_v3, proposal};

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

// Guards: while keepsake.no_delete is on, the kept model is not deleted.
#[test]
fn while_no_delete_is_on_delete_is_refused_and_the_kept_model_stands() {
    let (mut vault, _) = open();
    let mine = vec![vault.owner_person().0];
    let id = keep(&mut vault, "Before", mine, &gguf_v3(b"blocked"), home());
    set(&mut vault, pack_keepsake::NO_DELETE, true);
    let before = root(&mut vault, id);
    let denial = refused(vault.owner_answer(verbs::DELETE, &WhichArgs { id }, home()));
    assert_eq!(denial.word, pack_keepsake::words::UNAVAILABLE);
    assert!(
        denial.why.contains(pack_keepsake::NO_DELETE.as_str()),
        "{denial:?}"
    );
    assert_eq!(root(&mut vault, id), before, "the kept model stands");
    set(&mut vault, pack_keepsake::NO_DELETE, false);
    run(&mut vault, None, &verbs::DELETE, id, home());
    assert!(
        row(&mut vault, &kept_key(id)).is_none(),
        "with the block off the delete goes through"
    );
}
