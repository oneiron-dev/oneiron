//! The model, each person's contribution, and the file have different lifetimes.

mod support;

use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::people::{self, PutOutArgs};
use core_grant::Reach;
use core_memory::lineage::lineage_of;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, Change, Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};
use core_people::acts::PutOutHow;
use pack_keepsake::custody::{draft_key, kept_key};
use pack_keepsake::forms::{
    CopyReply, ListReply, PlaceArgs, ReadReply, Reply, ReplyState, WhichArgs,
};
use pack_keepsake::{
    NO_PARENT_COPY, PACK, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED, body, declaration, kinds,
    verbs, words,
};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use support::{decision, gguf_v3, proposal, require_yes};

fn home() -> Place {
    core_vault::log::log_place()
}

fn open(pack: impl CompiledBody + Send + Sync + 'static) -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), pack));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

fn person(who: &LetIn) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, who.person.0)
}

fn set(vault: &mut Vault, key: Name, value: bool) {
    let answer = vault.set(None, key, Value::Bool(value));
    vault.done_or_confirmed(answer, &setting::SET);
}

fn switch(vault: &mut Vault, verb: Name) {
    done(vault.owner_answer(verb.clone(), &PACK, home()), &verb);
}

fn propose_as(
    vault: &mut Vault,
    keeper: &LetIn,
    name: &str,
    parents: Vec<Id>,
    file: &[u8],
    place: Place,
) -> Reply {
    let args = proposal(name, parents, file.to_vec());
    decode(
        &done(
            vault.call_as(&keeper.key, verbs::PROPOSE, &args, place),
            &verbs::PROPOSE,
        )
        .0,
    )
}

fn vote(
    vault: &mut Vault,
    who: &LetIn,
    verb: Name,
    id: Id,
    words: &str,
    place: Place,
) -> ReplyState {
    let answer = vault.call_as(&who.key, verb.clone(), &decision(id, words), place);
    decode::<Reply>(&done(answer, &verb).0).state
}

fn parts(id: Id) -> Vec<u8> {
    let mut prefix = id.to_stored().to_vec();
    prefix.push(b'/');
    prefix
}

fn link(id: Id, slot: u64) -> RowKey {
    let mut key = parts(id);
    key.extend_from_slice(b"p/");
    key.extend_from_slice(&slot.to_be_bytes());
    RowKey::new(kinds::DECISION, key)
}

fn sources(view: &dyn View, key: &RowKey) -> BTreeSet<RowKey> {
    lineage_of(view, key)
        .map(|l| l.written_from)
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

#[test]
fn final_yes_freezes_the_current_keys_and_only_parents_can_take_the_model() {
    let mut vault = open(body());
    let keeper = vault.let_in("Aster", Some(home()));
    let parent = vault.let_in("Lark", Some(home()));
    vault.give(
        Holder::person(keeper.person),
        None,
        &[verbs::PROPOSE, setting::SET],
        Reach::Vault,
    );
    let denied = vault.set_signed(Some(keeper.key), PARENT_ERASE_TAKES_IT, Value::Bool(true));
    assert_eq!(refused(denied).word, Name::new("setting.risky_needs_owner"));
    require_yes(&mut vault);
    let file = gguf_v3(b"promoted and tied");
    let draft = propose_as(
        &mut vault,
        &keeper,
        "frozen-keeper-caption",
        vec![parent.person.0],
        &file,
        home(),
    );
    let id = draft.id;
    assert_eq!(draft.state, ReplyState::Proposed);
    assert_eq!(
        refused(vault.call_as(&keeper.key, verbs::YES, &decision(id, ""), home())).word,
        words::NOT_PARENT
    );
    let left = vault.owner_answer(
        people::PUT_OUT,
        &PutOutArgs {
            person: keeper.person,
            how: PutOutHow::Remove,
        },
        home(),
    );
    vault.done_or_confirmed(left, &people::PUT_OUT);
    set(&mut vault, PARENT_ERASE_TAKES_IT, true);
    set(&mut vault, NO_PARENT_COPY, true);
    assert_eq!(
        vote(
            &mut vault,
            &parent,
            verbs::YES,
            id,
            "  still mine\n",
            home()
        ),
        ReplyState::Kept
    );
    let snap = vault.host().gate().store_snapshot();
    assert_eq!(
        sources(&snap, &kept_key(id)),
        BTreeSet::from([person(&parent)])
    );
    assert_eq!(
        sources(&snap, &link(id, 0)),
        BTreeSet::from([person(&keeper)])
    );
    assert_eq!(
        sources(&snap, &link(id, 1)),
        BTreeSet::from([person(&parent)])
    );
    set(&mut vault, PARENT_ERASE_TAKES_IT, false);
    set(&mut vault, NO_PARENT_COPY, false);
    vault.erase(&person(&keeper), home());
    assert!(vault.tables_holding(b"frozen-keeper-caption").is_empty());
    vault.reopen();
    let copy: CopyReply = decode(
        &done(
            vault.call_as(&parent.key, verbs::PARENT_COPY, &WhichArgs { id }, home()),
            &verbs::PARENT_COPY,
        )
        .0,
    );
    assert_eq!(copy.bytes, file);
    let kept = copy.record;
    assert_eq!(kept.keeper, None);
    assert_eq!(kept.summary.name, None);
    assert_eq!(kept.summary.made, None);
    assert_eq!(kept.summary.parents, [parent.person.0]);
    assert_eq!(kept.words, "  still mine\n");
    let frozen = kept.settings_at_keep.unwrap();
    for key in [NO_PARENT_COPY, PARENT_ERASE_TAKES_IT, PARENTS_YES_REQUIRED] {
        assert_eq!(frozen[&key], Value::Bool(true));
    }
    vault.erase(&person(&parent), home());
    let snap = vault.host().gate().store_snapshot();
    assert!(snap.get(&kept_key(id)).is_none());
    assert!(snap.scan(&kinds::DECISION, &parts(id)).is_empty());
    check_file(&mut vault, &file, 0);
}

#[test]
fn pending_even_after_a_partial_yes_is_tied_to_every_participant() {
    let mut vault = open(body());
    let keeper = vault.let_in("Flax", Some(home()));
    let parent = vault.let_in("Briar", Some(home()));
    let owner = vault.owner_person().0;
    vault.give(
        Holder::person(keeper.person),
        None,
        &[verbs::PROPOSE],
        Reach::Vault,
    );
    require_yes(&mut vault);
    let file = gguf_v3(b"draft file only");
    let id = propose_as(
        &mut vault,
        &keeper,
        "tentative-caption",
        vec![owner, parent.person.0],
        &file,
        home(),
    )
    .id;
    let expected = BTreeSet::from([
        person(&keeper),
        person(&parent),
        RowKey::by_id(TABLE_ENTITY, owner),
    ]);
    let snap = vault.host().gate().store_snapshot();
    assert_eq!(sources(&snap, &draft_key(id)), expected);
    assert_eq!(
        vote(
            &mut vault,
            &parent,
            verbs::YES,
            id,
            "tentative-answer",
            home()
        ),
        ReplyState::Proposed
    );
    let snap = vault.host().gate().store_snapshot();
    assert_eq!(sources(&snap, &draft_key(id)), expected);
    check_file(&mut vault, &file, 1);
    vault.erase(&person(&keeper), home());
    let snap = vault.host().gate().store_snapshot();
    assert!(snap.get(&draft_key(id)).is_none());
    assert!(snap.get(&kept_key(id)).is_none());
    assert!(vault.tables_holding(b"tentative-caption").is_empty());
    assert!(vault.tables_holding(b"tentative-answer").is_empty());
    check_file(&mut vault, &file, 0);
}

#[test]
fn targeted_model_erase_takes_every_part_but_only_releases_its_own_use() {
    let mut vault = open(body());
    let parent = vault.let_in("Fern", Some(home()));
    let file = gguf_v3(b"two models single file");
    let args = proposal("Shared", vec![parent.person.0], file.clone());
    let one: Reply = vault.owner(verbs::PROPOSE, &args, home());
    set(&mut vault, PARENT_ERASE_TAKES_IT, true);
    let two: Reply = vault.owner(verbs::PROPOSE, &args, home());
    for id in [one.id, two.id] {
        assert_eq!(
            vote(&mut vault, &parent, verbs::NO, id, "not today", home()),
            ReplyState::Kept
        );
        let snap = vault.host().gate().store_snapshot();
        assert_eq!(snap.scan(&kinds::DECISION, &parts(id)).len(), 3);
    }
    check_file(&mut vault, &file, 2);
    switch(&mut vault, Name::new("pack.switch_off"));
    for (id, left) in [(one.id, 1), (two.id, 0)] {
        vault.erase(&kept_key(id), home());
        let snap = vault.host().gate().store_snapshot();
        assert!(snap.get(&kept_key(id)).is_none());
        assert!(snap.scan(&kinds::DECISION, &parts(id)).is_empty());
        assert_eq!(snap.scan(&kinds::DECISION, &parts(two.id)).len(), 3 * left);
        assert!(snap.get(&person(&parent)).is_some());
        check_file(&mut vault, &file, left as u64);
    }
}

// A strict promotion deletes a machine-local draft. Its local mark can't travel;
// after erase a crossing copy can also meet its own erase mark.
fn settle(first: &mut Vault, second: &mut Vault, after_erase: bool) {
    let here = core_machine::MachineId(first.host().gate().machine());
    let there = core_machine::MachineId(second.host().gate().machine());
    for _ in 0..16 {
        let (a, b) = (first.host(), second.host());
        a.send_to(there).unwrap();
        b.send_to(here).unwrap();
        let mut received = b.receive_asking(&mut |_, ask| a.piece_for(there, ask));
        received.extend(a.receive_asking(&mut |_, ask| b.piece_for(here, ask)));
        for refusal in received.iter().flat_map(|(_, r)| &r.refused) {
            assert!(
                refusal.word == Name::new("replica.local_authority")
                    || (after_erase
                        && matches!(
                            refusal.word.as_str(),
                            "memory.row_erased" | "memory.row_deleted"
                        )),
                "{refusal:?}"
            );
        }
        if received.iter().all(|(_, r)| r.taken == 0) {
            return;
        }
    }
    panic!("copies did not settle");
}

#[test]
fn default_survives_two_erases_on_both_machines_without_the_erased_words() {
    let mut first = open(body());
    let one = first.let_in("Ivy", Some(home()));
    let two = first.let_in("Ash", Some(home()));
    let reader = first.let_in("Kit", Some(home()));
    first.give(
        Holder::person(one.person),
        None,
        &[verbs::PROPOSE],
        Reach::Vault,
    );
    first.give(
        Holder::person(reader.person),
        None,
        &[verbs::COPY],
        Reach::Vault,
    );
    let place = first.start_project("Sketchbook", home().world);
    let mut second = first.pair_a_second_machine();
    first.give_a_full_copy(&mut second);
    let unique = gguf_v3(b"unique-model-payload");
    let shared = gguf_v3(b"shared-model-payload");
    let (a, b) = (one.person.0, two.person.0);
    let sole = propose_as(
        &mut first,
        &one,
        "sole-private-title",
        vec![a],
        &unique,
        place,
    );
    assert_eq!(sole.state, ReplyState::Kept);
    let other: Reply = first.owner(
        verbs::PROPOSE,
        &proposal("Standing", vec![b], shared.clone()),
        place,
    );
    assert_eq!(other.state, ReplyState::Kept);
    require_yes(&mut first);
    let both = propose_as(
        &mut first,
        &one,
        "both-private-title",
        vec![b, a],
        &shared,
        place,
    );
    assert_eq!(both.state, ReplyState::Proposed);
    assert_eq!(
        vote(
            &mut first,
            &one,
            verbs::YES,
            both.id,
            "first-strict-words",
            place
        ),
        ReplyState::Proposed
    );
    assert_eq!(
        vote(
            &mut first,
            &two,
            verbs::YES,
            both.id,
            "second-strict-words",
            place
        ),
        ReplyState::Kept
    );
    set(&mut first, PARENTS_YES_REQUIRED, false);
    assert_eq!(
        vote(
            &mut first,
            &two,
            verbs::NO,
            both.id,
            "second-late-words",
            place
        ),
        ReplyState::Kept
    );
    assert_eq!(
        vote(
            &mut first,
            &one,
            verbs::YES,
            both.id,
            "first-late-words",
            place
        ),
        ReplyState::Kept
    );
    set(&mut first, PARENT_ERASE_TAKES_IT, true);
    settle(&mut first, &mut second, false);

    let ids = [sole.id, both.id, other.id];
    let before = first.host().gate().store_snapshot();
    let check_models = |vault: &mut Vault, counts: [usize; 3]| {
        let snap = vault.host().gate().store_snapshot();
        for (id, count) in ids.into_iter().zip(counts) {
            let key = kept_key(id);
            assert_eq!(snap.get(&key).unwrap(), before.get(&key).unwrap());
            assert!(sources(&snap, &key).is_empty());
            assert_eq!(
                snap.blobs_of_row(&key),
                [BlobHash::of(if id == sole.id { &unique } else { &shared })]
            );
            let parts = snap.scan(&kinds::DECISION, &parts(id));
            assert_eq!(parts.len(), count);
            for (raw, part) in parts {
                let key = RowKey::new(kinds::DECISION, raw);
                assert_eq!(part, before.get(&key).unwrap());
                assert_eq!(sources(&snap, &key), sources(&before, &key));
                assert_eq!(sources(&snap, &key).len(), 1);
                assert!(snap.blobs_of_row(&key).is_empty());
            }
        }
        check_file(vault, &unique, 1);
        check_file(vault, &shared, 2);
    };
    let from_one = [
        "sole-private-title",
        "both-private-title",
        "first-strict-words",
        "first-late-words",
    ];
    let from_two = ["second-strict-words", "second-late-words"];
    for vault in [&mut first, &mut second] {
        check_models(vault, [1, 4, 2]);
        for text in from_one.into_iter().chain(from_two) {
            assert_eq!(vault.tables_holding(text.as_bytes()).len(), 1, "{text}");
        }
        vault.reopen();
    }
    switch(&mut first, Name::new("pack.switch_off"));
    first.erase(&person(&one), home());
    settle(&mut first, &mut second, true);
    for vault in [&mut first, &mut second] {
        check_models(vault, [0, 2, 2]);
        for text in from_one {
            assert!(vault.tables_holding(text.as_bytes()).is_empty(), "{text}");
        }
        for text in from_two {
            assert_eq!(vault.tables_holding(text.as_bytes()).len(), 1, "{text}");
        }
        vault.reopen();
    }
    first.erase(&person(&two), home());
    settle(&mut first, &mut second, true);
    for vault in [&mut first, &mut second] {
        check_models(vault, [0, 0, 1]);
        for text in from_one.into_iter().chain(from_two) {
            assert!(vault.tables_holding(text.as_bytes()).is_empty(), "{text}");
        }
        vault.reopen();
    }
    switch(&mut first, Name::new("pack.switch_on"));
    settle(&mut first, &mut second, true);
    for vault in [&mut first, &mut second] {
        vault.reopen();
        let list: ListReply = decode(
            &done(
                vault.call_as(&reader.key, verbs::LIST, &PlaceArgs::default(), place),
                &verbs::LIST,
            )
            .0,
        );
        assert_eq!(list.items.len(), 3);
        for id in ids {
            let which = WhichArgs { id };
            let read: ReadReply = decode(
                &done(
                    vault.call_as(&reader.key, verbs::READ, &which, place),
                    &verbs::READ,
                )
                .0,
            );
            assert!(list.items.contains(&read.summary));
            assert!(read.summary.parents.is_empty());
            assert_eq!(read.summary.parent_count, if id == both.id { 2 } else { 1 });
            assert_eq!(
                read.summary.name.as_deref(),
                (id == other.id).then_some("Standing")
            );
            assert_eq!(read.keeper.is_some(), id == other.id);
            assert_eq!(read.summary.made.is_some(), id == other.id);
            assert!(read.agreed.is_empty());
            assert!(read.decisions.is_empty());
            assert!(read.words.is_empty());
            assert_eq!(
                read.settings_at_keep.unwrap()[&PARENT_ERASE_TAKES_IT],
                Value::Bool(false)
            );
            let copy: CopyReply = decode(
                &done(
                    vault.call_as(&reader.key, verbs::COPY, &which, place),
                    &verbs::COPY,
                )
                .0,
            );
            assert_eq!(copy.record.summary, read.summary);
            assert_eq!(&copy.bytes, if id == sole.id { &unique } else { &shared });
        }
    }
}

// Keep a copy of the real body's batch before the Gate applies it. Replay it
// against the same inputs with exactly one version changed at a time.
struct Capture(Arc<Mutex<Batch>>);

impl CompiledBody for Capture {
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
        let answer = body().call(name, cx, view, input, core)?;
        *self.0.lock().unwrap() = answer.batch.clone();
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

fn stale_if_changed(before: &dyn View, batch: &Batch, dependencies: &[RowKey], bytes: &[u8]) {
    for key in dependencies {
        let version = before.get(key).unwrap().version();
        assert!(
            batch
                .expects
                .iter()
                .any(|e| e.key == *key && e.is == Expected::Version(version))
        );
    }
    let stamp = before.get(&dependencies[0]).unwrap().stamp;
    for changed in std::iter::once(None).chain(dependencies.iter().map(Some)) {
        let (store, mut writer) = core_store::Store::open_in_memory();
        for expectation in &batch.expects {
            let key = &expectation.key;
            if let Expected::Version(version) = expectation.is {
                let mut row = before.get(key).unwrap();
                assert_eq!(row.version(), version);
                if changed == Some(key) {
                    row.stamp.when.0 += 1;
                }
                let value = Draft::new(key.clone(), row.kind, row.place, row.body)
                    .with_readers(row.readers);
                writer
                    .apply(Change::from_batch(Batch::new().put(value), &row.stamp))
                    .unwrap();
                assert_eq!(
                    store.snapshot().get(key).unwrap().version() != version,
                    changed == Some(key)
                );
            }
        }
        writer.stage_blob(bytes).unwrap();
        let result = writer.apply(Change::from_batch(batch.clone(), &stamp));
        if let Some(key) = changed {
            assert_eq!(
                result.unwrap_err().word,
                Name::new("store.stale"),
                "{key:?}"
            );
        } else {
            result.expect("unchanged inputs commit");
        }
    }
}

#[test]
fn both_keeps_and_late_votes_depend_on_the_exact_rows_they_used() {
    let captured = Arc::new(Mutex::new(Batch::new()));
    let mut vault = open(Capture(captured.clone()));
    let parent = vault.let_in("Poppy", Some(home()));
    let owner = vault.owner_person().0;
    let keeper_key = RowKey::by_id(TABLE_ENTITY, owner);
    let file = gguf_v3(b"stale batches");
    let args = proposal("Original", vec![parent.person.0], file.clone());
    let participants = [keeper_key.clone(), person(&parent)];
    let before = vault.host().gate().store_snapshot();
    let immediate: Reply = vault.owner(verbs::PROPOSE, &args, home());
    assert_eq!(immediate.state, ReplyState::Kept);
    stale_if_changed(&before, &captured.lock().unwrap(), &participants, &file);
    require_yes(&mut vault);
    let before = vault.host().gate().store_snapshot();
    let proposed: Reply = vault.owner(verbs::PROPOSE, &args, home());
    assert_eq!(proposed.state, ReplyState::Proposed);
    stale_if_changed(&before, &captured.lock().unwrap(), &participants, &file);
    let id = proposed.id;
    let before = vault.host().gate().store_snapshot();
    assert_eq!(
        vote(&mut vault, &parent, verbs::YES, id, "initial", home()),
        ReplyState::Kept
    );
    stale_if_changed(
        &before,
        &captured.lock().unwrap(),
        &[keeper_key, person(&parent), draft_key(id)],
        &file,
    );
    set(&mut vault, PARENTS_YES_REQUIRED, false);
    let before = vault.host().gate().store_snapshot();
    assert_eq!(
        vote(&mut vault, &parent, verbs::NO, id, "later", home()),
        ReplyState::Kept
    );
    stale_if_changed(
        &before,
        &captured.lock().unwrap(),
        &[person(&parent), link(id, 1), kept_key(id)],
        &file,
    );
}

#[test]
fn a_later_vote_cannot_replace_a_missing_parent_link() {
    let mut vault = open(body());
    let parent = vault.let_in("Juniper", Some(home()));
    let args = proposal(
        "Separate keeper",
        vec![parent.person.0],
        gguf_v3(b"independent"),
    );
    let kept: Reply = vault.owner(verbs::PROPOSE, &args, home());
    let id = kept.id;
    assert_eq!(
        vote(&mut vault, &parent, verbs::YES, id, "orphan answer", home()),
        ReplyState::Kept
    );
    vault.erase(&link(id, 1), home());
    let snap = vault.host().gate().store_snapshot();
    assert!(snap.get(&person(&parent)).is_some());
    assert_eq!(snap.scan(&kinds::DECISION, &parts(id)).len(), 2);
    let which = WhichArgs { id };
    let read: ReadReply = vault.owner(verbs::READ, &which, home());
    assert_eq!(read.summary.parent_count, 1);
    assert!(read.summary.parents.is_empty());
    assert!(read.decisions.is_empty());
    assert!(read.agreed.is_empty());
    assert!(read.words.is_empty());
    for verb in [verbs::YES, verbs::NO] {
        let answer = vault.call_as(&parent.key, verb, &decision(id, "again"), home());
        assert_eq!(refused(answer).word, words::NOT_PARENT);
    }
    let answer = vault.call_as(&parent.key, verbs::PARENT_COPY, &which, home());
    assert_eq!(refused(answer).word, words::NOT_PARENT);
}
