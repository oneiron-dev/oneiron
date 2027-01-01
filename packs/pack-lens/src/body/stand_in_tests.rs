//! Public verb calls with Memory rows and held reads that a rooted vault cannot arrange.

use super::LensBody;
use crate::forms::{
    ListArgs, Listed, ListedSlot, ListedSlots, LiveAnswer, RenderArgs, RenderWhat, Slot, SlotsArgs,
    VersionArgs,
};
use crate::tests::file::{file, leaf};
use crate::{PACK, keys, kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{
    EntityBody, EntityId, Filter, Found, MemoryCalls, NewRecord, Query, RecordId, Seen,
    TABLE_ENTITY, WriteContext,
};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, KindDecl, Row, RowKey, View};
use core_pack_api::{
    Answer, BoundEnvelope, CompiledBody, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall,
};
use proofs_host::models::{Rows, call_of_a_person, encode, id, stamp};
use proofs_host::{decode, frame};
use proptest::prelude::*;
use std::collections::BTreeSet;

fn place() -> Place {
    Place::whole_world(id("world"))
}

#[derive(Default)]
struct StandIn {
    body: LensBody,
    rows: Rows,
    document: Option<(Id, String)>,
    live: Option<Id>,
    guard_off: bool,
}

impl StandIn {
    fn add(&mut self, slot: &Slot, when: u64, version: Id) {
        let mut entity = EntityBody::new(kinds::LENS, "lens");
        entity
            .fields
            .insert("slot.pack".into(), slot.pack.to_string());
        entity.fields.insert("slot.view".into(), slot.view.clone());
        entity
            .fields
            .insert("fingerprint".into(), id("reads").to_hex());
        let mut stamp = stamp("proposal");
        stamp.when = Moment(when);
        let row = Row::new(kinds::LENS, place(), stamp, encode(&entity));
        self.rows
            .0
            .insert(RowKey::by_id(TABLE_ENTITY, version), row);
    }

    fn call(&self, verb: Name, args: &impl serde::Serialize) -> Result<Answer, Refusal> {
        let mut cx = call_of_a_person(place(), 2, Default::default());
        cx.settings
            .insert(keys::LIVE_FILLER, Value::Text("stand-in-filler".into()));
        if self.guard_off {
            cx.settings
                .insert(keys::REFUSE_ADDRESSES_IN_LEAVES, Value::Bool(false));
        }
        self.body
            .call(&verb, &cx, &self.rows, &frame(encode(args)), self)
    }
}

impl MemoryCalls for StandIn {
    fn put_record(
        &self,
        _: &dyn View,
        _: &KindDecl,
        _: &WriteContext,
        _: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        unreachable!()
    }
    fn archive(&self, _: &dyn View, _: &WriteContext, _: &RowKey) -> Result<Batch, Refusal> {
        Ok(Batch::new())
    }
    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        view.get(key)
    }
    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        view.scan(table, &[])
            .into_iter()
            .filter(|(_, row)| filter.selects(row))
            .take(if limit == 0 { usize::MAX } else { limit })
            .map(|(key, row)| Seen {
                key: RowKey::new(table.clone(), key),
                row,
            })
            .collect()
    }
    fn plain_search(&self, _: &dyn View, _: &Query) -> Vec<Found> {
        unreachable!()
    }
    fn read_document(&self, _: &dyn View, entity: EntityId) -> Option<String> {
        self.document
            .as_ref()
            .filter(|(version, _)| *version == entity.0)
            .map(|(_, doc)| doc.clone())
    }
}

impl CoreCalls for StandIn {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Held(HeldAct(id("held")))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Answered(encode(&LiveAnswer { version: self.live }))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self
    }
}

#[test]
fn a_reader_shown_a_versions_row_and_not_its_document_cannot_withdraw_the_version_that_is_live_for_its_slot()
 {
    let version = id("version");
    let mut core = StandIn::default();
    core.add(
        &Slot {
            pack: PACK,
            view: "view".into(),
        },
        1,
        version,
    );
    let args = VersionArgs { version };
    core.live = Some(version);
    assert_eq!(
        core.call(verbs::WITHDRAW, &args).unwrap_err().word,
        words::VERSION_LIVE
    );
    for live in [Some(id("another version")), None] {
        core.live = live;
        assert_eq!(
            core.call(verbs::WITHDRAW, &args).unwrap().ends_in,
            Some(words::WITHDRAWN)
        );
    }
}

#[test]
fn a_drawing_whose_inner_read_is_held_waits_on_that_act_and_answers_no_rows() {
    let version = id("version");
    let mut core = StandIn::default();
    let file = file(vec![], &["notes"]);
    core.add(&file.slot, 1, version);
    core.document = Some((version, serde_json::to_string(&file).unwrap()));
    let args = RenderArgs {
        what: RenderWhat::Version(version),
        surface: String::new(),
        if_none_match: None,
    };
    let answer = core.call(verbs::RENDER, &args).unwrap();
    assert_eq!(answer.waits_on, Some(HeldAct(id("held"))));
    assert!(answer.output.is_empty());
}

#[test]
fn a_tree_whose_leaf_holds_an_address_is_refused_while_the_guard_is_on() {
    let mut core = StandIn::default();
    let with = |text| file(vec![leaf("a", text, None)], &[]);
    let address = with("see https://example.org/track.png for more");
    let refusal = core.call(verbs::CHECK, &address).unwrap_err();
    assert_eq!(refusal.word, words::ADDRESS_IN_LEAF);
    assert!(
        refusal
            .why
            .contains(keys::REFUSE_ADDRESSES_IN_LEAVES.as_str()),
        "{}",
        refusal.why
    );
    core.call(verbs::CHECK, &with("every note")).unwrap();
    core.guard_off = true;
    core.call(verbs::CHECK, &address).unwrap();
}

proptest! {
    #[test]
    fn pages_partition_standing_slots_newest_first_with_each_slots_newest_version(
        entries in prop::collection::vec((0usize..8, 0u64..16, any::<u32>()), 0..40),
        page_size in 1usize..6,
    ) {
        let mut core = StandIn::default();
        let hidden = Slot { pack: PACK, view: "not-visible".into() };
        core.add(&hidden, 20, id("other place"));
        core.add(&hidden, 21, id("other kind"));
        let row = |which| RowKey::by_id(TABLE_ENTITY, id(which));
        core.rows.0.get_mut(&row("other place")).unwrap().place = Place::whole_world(id("away"));
        core.rows.0.get_mut(&row("other kind")).unwrap().kind = Name::new("notes.entry");

        let mut ordered = Vec::new();
        for (i, (idx, when, seed)) in entries.into_iter().enumerate() {
            let pack = if idx % 2 == 0 { Name::new("notes") } else { Name::new("tasks") };
            let slot = Slot { pack, view: format!("view_{idx}") };
            let version = id(&format!("version-{i}-{seed}"));
            core.add(&slot, when, version);
            ordered.push((when, version, slot));
        }
        ordered.sort_by(|a,b| b.0.cmp(&a.0).then(a.1.to_stored().cmp(&b.1.to_stored())));
        let mut seen = BTreeSet::new();
        let mut expected = Vec::new();
        for (_, version, slot) in ordered {
            if seen.insert(slot.clone()) {
                let args = ListArgs { slot: slot.clone(), after: None, count: Some(1) };
                let list: Listed = decode(&core.call(verbs::LIST, &args).unwrap().output);
                prop_assert_eq!(list.versions[0].version, version);
                expected.push(ListedSlot { pack: slot.pack, view: slot.view, version });
            }
        }
        let slots = |after, count| -> ListedSlots {
            let args = SlotsArgs { after, count: Some(count as u32) };
            decode(&core.call(verbs::SLOTS, &args).unwrap().output)
        };
        let mut remaining = expected.as_slice();
        let mut after = None;
        loop {
            let page = slots(after, page_size);
            let (part, rest) = remaining.split_at(remaining.len().min(page_size));
            prop_assert_eq!(&page.slots, part);
            prop_assert_eq!(page.more, !rest.is_empty());
            if !page.more {
                break;
            }
            after = page.slots.last().map(|s| s.version);
            remaining = rest;
        }
        for (cursor, count, more) in [
            (Some(id("never-standing")), page_size, false),
            (None, 0, !expected.is_empty()),
        ] {
            let page = slots(cursor, count);
            prop_assert!(page.slots.is_empty());
            prop_assert_eq!(page.more, more);
        }
    }
}
