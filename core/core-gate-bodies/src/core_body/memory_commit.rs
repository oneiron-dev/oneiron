//! One work act. Only the keys of successful earlier items are in scope; their
//! writes stay in the act's view until the entire batch can be handed to Gate.
use super::super::words;
use super::*;
use crate::types::CoreVerbFn;
use core_base::fingerprint::Purpose;
use core_gate_read::overlay::Overlay;
use core_memory::WriterClass;
use core_pack_api::ActInput;
use core_rows::memory::{TABLE_ENTITY, claim_of_key};
use core_rows::scope::ScopeValue;
use core_rows::store::{Batch, Op, ReaderRule, RowIndex, Stamp, Want};
use std::collections::BTreeSet;

pub const VAULT_COMMIT: Name = Name::new("vault.commit");
const F_ARGS: Name = Name::new("vault.commit_args");
const F_KEYS: Name = Name::new("vault.commit_keys");
const MAX_COMMIT_ITEMS: usize = 256;
const PURPOSE_COMMIT_ITEM: Purpose = Purpose::new("memory.vault_commit.item");

pub(super) fn verb() -> CoreVerb {
    CoreVerb {
        decl: write(
            VAULT_COMMIT,
            F_ARGS,
            F_KEYS,
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            powers::WORK,
        ),
        run: commit,
    }
}

pub(super) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<VaultCommitArgs>(F_ARGS);
    w.form::<Vec<RowKey>>(F_KEYS);
}

#[derive(Serialize, Deserialize)]
pub struct VaultCommitArgs {
    pub items: Vec<CommitItem>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityRef {
    Id(EntityId),
    Item(usize),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyRef {
    Key(RowKey),
    Item(usize),
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommitItem {
    PutRecord(PutRecord),
    PutEntity(PutEntity),
    StateClaim(StateClaim),
    SupersedeClaim(SupersedeClaim),
    WithdrawClaim(WithdrawClaim),
    PutEdge(PutEdge),
}

#[derive(Serialize, Deserialize)]
pub struct PutRecord {
    kind: Name,
    text: String,
    fields: BTreeMap<String, String>,
    source: Source,
    level: u8,
    written_from: Vec<KeyRef>,
    origin: Vec<u8>,
    // Unlike the standalone form, an item must encode even a missing
    // moment: the next byte may belong to the following item.
    #[serde(default)]
    occurred: Option<Moment>,
}

#[derive(Serialize, Deserialize)]
pub struct PutEntity {
    kind: Name,
    origin: Vec<u8>,
    label: String,
    fields: BTreeMap<String, String>,
    level: u8,
    written_from: Vec<KeyRef>,
}

#[derive(Serialize, Deserialize)]
pub struct StateClaim {
    kind: Name,
    subject: EntityRef,
    predicate: Name,
    value: String,
    holds: Window,
    source: Source,
    stake: Stake,
    level: u8,
    written_from: Vec<KeyRef>,
    origin: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub struct SupersedeClaim {
    replaces: KeyRef,
    kind: Name,
    subject: EntityRef,
    predicate: Name,
    value: String,
    holds: Window,
    source: Source,
    stake: Stake,
    level: u8,
    written_from: Vec<KeyRef>,
    origin: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub struct WithdrawClaim {
    claim: KeyRef,
}

#[derive(Serialize, Deserialize)]
pub struct PutEdge {
    from: EntityRef,
    to: EntityRef,
    relation: Name,
    #[serde(default)]
    weight: Option<f32>,
    level: u8,
    written_from: Vec<KeyRef>,
}

fn invalid(why: impl Into<String>) -> Refusal {
    Refusal::new(words::INPUT_UNREADABLE, why)
}

fn earlier(keys: &[RowKey], index: usize) -> Result<&RowKey, Refusal> {
    keys.get(index)
        .ok_or_else(|| invalid(format!("item {index} is not an earlier item")))
}

impl EntityRef {
    fn resolve(self, keys: &[RowKey]) -> Result<EntityId, Refusal> {
        match self {
            Self::Id(id) => Ok(id),
            Self::Item(i) => {
                let key = earlier(keys, i)?;
                if key.table == TABLE_ENTITY
                    && let Some(id) = Id::from_stored(&key.key)
                {
                    return Ok(EntityId(id));
                }
                Err(invalid(format!("item {i} did not produce an entity")))
            }
        }
    }
}

impl KeyRef {
    fn resolve(self, keys: &[RowKey]) -> Result<RowKey, Refusal> {
        match self {
            Self::Key(key) => Ok(key),
            Self::Item(i) => earlier(keys, i).cloned(),
        }
    }

    fn resolve_claim(self, keys: &[RowKey]) -> Result<ClaimRef, Refusal> {
        let (subject, id) =
            claim_of_key(&self.resolve(keys)?).ok_or_else(|| invalid("expected a claim key"))?;
        Ok(ClaimRef { subject, id })
    }
}

// Every item runs under the batch's single act id; an empty origin gets a
// deterministic per-item id so siblings cannot collide in the staged overlay.
fn item_origin(act: Id, index: usize, origin: Vec<u8>) -> Vec<u8> {
    if origin.is_empty() {
        Id::of(
            PURPOSE_COMMIT_ITEM,
            &[&act.to_stored(), &(index as u64).to_be_bytes()],
        )
        .to_stored()
        .to_vec()
    } else {
        origin
    }
}

// Run the original bodies, not nested Gate calls. They judge the resolved
// inputs exactly as for a single write, under this act's place and writer.
fn step(
    cx: &ActContext,
    view: &dyn View,
    facts: &CoreFacts<'_>,
    writer: WriterClass,
    keys: &[RowKey],
    index: usize,
    item: CommitItem,
) -> Result<(RowKey, Batch), Refusal> {
    let source_of = |source| match writer {
        WriterClass::Agent => Source::Generated,
        _ => source,
    };
    let sources = |refs: Vec<KeyRef>| {
        refs.into_iter()
            .map(|r| r.resolve(keys))
            .collect::<Result<Vec<_>, _>>()
    };
    let run = |body: CoreVerbFn, args| {
        let frame = ActInput {
            place: Some(cx.place),
            args,
            ..ActInput::default()
        };
        body(cx, view, &frame.encode(), facts)
    };
    let claim = |c: StateClaim| -> Result<_, Refusal> {
        Ok(StateClaimInput {
            kind: c.kind,
            subject: c.subject.resolve(keys)?,
            predicate: c.predicate,
            value: c.value,
            holds: c.holds,
            source: source_of(c.source),
            stake: c.stake,
            level: c.level,
            written_from: sources(c.written_from)?,
            origin: item_origin(cx.act, index, c.origin),
        })
    };
    let result = match item {
        CommitItem::PutRecord(r) => {
            check_kind(cx, facts, &r.kind)?;
            run(
                put_record,
                encode(&PutRecordInput {
                    kind: r.kind,
                    text: r.text,
                    fields: r.fields,
                    source: source_of(r.source),
                    level: r.level,
                    written_from: sources(r.written_from)?,
                    origin: item_origin(cx.act, index, r.origin),
                    occurred: r.occurred,
                }),
            )
        }
        CommitItem::PutEntity(e) => {
            check_kind(cx, facts, &e.kind)?;
            run(
                put_entity,
                encode(&PutEntityInput {
                    kind: e.kind,
                    origin: item_origin(cx.act, index, e.origin),
                    label: e.label,
                    fields: e.fields,
                    level: e.level,
                    written_from: sources(e.written_from)?,
                }),
            )
        }
        CommitItem::StateClaim(c) => run(state_claim, encode(&claim(c)?)),
        CommitItem::SupersedeClaim(c) => {
            let old = c.replaces.resolve_claim(keys)?;
            let claim = claim(StateClaim {
                kind: c.kind,
                subject: c.subject,
                predicate: c.predicate,
                value: c.value,
                holds: c.holds,
                source: c.source,
                stake: c.stake,
                level: c.level,
                written_from: c.written_from,
                origin: c.origin,
            })?;
            if old.subject != claim.subject {
                return Err(Refusal::new(
                    core_memory::words::NOT_THE_SAME_BELIEF,
                    "a replacement must name the same subject",
                ));
            }
            run(
                supersede_claim,
                encode(&SupersedeClaimInput { old: old.id, claim }),
            )
        }
        CommitItem::WithdrawClaim(w) => run(withdraw_claim, encode(&w.claim.resolve_claim(keys)?)),
        CommitItem::PutEdge(e) => run(
            put_edge,
            encode(&PutEdgeInput {
                from: e.from.resolve(keys)?,
                to: e.to.resolve(keys)?,
                relation: e.relation,
                weight: e.weight,
                level: e.level,
                written_from: sources(e.written_from)?,
            }),
        ),
    }?;
    let key =
        postcard::from_bytes(&result.output).expect("each Memory write answers with a RowKey");
    Ok((key, result.batch))
}

// Apply the claim kind ownership rule to record and entity puts too.
fn check_kind(cx: &ActContext, facts: &CoreFacts<'_>, kind: &Name) -> Result<(), Refusal> {
    if let Some(pack) = facts.tables.kinds.owner_of(kind)
        && *pack != core_pack::CORE
        && !cx.is_own_act_of(pack)
        && facts.called_by != Some(pack)
    {
        return Err(Refusal::new(
            words::ROW_OF_A_PACKS_KIND,
            format!("only {pack} can put a row of kind {kind}"),
        ));
    }
    Ok(())
}

// Overlay merges reads and indexes, but has no caller of its own. Keep the
// original view's per-row judgement, including the other holders on the call.
struct Staged<'a> {
    base: &'a dyn View,
    rows: Overlay<'a>,
}

impl View for Staged<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.rows.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.rows.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.base.seq()
    }
    fn indexed(&self, index: &RowIndex, under: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        self.rows.indexed(index, under)
    }
    fn callers_value(&self, key: &RowKey) -> Option<ScopeValue> {
        self.base.callers_value(key)
    }
    fn kind_of(&self, kind: &Name) -> Option<ReaderRule> {
        self.base.kind_of(kind)
    }
    fn document_admitted(&self, entity: EntityId) -> bool {
        self.rows.document_admitted(entity)
    }
    fn row_admitted_for_all_holders(&self, key: &RowKey) -> Option<bool> {
        self.rows.row_admitted_for_all_holders(key)
    }
}

fn commit(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let VaultCommitArgs { items } = args(&verb().decl, cx, input)?;
    if items.is_empty() || items.len() > MAX_COMMIT_ITEMS {
        return Err(invalid(format!(
            "vault.commit takes 1 to {MAX_COMMIT_ITEMS} items"
        )));
    }
    let at = |i, r: Refusal| Refusal::new(r.word, format!("item {i}: {}", r.why));
    let writer = write_context(cx, facts).map_err(|r| at(0, r))?.writer;
    let stamp = Stamp {
        who: writer.id,
        when: cx.at,
        basis: cx.act,
        machine: facts.machine,
    };
    let mut staged = Staged {
        base: view,
        rows: Overlay::keeping(core_memory::LINEAGE_BY_SOURCE, view),
    };
    let mut keys = Vec::with_capacity(items.len());
    let mut batch = Batch::new();
    let mut written = BTreeSet::new();
    for (i, item) in items.into_iter().enumerate() {
        let (key, mut part) =
            step(cx, &staged, facts, writer.class, &keys, i, item).map_err(|r| at(i, r))?;
        // Expectations on staged rows were already judged against this prefix,
        // not against the store. Stage with the real writer and recording time
        // so later visibility checks and source marks see the same stamp.
        part.expects.retain(|e| !written.contains(&e.key));
        for want in &part.wants {
            let op = match want {
                Want::Put(d) => {
                    written.insert(d.key.clone());
                    let (key, row) = d.clone().stamped(&stamp);
                    Op::Put { key, row }
                }
                Want::Delete(key) => {
                    written.insert(key.clone());
                    Op::Delete { key: key.clone() }
                }
                Want::Owe { .. } => continue,
            };
            staged.rows.lay(&[op]);
        }
        keys.push(key);
        batch = batch.and(part);
    }
    // A claim may be closed again or an index updated by several items.
    // Commit only the final state of each key, retaining all work requests.
    batch.wants.reverse();
    batch.wants.retain(|w| match w {
        Want::Put(d) => written.remove(&d.key),
        Want::Delete(k) => written.remove(k),
        Want::Owe { .. } => true,
    });
    batch.wants.reverse();
    Ok(answer(&keys, batch))
}
