//! The served floor, run 1, pieces 5 and 6, through the real Gate: a body's draft that names a row's readers is refused
//! by its own word; a row the Gate holds with readers (put here by the commit door that only this crate reaches, as
//! run 2's commit will put one) travels to a second machine, comes back through an image and through a bring-in, and
//! keeps its readers, its bytes, its version and its digests.

use super::bench::*;
use super::item_04_machines::bench_b::{in_step, two_machines_in_step};
use super::item_10_packs::{install_walknote, write_note};
use super::test_pack;
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Refusal;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};
use core_replica::{CarriedRow, MergeRule, Unit, holding_digest};
use core_decls::grant::Holder;
use core_rows::memory::{EntityBody, EntityId};
use core_rows::readers::Readers;
use core_rows::store::{Batch, Draft, Row, RowKey, View};
use std::sync::Arc;

const P: Purpose = Purpose::new("test.gate.readers");

/// A named person, a thread's roster and a band: every term this build knows.
pub(super) fn three_terms() -> Readers {
    Readers::named([Id::of(P, &[b"member-a"])]).meet(&Readers::roster(Id::of(P, &[b"a-thread"]))).meet(&Readers::level(core_rows::scope::level::SENSITIVE))
}

/// A contact the Owner holds, with readers: its key and its draft.
pub(super) fn held_contact() -> (RowKey, Draft) {
    let entity = EntityId::of(&[b"a held contact"]);
    let draft = core_rows::memory::entity_draft(entity, home(), &EntityBody::new(core_memory::KIND_CONTACT, "Ann")).with_readers(Some(three_terms()));
    (draft.key.clone(), draft)
}

/// THE TEST-ONLY WAY TO PUT A ROW WITH READERS: a plan of the Owner's, committed through the commit door that only this
/// crate reaches (`opened_for_its_tests`); no body ran, so no body's draft is judged. A pack reaches neither.
pub(super) fn put_held(gate: &mut Gate, draft: Draft, ms: u64) {
    let owner = *gate.folded.owners().iter().next().expect("the vault has an Owner");
    let call = crate::CallId::of(&[b"put a held row", &ms.to_le_bytes()]);
    let plan = crate::open::plan_of(call, core_base::register::Name::new("memory.put_entity"), Holder::person(owner), crate::types::Origin::Host, crate::types::ReceiptEnd::Applied, Batch::new().put(draft));
    crate::commit::commit_at(gate, plan, at(ms)).unwrap_or_else(|r| panic!("the held row lands: {r}"));
}

fn unit_of(key: &RowKey, row: &Row) -> Unit {
    Unit::Row(CarriedRow::new(key.clone(), row.clone(), MergeRule::LaterStamp, Vec::new()))
}

#[test]
fn servedfloor_a_held_row_travels_and_comes_back_through_an_image_and_a_bring_in_unchanged() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let (key, draft) = held_contact();
    put_held(&mut a, draft, 4_000);
    let on_a = a.store.snapshot().get(&key).expect("the held row stands on machine A");
    assert_eq!(on_a.readers, Some(three_terms()));

    // To the second machine: in format 4, and it lands with its bytes and its version.
    let sent = a.units_for(m, at(4_100));
    let unit = sent.iter().find(|u| matches!(core_replica::decode(u), Ok(Unit::Row(c)) if c.key == key)).expect("A sends the held row");
    assert_eq!(unit[0], core_replica::unit::UNIT_FORMAT_NAMES_READERS);
    in_step(&mut a, &mut b.gate, 4_200);
    let on_b = b.gate.store.snapshot().get(&key).expect("the held row reached machine B");
    assert_eq!(on_b.to_stored(), on_a.to_stored(), "its bytes, readers and stamp unchanged");
    assert_eq!(on_b.version(), on_a.version());
    assert_eq!(holding_digest(&[unit_of(&key, &on_a)]), holding_digest(&[unit_of(&key, &on_b)]), "both digests agree");
    assert_ne!(holding_digest(&[unit_of(&key, &on_a)]), holding_digest(&[unit_of(&key, &on_a.clone().with_readers(None))]), "and say the readers");

    // Back through an image of machine B, landed into an empty store: the restore's stamp clears nothing.
    let file_key = core_secret::FileKey::generate();
    let image = core_replica::copies::seal_image(&b.gate.store.snapshot(), core_replica::copies::ImageForm::Backup, &[], &file_key, None, core_rows::scope::Moment(5_000)).expect("an image");
    let (empty, mut write) = core_store::Store::open_in_memory();
    let stamp = core_rows::store::Stamp { who: Id::of(P, &[b"owner"]), when: core_rows::scope::Moment(1), basis: Id::of(P, &[b"act"]), machine: Id::of(P, &[b"machine c"]) };
    write.apply(core_rows::store::Change::from_batch(Batch::new().put(core_rows::store::storage_id_draft(Id::of(P, &[b"c"]), home())), &stamp)).expect("a first commit");
    let custody = core_replica::copies::KeyCustody::default();
    let kinds: Vec<core_rows::store::KindDecl> = [core_rows::store::kinds(), core_vault::kinds(), core_memory::kinds(), core_schedule::kinds(), core_grant::kinds(), core_replica::kinds()].concat();
    let facts = core_replica::copies::RestoreFacts { kinds: &kinds, custody: &custody, now: core_rows::scope::Moment(5_100), by: Id::of(P, &[b"owner"]), zones: &core_schedule::NO_ZONE };
    let landed = core_replica::copies::land_into_empty(&empty.snapshot(), &image, &file_key, &facts).expect("the image lands");
    write.apply(core_rows::store::Change::from_batch(landed.batch(), &stamp)).expect("applied");
    let restored = empty.snapshot().get(&key).expect("the held row came back from the image");
    assert_eq!((restored.readers.as_ref(), &restored.body), (on_a.readers.as_ref(), &on_a.body));

    // Back through a bring-in of the Owner's export into a third machine, with its first stamp: the same bytes.
    let me = owner(&a);
    let files: std::collections::BTreeMap<String, Vec<u8>> = done_as(call(&mut a, me, "export", "replica.export", &(), vault_place(), at(8_000)));
    let signing = a.signing_key.expect("the owner's key, on the owner's device");
    let fc = Folders::new();
    let mut c = opened(open_in(&fc, crate::open::Start::Joining, at(9_000)));
    let call_id = crate::CallId::of(&[b"bring the held row in"]);
    let presented = core_people::Presented::Key {
        key: a.keystore.public(&signing).expect("the owner's key"),
        signature: a.keystore.sign(&signing, core_people::proof::PURPOSE_CALLER_PROOF, &c.challenge_for(call_id, at(9_100)).message()).expect("it signs"),
    };
    c.bring_in_archive(files, call_id, &presented, at(9_100)).unwrap_or_else(|r| panic!("the owner's archive comes in: {r}"));
    let brought = c.store.snapshot().get(&key).expect("the held row came back from the archive");
    assert_eq!(brought.to_stored(), on_a.to_stored(), "readers, first stamp and bytes unchanged");
    assert_eq!(brought.version(), on_a.version());
}

/// `walknote` whose write names the note's readers: what no body may do.
struct NamesReaders;

impl CompiledBody for NamesReaders {
    fn pin(&self) -> Pin {
        test_pack::declaration().pin()
    }
    fn call(&self, name: &core_base::register::Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let mut answer = test_pack::Body.call(name, cx, view, input, core)?;
        answer.batch.wants = std::mem::take(&mut answer.batch.wants)
            .into_iter()
            .map(|w| match w {
                core_rows::store::Want::Put(d) => core_rows::store::Want::Put(d.with_readers(Some(Readers::named([cx.actor.id])))),
                other => other,
            })
            .collect();
        Ok(answer)
    }
    fn hook(&self, _: &core_base::register::Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

#[test]
fn servedfloor_a_packs_draft_that_names_readers_is_refused_and_lands_nothing() {
    let f = Folders::new();
    let mut gate = opened(open_with(&f, crate::open::Start::OwnersKey, at(1_000), |a| {
        a.compiled = vec![test_pack::declaration()];
        a.bodies = vec![Arc::new(NamesReaders)];
    }));
    install_walknote(&mut gate);
    let (refusal, _) = refused(write_note(&mut gate, "a note naming its readers", "held by me", at(7_200)));
    assert_eq!(refusal.word, crate::commit::words::DRAFT_NAMES_READERS);
    assert!(gate.store.snapshot().get(&test_pack::note_key("held by me")).is_none(), "nothing of the act lands");
}
