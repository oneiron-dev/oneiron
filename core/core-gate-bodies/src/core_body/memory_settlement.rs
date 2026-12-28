//! Memory's checked moves for the consolidation planner. Core verbs see the store;
//! positive reads still go through the caller's write judge. A negative check
//! (nothing waits) must never run on the planner's filtered list of claims.
use super::*;
use core_memory::words::{
    CHANGED_SINCE as CHANGED, INPUT_UNREADABLE as BAD, NOT_ARCHIVABLE as BUSY,
    NOT_ONE_PLACE as APART, NOT_SHOWN, SETTING_UNREADABLE, SOURCE_MOVED as MOVED,
};
use core_memory::{
    ApprovalState, BeliefState, ClaimBody, PresenceState, SourceMark, WriteContext, WriterClass,
    moves, shapes::KIND_CLAIM,
};
use core_pack_api::SettlementDecl;
use core_rows::memory::{TABLE_CLAIM, claim_of_key};
use core_rows::store::{Batch, Draft, Stamp, Want};
use std::collections::BTreeSet;

const F_DERIVE: Name = Name::new("memory.derived_items");
const F_ROUND: Name = Name::new("memory.derived_round");
const F_REVERT: Name = Name::new("memory.revert_asked");
const F_REVERTED: Name = Name::new("memory.reverted");

type Revert = (RowKey, Option<u32>);
type Reverted = (Vec<u32>, Vec<(u32, Stayed)>);
#[derive(Clone, Copy, Serialize, Deserialize)]
enum Stayed {
    LaterClaimRestsOnIt,
    ResolvedAnswerNamesIt,
    WroteNothing,
}

pub(super) fn forms(w: &mut impl core_pack_api::forms::FormWalker) {
    w.form::<Derive>(F_DERIVE);
    w.form::<Round>(F_ROUND);
    w.form::<Revert>(F_REVERT);
    w.form::<Reverted>(F_REVERTED);
}

fn checked(name: Name, input: Name, output: Name, undo: Undo) -> VerbDecl {
    write(
        name,
        input,
        output,
        classes::REVERSIBLE_WORK,
        undo,
        powers::WORK,
    )
}

pub(super) fn derive_verb() -> CoreVerb {
    CoreVerb {
        decl: checked(DERIVE_BATCH, F_DERIVE, F_ROUND, Undo::Unstated),
        run: derive,
    }
}
pub(super) fn revert_verb() -> CoreVerb {
    CoreVerb {
        decl: checked(REVERT_CLAIM, F_REVERT, F_REVERTED, Undo::Unstated),
        run: revert,
    }
}
pub(super) fn archive_verb() -> CoreVerb {
    CoreVerb {
        decl: checked(
            ARCHIVE_CLAIM_CHECKED,
            F_ROW_KEY,
            F_ROW_KEY,
            Undo::ByVerb { verb: RESTORE },
        ),
        run: archive_checked,
    }
}

fn refuse(word: Name) -> Refusal {
    Refusal::new(
        word,
        "the claim or its sources do not meet the conditions of this move",
    )
}

fn bookkeeping_source(class: WriterClass) -> Source {
    match class {
        WriterClass::Outside => Source::ToolOutput,
        _ => Source::Inferred,
    }
}

struct Lane<'a, 'f> {
    cx: &'a ActContext,
    view: &'a dyn View,
    facts: &'a CoreFacts<'f>,
    settlement: &'f SettlementDecl,
    writer: WriteContext,
    stamp: Stamp,
}

impl<'a, 'f> Lane<'a, 'f> {
    fn new(
        cx: &'a ActContext,
        view: &'a dyn View,
        facts: &'a CoreFacts<'f>,
    ) -> Result<Self, Refusal> {
        // Only the calling pack's validated declaration can select kinds and policy keys.
        let settlement = facts
            .called_by
            .and_then(|caller| facts.tables.settlements.get(caller))
            .ok_or_else(|| refuse(super::super::words::ROW_OF_A_PACKS_KIND))?;
        let writer = write_context(cx, facts)?;
        let stamp = Stamp {
            who: writer.writer.id,
            when: cx.at,
            basis: cx.act,
            machine: facts.machine,
        };
        Ok(Self {
            cx,
            view,
            facts,
            settlement,
            writer,
            stamp,
        })
    }

    fn shown(&self, key: &RowKey) -> Result<Row, Refusal> {
        if matches!(
            core_memory::lineage_held(self.view, key),
            core_memory::Held::Unreadable
        ) {
            return Err(refuse(NOT_SHOWN));
        }
        let row = core_memory::write_target(
            self.view,
            &callers_value(self.view, self.cx, key),
            key,
            false,
        )
        .map_err(|_| refuse(NOT_SHOWN))?;
        if core_memory::presence(self.view, key) != Some(PresenceState::Shown) {
            return Err(refuse(NOT_SHOWN));
        }
        Ok(row)
    }

    fn pinned(&self, at: &At, wider: bool) -> Result<Row, Refusal> {
        let row = self.shown(&at.key)?;
        if row.place != self.cx.place && !(wider && self.cx.place.is_inside(&row.place)) {
            return Err(refuse(APART));
        }
        if row.version() != at.version {
            return Err(refuse(MOVED));
        }
        Ok(row)
    }

    fn checked_claim(
        &self,
        key: &RowKey,
        verb: &Name,
    ) -> Result<(Row, ClaimBody, ClaimId), Refusal> {
        let (subject, id) = claim_of_key(key).ok_or_else(|| refuse(NOT_SHOWN))?;
        let row = self.shown(key)?;
        inside_act_place(self.cx, &row.place)?;
        not_a_packs_claim_kind(self.cx, self.facts, &row.kind, verb)?;
        let claim = row
            .read::<ClaimBody>()
            .filter(|c| c.subject == subject)
            .ok_or_else(|| refuse(NOT_SHOWN))?;
        Ok((row, claim, id))
    }

    fn head(&self, at: &At, kind: &Name) -> Result<(ClaimBody, ClaimId), Refusal> {
        let (row, body, id) = self.checked_claim(&at.key, &DERIVE_BATCH)?;
        if row.kind != *kind
            || row.place != self.cx.place
            || row.version() != at.version
            || body.belief != BeliefState::Believed
            || body.approval != ApprovalState::Approved
        {
            return Err(refuse(CHANGED));
        }
        self.lineage(std::slice::from_ref(&at.key))?;
        Ok((body, id))
    }

    // An unreadable row or a lost default can yield a substitute value. That
    // is not evidence that closing or archiving a claim is permitted.
    fn policy(&self, key: &Name) -> Result<core_decls::setting::Value, Refusal> {
        let setting = core_setting::value_in_force(
            self.view,
            &self.facts.tables.keys,
            key,
            &core_setting::ReadAt::vault(),
        )
        .map_err(|_| refuse(SETTING_UNREADABLE))?;
        match setting.source {
            core_setting::Source::Default
            | core_setting::Source::Row(_)
            | core_setting::Source::Pin(_) => Ok(setting.value),
            _ => Err(refuse(SETTING_UNREADABLE)),
        }
    }

    // A held decision may outlive the Setting the planner read. The same
    // restriction guards replacement, conflict settlement and demotion.
    fn may_close(&self, claim: &ClaimBody, resolving: bool) -> Result<(), Refusal> {
        // Only an explicit human verdict may set aside a person's statement.
        if claim.writer.class == WriterClass::Human
            && claim.source == Source::UserStated
            && !(resolving && self.writer.writer.class == WriterClass::Human)
        {
            return Err(refuse(CHANGED));
        }
        let unreadable = || refuse(SETTING_UNREADABLE);
        let protected = self.policy(&self.settlement.access_restricting_predicates)?;
        let names = protected.as_text().ok_or_else(unreadable)?;
        if names
            .split(',')
            .any(|s| s.trim() == claim.predicate.as_str())
        {
            let lift = self.policy(&self.settlement.conflict_may_lift_restriction)?;
            if !lift.as_bool().ok_or_else(unreadable)? {
                return Err(refuse(CHANGED));
            }
        }
        Ok(())
    }

    // An Owner's write_target may reach even a sealed row. Require positive,
    // known readings of every source as well as the writer's authority.
    fn lineage(&self, keys: &[RowKey]) -> Result<(), Refusal> {
        let lineage = core_memory::lineage_for(self.view, keys)?;
        if keys.is_empty() || lineage.sealed.is_some() {
            return Err(refuse(NOT_SHOWN));
        }
        for (key, mark) in lineage.sources {
            if mark == SourceMark::Unknown {
                return Err(refuse(NOT_SHOWN));
            }
            self.shown(&key)?;
        }
        Ok(())
    }

    fn sources(&self, pins: &[At]) -> Result<Vec<RowKey>, Refusal> {
        let mut keys = BTreeSet::new();
        for (i, pin) in pins.iter().enumerate() {
            self.pinned(pin, i != 0)?;
            keys.insert(pin.key.clone());
        }
        let keys: Vec<_> = keys.into_iter().collect();
        self.lineage(&keys)?;
        Ok(keys)
    }
}

// The positional forms of the three nested calls. Only keys, ids and results
// cross back; no text from the request is stored in the round.
#[derive(Clone, Serialize, Deserialize)]
struct At {
    key: RowKey,
    version: Id,
}

#[derive(Serialize, Deserialize)]
struct Fact {
    subject: At,
    predicate: String,
    value: String,
    evidence: Source,
    sources: Vec<At>,
}

#[derive(Serialize, Deserialize)]
enum Item {
    Claim(Fact),
    Evidence(At, Vec<At>),
    Replace(At, Fact),
    Propose(At, Fact),
    Marker(Vec<At>, Vec<Fact>),
    Demote(At),
    Resolve(At, Option<RowKey>, String),
}

#[derive(Serialize, Deserialize)]
struct Derive {
    round: Id,
    count: u32,
    items: Vec<(Vec<u32>, Item)>,
}

#[derive(Clone, Serialize, Deserialize)]
enum Landed {
    Claim(RowKey),
    Evidence(RowKey),
    Replaced(RowKey, RowKey),
    Proposed(RowKey, RowKey),
    Marker(RowKey, Vec<RowKey>),
    Demoted(RowKey),
    // Answer, open marker, withdrawn losers, and any irreversible approval change.
    Resolved(RowKey, RowKey, Vec<RowKey>, bool),
}

#[derive(Serialize, Deserialize)]
struct Round {
    record: Id,
    count: u32,
    items: Vec<(Vec<u32>, Result<Landed, (u32, Name)>)>,
}
fn origin(cx: &ActContext, index: u32, part: u32) -> Vec<u8> {
    encode(&(cx.act, index, part))
}

struct Step {
    landed: Landed,
    batch: Batch,
    from: Vec<RowKey>,
}

impl Lane<'_, '_> {
    fn fact(&self, f: Fact, index: u32, part: u32) -> Result<NewClaim, Refusal> {
        let row = self.pinned(&f.subject, true)?;
        let subject = Id::from_stored(&f.subject.key.key)
            .filter(|_| {
                f.subject.key.table == core_memory::TABLE_ENTITY
                    && row.read::<EntityBody>().is_some()
            })
            .map(EntityId)
            .ok_or_else(|| refuse(NOT_SHOWN))?;
        let mut written_from = self.sources(&f.sources)?;
        if !written_from.contains(&f.subject.key) {
            written_from.push(f.subject.key);
        }
        self.lineage(&written_from)?;
        let predicate = Name::parse(&f.predicate).map_err(|_| refuse(BAD))?;
        if f.value.trim().is_empty() {
            return Err(refuse(BAD));
        }
        let source = match f.evidence {
            Source::Generated if self.writer.writer.class == WriterClass::Human => Source::Inferred,
            other => other,
        };
        Ok(NewClaim {
            subject,
            predicate,
            value: f.value,
            holds: Window::ALWAYS,
            source,
            stake: Stake::Ordinary,
            level: core_rows::scope::level::PRIVATE,
            place: self.cx.place,
            written_from,
            origin: origin(self.cx, index, part),
        })
    }

    fn state(
        &self,
        view: &dyn View,
        kind: Name,
        new: NewClaim,
    ) -> Result<(RowKey, Batch), Refusal> {
        not_a_packs_claim_kind(self.cx, self.facts, &kind, &DERIVE_BATCH)?;
        let subject = new.subject;
        let decl = kind_decl(self.facts, &kind)?;
        let (id, batch) = core_memory::state_claim_holding_outside(
            view,
            decl,
            &self.writer,
            new,
            hold_outside_claims(self.view, self.facts),
        )?;
        Ok((claim_key(subject, id), batch))
    }

    fn replace(
        &self,
        view: &dyn View,
        head: At,
        fact: Fact,
        i: u32,
        propose: bool,
    ) -> Result<Step, Refusal> {
        let (old, id) = self.head(&head, &KIND_CLAIM)?;
        let mut new = self.fact(fact, i, 0)?;
        if old.subject != new.subject || old.predicate != new.predicate {
            return Err(refuse(CHANGED));
        }
        new.written_from.push(head.key.clone());
        let from = new.written_from.clone();
        self.lineage(&from)?;
        let kind = kind_decl(self.facts, &KIND_CLAIM)?;
        let (by, approval, batch) = if propose {
            let (by, batch) = moves::propose_claim(view, kind, &self.writer, id, new)?;
            (by, ApprovalState::Proposed, batch)
        } else {
            self.may_close(&old, false)?;
            moves::supersede_with_approval(
                view,
                kind,
                &self.writer,
                id,
                new,
                hold_outside_claims(self.view, self.facts),
            )?
        };
        let key = claim_key(old.subject, by);
        let landed = match approval {
            ApprovalState::Proposed => Landed::Proposed(head.key, key),
            ApprovalState::Approved => Landed::Replaced(head.key, key),
            _ => return Err(refuse(CHANGED)),
        };
        Ok(Step {
            landed,
            batch,
            from,
        })
    }

    fn marker(
        &self,
        view: &dyn View,
        heads: Vec<At>,
        facts: Vec<Fact>,
        index: u32,
        bad: &mut usize,
    ) -> Result<Step, Refusal> {
        let mut members = Vec::new();
        let mut made = Vec::new();
        let mut batch = Batch::new();
        let mut identity = None;
        for (i, fact) in facts.into_iter().enumerate() {
            *bad = i;
            let new = self.fact(fact, index, i as u32 + 1)?;
            let name = (new.subject, new.predicate.clone());
            if identity
                .replace(name.clone())
                .is_some_and(|prior| prior != name)
            {
                return Err(refuse(BAD));
            }
            let over = moves::claims_in_batch(view, &batch, &self.stamp);
            let (key, put) = self.state(&over, KIND_CLAIM, new)?;
            drop(over);
            members.push(key.clone());
            made.push(key);
            batch = batch.and(put);
        }
        let (subject, predicate) = identity.ok_or_else(|| refuse(BAD))?;
        for at in heads {
            let row = self.pinned(&at, false)?;
            if row.kind != KIND_CLAIM
                || !row.read::<ClaimBody>().is_some_and(|c| {
                    c.subject == subject
                        && c.predicate == predicate
                        && c.belief == BeliefState::Believed
                        && c.approval == ApprovalState::Approved
                })
            {
                return Err(refuse(CHANGED));
            }
            batch = batch.expect(
                at.key.clone(),
                core_rows::store::Expected::Version(at.version),
            );
            members.push(at.key);
        }
        if members.len() < 2 {
            return Err(refuse(BAD));
        }
        let open = &self.settlement.conflict_open;
        let marker = NewClaim {
            subject,
            predicate: open.clone(),
            value: String::new(),
            holds: Window::ALWAYS,
            source: bookkeeping_source(self.writer.writer.class),
            stake: Stake::Ordinary,
            level: core_rows::scope::level::PRIVATE,
            place: self.cx.place,
            written_from: members,
            origin: origin(self.cx, index, 0),
        };
        not_a_packs_claim_kind(self.cx, self.facts, open, &DERIVE_BATCH)?;
        let kind = kind_decl(self.facts, open)?;
        let over = moves::claims_in_batch(view, &batch, &self.stamp);
        let (id, put) = moves::state_settlement_bookkeeping(&over, kind, &self.writer, marker)?;
        drop(over);
        let key = claim_key(subject, id);
        Ok(Step {
            // The journal inherits every member through the approved marker. It
            // cannot itself cite a proposal as evidence.
            from: vec![key.clone()],
            landed: Landed::Marker(key, made),
            batch: batch.and(put),
        })
    }

    // Each move reads the index and claims left by the earlier moves in this act.
    fn append(
        &self,
        view: &dyn View,
        batch: Batch,
        write: impl FnOnce(&dyn View) -> Result<Batch, Refusal>,
    ) -> Result<Batch, Refusal> {
        let next = write(&moves::claims_in_batch(view, &batch, &self.stamp))?;
        Ok(batch.and(next))
    }

    fn withdraw(&self, view: &dyn View, at: &At, resolving: bool) -> Result<Batch, Refusal> {
        let (c, id) = self.head(at, &KIND_CLAIM)?;
        self.may_close(&c, resolving)?;
        core_memory::withdraw_claim(view, &self.writer, c.subject, id)
    }

    fn decide_proposal(
        &self,
        view: &dyn View,
        key: &RowKey,
        winner: bool,
    ) -> Result<Batch, Refusal> {
        let (row, c, id) = self.checked_claim(key, &DERIVE_BATCH)?;
        if row.kind != KIND_CLAIM || (winner && self.writer.writer.class != WriterClass::Human) {
            return Err(refuse(CHANGED));
        }
        if winner {
            let kind = kind_decl(self.facts, &KIND_CLAIM)?;
            core_memory::accept_claim(view, kind, &self.writer, c.subject, id)
        } else {
            core_memory::reject_claim(view, c.subject, id)
        }
    }

    fn resolve(
        &self,
        view: &dyn View,
        marker: At,
        keep: Option<RowKey>,
        value: String,
    ) -> Result<Step, Refusal> {
        let (open, id) = self.head(&marker, &self.settlement.conflict_open)?;
        let members = core_memory::lineage_of(self.view, &marker.key)
            .ok_or_else(|| refuse(NOT_SHOWN))?
            .written_from;
        let mut live = BTreeMap::new();
        for key in members {
            let row = self.shown(&key)?;
            let c = row.read::<ClaimBody>().ok_or_else(|| refuse(NOT_SHOWN))?;
            if c.subject != open.subject || row.place != self.cx.place {
                return Err(refuse(APART));
            }
            if c.belief == BeliefState::Believed
                && c.approval != ApprovalState::Rejected
                && c.holds_at(self.cx.at)
            {
                live.insert(key, (row.version(), c.approval));
            }
        }
        if live.len() < 2 || keep.as_ref().is_some_and(|k| !live.contains_key(k)) {
            return Err(refuse(CHANGED));
        }
        let from = vec![marker.key.clone()];
        self.lineage(&from)?;
        let answer_kind = &self.settlement.conflict_resolved;
        let resolved = NewClaim {
            subject: open.subject,
            predicate: answer_kind.clone(),
            value,
            holds: Window::ALWAYS,
            source: bookkeeping_source(self.writer.writer.class),
            stake: Stake::Ordinary,
            level: open.level,
            place: self.cx.place,
            written_from: from.clone(),
            origin: origin(self.cx, 0, 0),
        };
        not_a_packs_claim_kind(self.cx, self.facts, answer_kind, &DERIVE_BATCH)?;
        let kind = kind_decl(self.facts, answer_kind)?;
        let (answer, mut batch) =
            moves::state_settlement_bookkeeping(view, kind, &self.writer, resolved)?;
        let key = claim_key(open.subject, answer);
        let mut withdrawn = Vec::new();
        let mut decided = false;
        if let Some(winner) = keep {
            // Accepting a proposal can replace its head. Withdraw that head first,
            // regardless of the order of their keys.
            let mut accept = false;
            for (member, (version, approval)) in live {
                if member == winner {
                    accept = approval == ApprovalState::Proposed;
                } else if approval == ApprovalState::Proposed {
                    batch = self.append(view, batch, |over| {
                        self.decide_proposal(over, &member, false)
                    })?;
                    decided = true;
                } else {
                    let at = At {
                        key: member,
                        version,
                    };
                    batch = self.append(view, batch, |over| self.withdraw(over, &at, true))?;
                    withdrawn.push(at.key);
                }
            }
            if accept {
                batch = self.append(view, batch, |over| {
                    self.decide_proposal(over, &winner, true)
                })?;
                decided = true;
            }
        }
        batch = self.append(view, batch, |over| {
            core_memory::withdraw_claim(over, &self.writer, open.subject, id)
        })?;
        Ok(Step {
            landed: Landed::Resolved(key, marker.key, withdrawn, decided),
            batch,
            from,
        })
    }

    fn step(&self, view: &dyn View, item: Item, i: u32, bad: &mut usize) -> Result<Step, Refusal> {
        match item {
            Item::Claim(f) => {
                let new = self.fact(f, i, 0)?;
                let from = new.written_from.clone();
                let (key, batch) = self.state(view, KIND_CLAIM, new)?;
                Ok(Step {
                    landed: Landed::Claim(key),
                    batch,
                    from,
                })
            }
            Item::Evidence(at, pins) => {
                self.head(&at, &KIND_CLAIM)?;
                let mut from = self.sources(&pins)?;
                let batch = moves::support_claim(view, &self.writer, &at.key, &from)?;
                from.push(at.key.clone());
                Ok(Step {
                    landed: Landed::Evidence(at.key),
                    batch,
                    from,
                })
            }
            Item::Replace(head, f) => self.replace(view, head, f, i, false),
            Item::Propose(head, f) => self.replace(view, head, f, i, true),
            Item::Marker(heads, facts) => self.marker(view, heads, facts, i, bad),
            Item::Demote(at) => {
                let batch = self.withdraw(view, &at, false)?;
                Ok(Step {
                    landed: Landed::Demoted(at.key.clone()),
                    batch,
                    from: vec![at.key],
                })
            }
            Item::Resolve(marker, keep, answer) => self.resolve(view, marker, keep, answer),
        }
    }
}

// Later support on the same head sees earlier support. The commit compares
// the first precondition on each key and writes the final state only.
fn coalesce(mut batch: Batch) -> Batch {
    let mut seen = BTreeSet::new();
    batch.expects.retain(|e| seen.insert(e.key.clone()));
    seen.clear();
    batch.wants.reverse();
    batch.wants.retain(|w| match w {
        Want::Put(d) => seen.insert(d.key.clone()),
        Want::Delete(k) => seen.insert(k.clone()),
        Want::Owe { .. } => true,
    });
    batch.wants.reverse();
    batch
}

fn derive(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let lane = Lane::new(cx, view, facts)?;
    let request: Derive = args(&derive_verb().decl, cx, input)?;
    let round = kind_decl(facts, &lane.settlement.round)?;
    let key = RowKey::by_id(round.table.clone(), request.round);
    if view.get(&key).is_some() {
        return Err(refuse(CHANGED));
    }
    let mut report = Round {
        record: cx.act,
        count: request.count,
        items: Vec::new(),
    };
    let mut batch = Batch::new();
    let mut bindings = BTreeSet::new();
    let shown = ClaimsShownToCaller { cx, view };
    let mut seen = BTreeSet::new();
    for (i, (indices, item)) in request.items.into_iter().enumerate() {
        if indices.is_empty()
            || indices
                .iter()
                .any(|j| *j >= request.count || !seen.insert(*j))
        {
            return Err(refuse(BAD));
        }
        let mut bad = 0;
        let prior = moves::claims_in_batch(&shown, &batch, &lane.stamp);
        let step = lane.step(&prior, item, i as u32, &mut bad);
        drop(prior);
        let result = match step {
            Ok(step) => {
                bindings.extend(step.from);
                batch = batch.and(step.batch);
                Ok(step.landed)
            }
            Err(r) => Err((indices.get(bad).copied().unwrap_or(indices[0]), r.word)),
        };
        report.items.push((indices, result));
    }
    if !bindings.is_empty() {
        for source in &bindings {
            if let Some(row) = view.get(source) {
                batch = batch.expect(
                    source.clone(),
                    core_rows::store::Expected::Version(row.version()),
                );
            }
        }
        let draft =
            Draft::in_form(key, round.name.clone(), cx.place, &report).map_err(|_| refuse(BAD))?;
        let over = moves::claims_in_batch(view, &batch, &lane.stamp);
        let from: Vec<_> = bindings.into_iter().collect();
        let put = core_memory::put_table_row(
            &over,
            core_memory::SideRows(&over),
            &|key| over.get(key).is_some(),
            round,
            &lane.writer,
            draft,
            &from,
        )?;
        drop(over);
        batch = batch.and(put);
    }
    Ok(answer(&report, coalesce(batch)))
}

// A held act has not created a Proposed claim yet. Read only HeldAct's stable
// prefix (id, call, verb, framed input); none of it leaves the core.
fn held_replacement(view: &dyn View, key: &RowKey) -> Result<bool, Refusal> {
    let bad = |_| refuse(BUSY);
    for (_, row) in view.scan(&Name::new("gate.held"), &[]) {
        let ((_, _, verb, input), _) =
            postcard::take_from_bytes::<(Id, Id, Name, Vec<u8>)>(&row.body).map_err(bad)?;
        if verb != SUPERSEDE_CLAIM && verb != DERIVE_BATCH {
            continue;
        }
        let frame: core_pack_api::ActInput = postcard::from_bytes(&input).map_err(bad)?;
        if verb == SUPERSEDE_CLAIM {
            let ask: SupersedeClaimInput = postcard::from_bytes(&frame.args).map_err(bad)?;
            if claim_key(ask.claim.subject, ask.old) == *key {
                return Ok(true);
            }
        } else {
            let ask: Derive = postcard::from_bytes(&frame.args).map_err(bad)?;
            for (_, item) in ask.items {
                if matches!(item, Item::Replace(at, _) | Item::Propose(at, _) if at.key == *key) {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

fn nothing_waits(lane: &Lane<'_, '_>, key: &RowKey, id: ClaimId) -> Result<(), Refusal> {
    let view = lane.view;
    for (k, row) in view.scan(&TABLE_CLAIM, &[]) {
        let other = RowKey::new(TABLE_CLAIM, k);
        if core_memory::presence(view, &other).is_some_and(|s| s.is_erase()) {
            continue;
        }
        let body = row.read::<ClaimBody>().ok_or_else(|| refuse(BUSY))?;
        if body.belief != BeliefState::Believed {
            continue;
        }
        if body.supersedes == Some(id) && body.approval == ApprovalState::Proposed {
            return Err(refuse(BUSY));
        }
        if row.kind == lane.settlement.conflict_open && body.approval != ApprovalState::Rejected {
            let lineage = core_memory::lineage_of(view, &other).ok_or_else(|| refuse(BUSY))?;
            if lineage.written_from.contains(key) {
                return Err(refuse(BUSY));
            }
        }
    }
    if held_replacement(view, key)? {
        return Err(refuse(BUSY));
    }
    Ok(())
}

// Check quiet again in the committing act. An inner ask may have been open
// across a restore, support write or Setting change.
fn still_quiet(lane: &Lane<'_, '_>, key: &RowKey, row: &Row) -> Result<(), Refusal> {
    #[derive(Serialize, Deserialize)]
    struct Strength {
        distinct_sources: u32,
        sittings_and_speakers: u32,
        last_activity: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quiet_until: Option<u64>,
        generated: bool,
    }
    let quiet = lane
        .policy(&lane.settlement.archive_quiet_ms)?
        .as_int()
        .and_then(|n| u64::try_from(n).ok())
        .ok_or_else(|| refuse(SETTING_UNREADABLE))?
        .max(1);
    let side = |kind: &Name, suffix: &[u8]| -> Result<RowKey, Refusal> {
        let table = kind_decl(lane.facts, kind)?.table.clone();
        Ok(RowKey::new(table, [key.key.as_slice(), suffix].concat()))
    };
    let restored = side(&lane.settlement.restored, b"/restored")?;
    let strength = side(&lane.settlement.strength, b"/strength")?;
    let mut until = row.stamp.when.0.saturating_add(quiet);
    if let Some(r) = lane.view.get(&strength) {
        let s: Strength = r.read_in_form().map_err(|_| refuse(BUSY))?;
        until = until
            .max(s.last_activity.saturating_add(quiet))
            .max(s.quiet_until.unwrap_or(0));
    }
    if lane.view.get(&restored).is_some() || lane.cx.at.0 < until {
        return Err(refuse(BUSY));
    }
    Ok(())
}

fn archive_checked(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let lane = Lane::new(cx, view, facts)?;
    let key: RowKey = args(&archive_verb().decl, cx, input)?;
    let (row, claim, id) = lane.checked_claim(&key, &ARCHIVE_CLAIM_CHECKED)?;
    if row.kind != KIND_CLAIM
        || claim.source != Source::Generated
        || claim.writer != lane.writer.writer
        || claim.belief != BeliefState::Believed
        || claim.approval != ApprovalState::Approved
    {
        return Err(refuse(BUSY));
    }
    lane.lineage(std::slice::from_ref(&key))
        .map_err(|_| refuse(BUSY))?;
    still_quiet(&lane, &key, &row)?;
    nothing_waits(&lane, &key, id)?;
    let batch = core_memory::archive(view, &lane.writer, &key)?.expect(
        key.clone(),
        core_rows::store::Expected::Version(row.version()),
    );
    Ok(answer(&key, batch))
}

impl Lane<'_, '_> {
    fn journal(&self, key: &RowKey) -> Result<Round, Refusal> {
        let kind = kind_decl(self.facts, &self.settlement.round)?;
        if key.table != kind.table {
            return Err(refuse(NOT_SHOWN));
        }
        let row = self.shown(key)?;
        let scope = callers_value(self.view, self.cx, key);
        if row.kind != kind.name
            || row.place != self.cx.place
            || !core_memory::plain_row_shown_to(self.view, kind, key, &row, [&scope])
            || (row.stamp.who != self.cx.actor.id && !self.facts.grant_basis.is_direct_owner())
        {
            return Err(refuse(NOT_SHOWN));
        }
        let round: Round = row.read_in_form().map_err(|_| refuse(NOT_SHOWN))?;
        // The Gate stamps its receipt id, not the call id, on every row of this act.
        Ok(Round {
            record: row.stamp.basis,
            ..round
        })
    }

    fn dependent(
        &self,
        view: &dyn View,
        key: &RowKey,
        ignore: Option<&RowKey>,
    ) -> Result<Option<Stayed>, Refusal> {
        for dependent in core_memory::lineage::written_from(view, key) {
            if Some(&dependent) != ignore
                && dependent.table == TABLE_CLAIM
                && let Some(row) = view.get(&dependent)
            {
                let other = row.read::<ClaimBody>().ok_or_else(|| refuse(CHANGED))?;
                if other.belief == BeliefState::Believed
                    && other.approval != ApprovalState::Rejected
                {
                    return Ok(Some(if row.kind == self.settlement.conflict_resolved {
                        Stayed::ResolvedAnswerNamesIt
                    } else {
                        Stayed::LaterClaimRestsOnIt
                    }));
                }
            }
        }
        Ok(None)
    }

    fn restore_withdrawn(
        &self,
        view: &dyn View,
        key: &RowKey,
        record: Id,
    ) -> Result<Batch, Refusal> {
        let (row, claim, id) = self.checked_claim(key, &REVERT_CLAIM)?;
        if row.stamp.basis != record
            || claim.belief != BeliefState::Withdrawn
            || claim.approval != ApprovalState::Approved
        {
            return Err(refuse(CHANGED));
        }
        self.lineage(std::slice::from_ref(key))?;
        moves::restore_withdrawn_claim(
            view,
            &self.writer,
            claim.subject,
            id,
            self.facts.grant_basis.is_direct_owner(),
        )
    }

    fn undo_resolution(
        &self,
        view: &dyn View,
        record: Id,
        answer: &RowKey,
        marker: &RowKey,
        losers: &[RowKey],
    ) -> Result<Batch, Refusal> {
        let (row, claim, id) = self.checked_claim(answer, &REVERT_CLAIM)?;
        if row.kind != self.settlement.conflict_resolved
            || row.stamp.basis != record
            || claim.belief != BeliefState::Believed
            || !matches!(
                claim.approval,
                ApprovalState::Approved | ApprovalState::Proposed
            )
            || self.dependent(view, answer, None)?.is_some()
        {
            return Err(refuse(CHANGED));
        }
        // Keep this batch private until every restoration has passed its checks.
        let mut batch = if claim.approval == ApprovalState::Proposed {
            core_memory::reject_claim(view, claim.subject, id)?
        } else {
            core_memory::withdraw_claim(view, &self.writer, claim.subject, id)?
        };
        for key in std::iter::once(marker).chain(losers) {
            batch = self.append(view, batch, |over| {
                self.restore_withdrawn(over, key, record)
            })?;
        }
        Ok(batch)
    }

    fn undo_marker(
        &self,
        view: &dyn View,
        record: Id,
        marker: &RowKey,
        made: &[RowKey],
    ) -> Result<Result<Batch, Stayed>, Refusal> {
        let mut members = Vec::new();
        for member in made {
            let (row, claim, id) = self.checked_claim(member, &REVERT_CLAIM)?;
            if row.stamp.basis != record
                || claim.belief != BeliefState::Believed
                || claim.approval == ApprovalState::Rejected
            {
                return Ok(Err(Stayed::LaterClaimRestsOnIt));
            }
            if let Some(why) = self.dependent(view, member, Some(marker))? {
                return Ok(Err(why));
            }
            members.push((claim, id));
        }
        let (subject, id) = claim_of_key(marker).ok_or_else(|| refuse(NOT_SHOWN))?;
        let mut batch = core_memory::withdraw_claim(view, &self.writer, subject, id)?;
        for (claim, id) in members {
            batch = self.append(view, batch, |over| {
                if claim.approval == ApprovalState::Proposed {
                    core_memory::reject_claim(over, claim.subject, id)
                } else {
                    core_memory::withdraw_claim(over, &self.writer, claim.subject, id)
                }
            })?;
        }
        Ok(Ok(batch))
    }

    fn undo(
        &self,
        view: &dyn View,
        change: &Landed,
        record: Id,
    ) -> Result<Result<Batch, Stayed>, Refusal> {
        let key = match change {
            Landed::Replaced(_, key)
            | Landed::Claim(key)
            | Landed::Proposed(_, key)
            | Landed::Marker(key, _) => key,
            Landed::Demoted(key) => {
                return Ok(self
                    .restore_withdrawn(view, key, record)
                    .map_err(|_| Stayed::LaterClaimRestsOnIt));
            }
            Landed::Resolved(answer, marker, losers, false) => {
                return Ok(self
                    .undo_resolution(view, record, answer, marker, losers)
                    .map_err(|_| Stayed::LaterClaimRestsOnIt));
            }
            // Neither supporting evidence nor an Accept/Reject has an inverse.
            Landed::Evidence(_) | Landed::Resolved(_, _, _, true) => {
                return Ok(Err(Stayed::LaterClaimRestsOnIt));
            }
        };
        let (row, c, id) = self.checked_claim(key, &REVERT_CLAIM)?;
        if row.stamp.basis != record || c.belief != BeliefState::Believed {
            return Ok(Err(if row.kind == self.settlement.conflict_open {
                Stayed::ResolvedAnswerNamesIt
            } else {
                Stayed::LaterClaimRestsOnIt
            }));
        }
        if let Some(why) = self.dependent(view, key, None)? {
            return Ok(Err(why));
        }
        if let Landed::Marker(_, made) = change {
            return self.undo_marker(view, record, key, made);
        }
        if let Landed::Replaced(old, _) = change {
            let (before, first, prior) = self.checked_claim(old, &REVERT_CLAIM)?;
            if first.subject != c.subject || before.stamp.basis != record {
                return Err(refuse(CHANGED));
            }
            // The replacement carries the head's pre-close source mark. Reading
            // it together with the closed head would merge two moments for one
            // key into Unknown. Validate both histories, without merging them.
            self.lineage(std::slice::from_ref(key))?;
            self.lineage(std::slice::from_ref(old))?;
            return moves::revert_claim(
                view,
                &self.writer,
                c.subject,
                prior,
                id,
                self.facts.grant_basis.is_direct_owner(),
            )
            .map(Ok);
        }
        if c.approval == ApprovalState::Proposed {
            return core_memory::reject_claim(view, c.subject, id).map(Ok);
        }
        core_memory::withdraw_claim(view, &self.writer, c.subject, id).map(Ok)
    }
}

fn revert(
    cx: &ActContext,
    view: &dyn View,
    input: &[u8],
    facts: &CoreFacts<'_>,
) -> Result<CoreAnswer, Refusal> {
    let lane = Lane::new(cx, view, facts)?;
    let (key, only): Revert = args(&revert_verb().decl, cx, input)?;
    let round = lane.journal(&key)?;
    if only.is_some_and(|i| i >= round.count) {
        return Err(refuse(BAD));
    }
    let mut batch = Batch::new();
    let mut reverted = Vec::new();
    let mut stayed = Vec::new();
    let mut pending: BTreeSet<u32> =
        only.map_or_else(|| (0..round.count).collect(), |i| BTreeSet::from([i]));
    for (indices, item) in &round.items {
        let Ok(change) = item else { continue };
        if !indices.iter().any(|i| pending.contains(i)) {
            continue;
        }
        let selected = indices.iter().copied().filter(|i| pending.remove(i));
        let prior = moves::claims_in_batch(view, &batch, &lane.stamp);
        let result = lane.undo(&prior, change, round.record)?;
        drop(prior);
        match result {
            Ok(put) => {
                batch = batch.and(put);
                reverted.extend(selected);
            }
            Err(why) => stayed.extend(selected.map(|i| (i, why))),
        }
    }
    stayed.extend(pending.into_iter().map(|i| (i, Stayed::WroteNothing)));
    stayed.sort_by_key(|(i, _)| *i);
    reverted.sort();
    Ok(answer(&(reverted, stayed), coalesce(batch)))
}

#[cfg(test)]
#[path = "memory_settlement_tests.rs"]
mod memory_settlement_tests;
