//! Grant's rows. In a rooted vault a stored Grant row is a VIEW of the part: what proves standing
//! is the signed act (DESIGN.md 3.6; GR-1). The Gate rewrites the rows from the part in the commit
//! that folds the act (VA-10). With no root yet (step 2, 4.5 start C) the rows of this one machine
//! are the state, and [`part_from_rows`] makes the part from them (VA-12).

use crate::fold::{self, Decided, DefaultLine, FirstGrants, GrantPart, History};
use crate::pass::{Pass, PassState};
use crate::types::*;
use crate::words;
use core_base::fingerprint::Id;
use core_people::{PeoplePart, PersonId};
use core_base::register::{Name, Refusal};
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use core_decls::setting::Value;
use core_rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const TABLE_GRANT: Name = Name::new("grant.grant");
pub const KIND_GRANT: Name = Name::new("grant.grant");
pub const TABLE_PASS: Name = Name::new("grant.pass");
pub const KIND_PASS: Name = Name::new("grant.pass");
/// The guest namespace: pacts with another vault and their guest Grants. The vault's roster never
/// reads this table.
pub const TABLE_GUEST: Name = Name::new("grant.guest");
pub const KIND_GUEST: Name = Name::new("grant.guest");

/// The body of a row of [`TABLE_GRANT`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GrantRow {
    Vault { grant: Grant, state: GrantState },
    OwnData { grant: OwnDataGrant, state: GrantState },
    /// Materialized revocable vault Grant translated from a settled `true` legacy `owner_open` slot.
    LegacyOpening(crate::act_power::LegacyOpeningGrant),
    /// Materialized effective role-power cell edited by `RolePowerChange`.
    RolePower(crate::act_power::RolePowerRow),
    /// Materialized translated act powers (`x.power.y`) on an existing `setting.key.<K>` Grant.
    TranslatedGrant {
        grant: GrantId,
        powers: BTreeMap<Name, crate::act_power::TranslatedGrantPower>,
    },
    Circle(Circle),
    Binding(Binding),
    Conditional(Clause),
    Limit(IssuedLimit),
    Delta(MaterializedDelta),
    DirectV2 {
        grant: Grant,
        state: GrantState,
        give: GiveV2,
    },
}

const ROLE_POWER_KEY_PREFIX: &[u8] = b"role_power:";
const TRANSLATED_GRANT_KEY_PREFIX: &[u8] = b"translated:";

/// Key in [`TABLE_GRANT`] for a materialized [`GrantRow::RolePower`] row.
pub fn role_power_row_key(cell: &crate::act_power::RolePowerCell) -> RowKey {
    let mut key = ROLE_POWER_KEY_PREFIX.to_vec();
    key.extend_from_slice(&postcard::to_allocvec(cell).expect("role power cell encodes"));
    RowKey::new(TABLE_GRANT, key)
}

/// Key in [`TABLE_GRANT`] for a materialized [`GrantRow::TranslatedGrant`] row.
pub fn translated_grant_row_key(grant: GrantId) -> RowKey {
    let mut key = TRANSLATED_GRANT_KEY_PREFIX.to_vec();
    key.extend_from_slice(&grant.0.to_stored());
    RowKey::new(TABLE_GRANT, key)
}

impl GrantRow {
    /// The row of a Grant of the vault. Every caller outside this crate makes the row here, so the
    /// end's cause (`crate::ends::Ended`) is one field later (NOTES, b11-2-cause).
    pub fn vault(grant: Grant, state: GrantState) -> GrantRow {
        GrantRow::Vault { grant, state }
    }
}

/// The one writer of Grant's row bodies: every row of [`TABLE_GRANT`], [`TABLE_PASS`] and
/// [`TABLE_GUEST`] is drafted here. A row of [`TABLE_GUEST`] (a pact, which grows with its moves, need
/// G52) is already in the stored form with names, which [`read_body`] reads first.
// TRIAL[join-rows-in-form]: grant and pass rows stay positional until the readers outside this crate (core-replica's archive, the Gate's open tests, core-replica's third-pass test) read through `read_body`; then every row takes the in-form branch; guest rows have no outside reader and are in form already.
pub(crate) fn draft<T: Serialize>(key: RowKey, kind: Name, place: Place, value: &T) -> Draft {
    if key.table == TABLE_GUEST {
        return Draft::in_form(key, kind, place, value).expect("a guest row holds ids, sets and bytes, which have a stored form");
    }
    Draft::of(key, kind, place, value)
}

/// The one reader of Grant's row bodies, per kind: the stored form ([`Draft::in_form`], fields by
/// name, read strictly), else the trial's positional body. A body that reads as neither is
/// unreadable and gives nothing (GR30).
pub fn read_body<T: Serialize + serde::de::DeserializeOwned>(row: &Row) -> Option<T> {
    row.read_in_form::<T>().ok().or_else(|| row.read::<T>())
}

/// The place a row of this reach sits at. A row of the whole vault sits at the place the Gate
/// names for the vault's own rows (see `NOTES.md`, grant-2).
pub fn place_of(reach: &Reach, vault_place: &Place) -> Place {
    match reach {
        Reach::Vault => *vault_place,
        Reach::At(p) => *p,
    }
}

fn wanted_rows(part: &GrantPart, vault_place: &Place) -> BTreeMap<RowKey, Draft> {
    let mut out = BTreeMap::new();
    let mut add = |draft: Draft| {
        out.insert(draft.key.clone(), draft);
    };
    for e in part.grants.values() {
        let key = RowKey::by_id(TABLE_GRANT, e.grant.id.0);
        let body = match part.circles.direct.get(&e.grant.id) {
            Some(give) => GrantRow::DirectV2 {
                grant: e.grant.clone(),
                state: e.state,
                give: give.clone(),
            },
            None => GrantRow::Vault {
                grant: e.grant.clone(),
                state: e.state,
            },
        };
        let place = place_of(&e.grant.reach, vault_place);
        // Keep the positional GrantRow prefix for existing readers. Only an unsigned
        // Grant with introduction times has the additional map after that prefix.
        let row = if e.unsigned_since.is_empty() {
            draft(key, KIND_GRANT, place, &body)
        } else {
            draft(key, KIND_GRANT, place, &(body, &e.unsigned_since))
        };
        add(row);
    }
    for c in part.circles.definitions.values() {
        let key = circle_key(b"circle", c.id.0);
        add(draft(
            key,
            KIND_GRANT,
            *vault_place,
            &GrantRow::Circle(c.clone()),
        ));
    }
    for c in part.circles.bindings.values() {
        let key = circle_key(b"binding", c.id.0);
        add(draft(
            key,
            KIND_GRANT,
            *vault_place,
            &GrantRow::Binding(c.clone()),
        ));
    }
    for c in part.circles.clauses.values() {
        let key = circle_key(b"conditional", c.id.0);
        add(draft(
            key,
            KIND_GRANT,
            *vault_place,
            &GrantRow::Conditional(c.clone()),
        ));
    }
    for c in part.circles.limits.values() {
        let key = circle_key(b"limit", c.id);
        add(draft(
            key,
            KIND_GRANT,
            *vault_place,
            &GrantRow::Limit(c.clone()),
        ));
    }
    for c in part.circles.deltas.values() {
        let key = circle_key(b"delta", c.id);
        add(draft(
            key,
            KIND_GRANT,
            *vault_place,
            &GrantRow::Delta(c.clone()),
        ));
    }
    for (g, state) in part.own_data.values() {
        let key = RowKey::by_id(TABLE_GRANT, g.id.0);
        add(draft(key, KIND_GRANT, place_of(&g.reach, vault_place), &GrantRow::OwnData { grant: g.clone(), state: *state }));
    }
    for pass in part.passes.values() {
        add(draft(RowKey::by_id(TABLE_PASS, pass.id.0), KIND_PASS, place_of(&pass.reach, vault_place), pass));
    }
    for entry in part.legacy_openings.values() {
        let key = RowKey::by_id(TABLE_GRANT, entry.grant.id.0);
        add(draft(key, KIND_GRANT, *vault_place, &GrantRow::LegacyOpening(entry.grant.clone())));
    }
    for row in part.role_power_rows() {
        let key = role_power_row_key(&row.cell);
        let place = place_of(&row.cell.reach, vault_place);
        add(draft(key, KIND_GRANT, place, &GrantRow::RolePower(row)));
    }
    for (grant_id, powers) in &part.translated_grants {
        if powers.is_empty() {
            continue;
        }
        let place = part
            .grant(grant_id)
            .map(|(g, _)| place_of(&g.reach, vault_place))
            .unwrap_or(*vault_place);
        add(draft(
            translated_grant_row_key(*grant_id),
            KIND_GRANT,
            place,
            &GrantRow::TranslatedGrant {
                grant: *grant_id,
                powers: powers.clone(),
            },
        ));
    }
    for pact in part.pacts.values() {
        add(draft(RowKey::by_id(TABLE_GUEST, pact.id.0), KIND_GUEST, *vault_place, pact));
    }
    out
}

fn circle_key(tag: &[u8], id: Id) -> RowKey {
    let mut key = tag.to_vec();
    key.extend_from_slice(&id.to_stored());
    RowKey::new(TABLE_GRANT, key)
}

fn derived_grant_keys(part: &GrantPart) -> BTreeSet<RowKey> {
    let mut keys = BTreeSet::new();
    for c in part.circles.definitions.values() {
        keys.insert(circle_key(b"circle", c.id.0));
    }
    for c in part.circles.bindings.values() {
        keys.insert(circle_key(b"binding", c.id.0));
    }
    for c in part.circles.clauses.values() {
        keys.insert(circle_key(b"conditional", c.id.0));
    }
    for c in part.circles.limits.values() {
        keys.insert(circle_key(b"limit", c.id));
    }
    for c in part.circles.deltas.values() {
        keys.insert(circle_key(b"delta", c.id));
    }
    for id in part.legacy_openings.keys() {
        keys.insert(RowKey::by_id(TABLE_GRANT, id.0));
    }
    for row in part.role_power_rows() {
        keys.insert(role_power_row_key(&row.cell));
    }
    for (grant_id, powers) in &part.translated_grants {
        if !powers.is_empty() {
            keys.insert(translated_grant_row_key(*grant_id));
        }
    }
    keys
}

/// True when `raw_key` (in [`TABLE_GRANT`]) belongs to a row currently held by `part`
/// (Vault Grant, OwnData Grant, LegacyOpening, RolePower, or TranslatedGrant).
pub fn is_wanted_grant_key(part: &GrantPart, raw_key: &[u8]) -> bool {
    if let Some(id) = Id::from_stored(raw_key) {
        let g = GrantId(id);
        return part.grant(&g).is_some()
            || part.own_data_grant(&g).is_some()
            || part.legacy_opening(&g).is_some();
    }
    let rk = RowKey::new(TABLE_GRANT, raw_key.to_vec());
    derived_grant_keys(part).contains(&rk)
}

/// [`rewrite_rows`] for an incremental fold step: puts every added/changed row and deletes any
/// derived projection row (`LegacyOpening`, `RolePower`, `TranslatedGrant`) that `before` held
/// and `after` no longer holds, in the same commit as the source change.
pub fn rewrite_rows_syncing_derived(
    view: &dyn View,
    before: &GrantPart,
    after: &GrantPart,
    vault_place: &Place,
) -> Batch {
    let mut batch = rewrite_rows(view, after, vault_place);
    let after_derived = derived_grant_keys(after);
    for old_key in derived_grant_keys(before) {
        if !after_derived.contains(&old_key)
            && let Some(row) = view.get(&old_key)
        {
            batch = batch
                .expect(old_key.clone(), Expected::Version(row.version()))
                .delete(old_key);
        }
    }
    batch
}

fn pass_rank(state: PassState) -> u8 {
    match state {
        PassState::None => 0,
        PassState::Live => 1,
        PassState::Bound => 2,
        PassState::Spent | PassState::TakenBack | PassState::Ended => 3,
    }
}

/// The batch that rewrites Grant's rows from the part: a row is put where it differs, each put
/// expects the row exactly as this view saw it. A row the part does not hold is left as it is: a
/// row gives nothing by itself (GR-1), and one that arrived before its act stays inert. A pass row
/// further along its life than the part is never written back (OP-2).
pub fn rewrite_rows(view: &dyn View, part: &GrantPart, vault_place: &Place) -> Batch {
    let mut batch = Batch::new();
    for (key, draft) in wanted_rows(part, vault_place) {
        match view.get(&key) {
            None => batch = batch.expect(key, Expected::Absent).put(draft),
            Some(row) if row.kind == draft.kind && row.place == draft.place && row.body == draft.body => {}
            Some(row) => {
                if key.table == TABLE_PASS
                    && let (Some(old), Ok(new)) = (read_body::<Pass>(&row), read_body::<Pass>(&Row { body: draft.body.clone(), ..row.clone() }).ok_or(()))
                    && pass_rank(old.state) >= pass_rank(new.state)
                {
                    continue;
                }
                batch = batch.expect(key, Expected::Version(row.version())).put(draft);
            }
        }
    }
    batch
}

/// [`rewrite_rows`], and the deletes: every row of [`TABLE_GRANT`] the part does not hold goes,
/// each delete expecting the row as this view saw it (gate-j3-7: "the rooting now deletes the first
/// commit's Grant rows that the fold does not hold"; VA-12: from the rooting on every part is the
/// log's). In a rooted vault `grant.grant` is a view of the fold made on each machine (it stays on
/// one machine, [`crate::kinds`]), so a row the part does not hold is stale, never early. Rows of
/// [`TABLE_PASS`] and [`TABLE_GUEST`] travel and may run ahead of their act: they are not deleted.
///
/// This is the ONE function for a refold of a rooted vault: the rows to write and the keys to
/// delete (`Want::Delete`) in one batch. A give that was projected and that a newly arrived end
/// now reaches is no longer in the part, and its former standing row is among the deletes (GR24,
/// GR22). Not for a vault with no root: there the rows are the state.
pub fn rewrite_rows_with_deletes(view: &dyn View, part: &GrantPart, vault_place: &Place) -> Batch {
    let wanted: BTreeSet<RowKey> = wanted_rows(part, vault_place).into_keys().collect();
    let mut batch = rewrite_rows(view, part, vault_place);
    for (key, row) in view.scan(&TABLE_GRANT, b"") {
        let key = RowKey::new(TABLE_GRANT, key);
        if !wanted.contains(&key) {
            batch = batch.expect(key.clone(), Expected::Version(row.version())).delete(key);
        }
    }
    batch
}

/// A pact's row as the base wrote it, positionally, before the field `moves` (the lead's rule 2: a positional
/// row cannot grow). Read only, as a pact with no two-Owner moves, the only kind the base made.
#[derive(Deserialize)]
struct BasePact {
    id: PactId,
    peer_vault: Id,
    made_by: PersonId,
    standing: bool,
    guests: BTreeMap<GrantId, GuestGrant>,
}

impl BasePact {
    fn into_pact(self) -> Pact {
        Pact { id: self.id, peer_vault: self.peer_vault, made_by: self.made_by, standing: self.standing, guests: self.guests, moves: Default::default() }
    }
}

/// The optional tail is evidence of time, never of standing. Legacy rows, including
/// named-form rows, have no such evidence.
fn projected_grant(row: &Row) -> Option<(GrantRow, BTreeMap<Name, Moment>)> {
    if let Ok(body) = row.read_in_form::<GrantRow>() {
        return Some((body, BTreeMap::new()));
    }
    let (body, tail) = postcard::take_from_bytes(&row.body).ok()?;
    Some((body, postcard::from_bytes(tail).unwrap_or_default()))
}

/// With no root: the part made from this one machine's rows. Rows that cannot be read give
/// nothing and are named, so the Gate can say so.
pub fn part_from_rows(view: &dyn View) -> (GrantPart, Vec<RowKey>) {
    let mut part = GrantPart::default();
    let mut unreadable = Vec::new();
    for (key, row) in view.scan(&TABLE_GRANT, b"") {
        match projected_grant(&row) {
            Some((GrantRow::DirectV2 { grant, state, give }, since)) => {
                part.circles.direct.insert(grant.id, give);
                part.insert(grant, state, None).unsigned_since = since;
            }
            Some((GrantRow::Circle(c), _)) => {
                part.circles.definitions.insert(c.id, c);
            }
            Some((GrantRow::Binding(c), _)) => {
                part.circles.bindings.insert(c.id, c);
            }
            Some((GrantRow::Conditional(c), _)) => {
                part.circles.clauses.insert(c.id, c);
            }
            Some((GrantRow::Limit(c), _)) => {
                part.circles.limits.insert(c.id, c);
            }
            Some((GrantRow::Delta(c), _)) => {
                part.circles.deltas.insert(c.id, c);
            }
            Some((GrantRow::Vault { grant, state }, since)) => {
                part.insert(grant, state, None).unsigned_since = since;
            }
            Some((GrantRow::OwnData { grant, state }, _)) => {
                part.own_data.insert(grant.id, (grant, state));
            }
            Some((GrantRow::LegacyOpening(legacy), _)) => {
                let ended = legacy.state == GrantState::Ended;
                let entry = crate::act_power::LegacyOpeningEntry {
                    grant: legacy,
                    ended_by: None,
                    cause: ended.then_some(crate::ends::EndCause::TakenBack),
                    ends: BTreeMap::new(),
                };
                if ended {
                    part.legacy_take_backs.insert(
                        entry.grant.id,
                        crate::act_power::LegacyEndRecord::from_entry(&entry),
                    );
                }
                part.legacy_openings.insert(entry.grant.id, entry);
            }
            Some((GrantRow::RolePower(row), _)) => {
                let (cell, hist) = crate::act_power::RolePowerHistory::from_row(row);
                part.role_powers.insert(cell, hist);
            }
            Some((GrantRow::TranslatedGrant { grant, powers }, _)) => {
                if !powers.is_empty() {
                    part.translated_grants.insert(grant, powers);
                }
            }
            None => unreadable.push(RowKey::new(TABLE_GRANT, key)),
        }
    }
    for (key, row) in view.scan(&TABLE_PASS, b"") {
        match read_body::<Pass>(&row) {
            Some(pass) => {
                part.passes.insert(pass.id, pass);
            }
            None => unreadable.push(RowKey::new(TABLE_PASS, key)),
        }
    }
    for (key, row) in view.scan(&TABLE_GUEST, b"") {
        match read_body::<Pact>(&row).or_else(|| row.read::<BasePact>().map(BasePact::into_pact)) {
            Some(pact) => {
                part.pacts.insert(pact.id, pact);
            }
            None => unreadable.push(RowKey::new(TABLE_GUEST, key)),
        }
    }
    if part.circles.definitions.is_empty()
        && let Some(root) = part.grants.values().find(|e| e.grant.giver == Giver::Root)
    {
        part.circles.seed(root.grant.id);
    }
    part.first_done = !part.grants.is_empty();
    (part, unreadable)
}

/// The first commit's Grants (step 2, 4.5): the first person is Owner of the vault, and the
/// engine's default Grants are given by the build. Written as rows, each expected absent. A rooting
/// later signs the same payload as one act of kind [`fold::act_kinds::FIRST_GRANTS`].
pub fn first_commit(
    first_person: PersonId,
    defaults: Vec<DefaultLine>,
    build_table: [u8; 32],
    vault_place: &Place,
    receipt: Id,
    people: &PeoplePart,
) -> Result<(GrantPart, Batch), Refusal> {
    let payload = fold::payload(&FirstGrants { first_person, defaults, build_table });
    let mut part = GrantPart::default();
    let d = Decided { signer: Some(first_person), unsigned: None, seed: receipt, act_id: None, at: Moment(0), history: History::Linear, root_holder: None, owning: true };
    fold::apply(&mut part, &fold::act_kinds::FIRST_GRANTS, &payload, &d, people, &Value::Map(BTreeMap::new()), &ParentChain::default())?;
    let mut batch = Batch::new();
    for (key, draft) in wanted_rows(&part, vault_place) {
        batch = batch.expect(key, Expected::Absent).put(draft);
    }
    Ok((part, batch))
}

/// With no root: one of Grant's acts, applied by the same rule as [`fold::fold_act`], on this one
/// machine. `by` is the caller the Gate proved; `receipt` is the act's receipt id. Gives the new
/// part and the batch of rows. A pass moves by its own row functions ([`crate::pass`]).
#[allow(clippy::too_many_arguments)]
pub fn apply_on_one_machine(
    view: &dyn View,
    part: &GrantPart,
    by: Option<PersonId>,
    kind: &Name,
    payload: &[u8],
    receipt: Id,
    at: Moment,
    people: &PeoplePart,
    role_table: &Value,
    parents: &ParentChain,
    vault_place: &Place,
) -> Result<(GrantPart, Batch), Refusal> {
    apply_on_one_machine_with_authority(
        view, part, by, kind, payload, receipt, at, at, people, role_table, parents, vault_place,
    )
}

/// As `apply_on_one_machine`, with a distinct authority clock for provenance. Keep
/// the one-machine rule's input `at` unchanged when the two clocks differ.
#[allow(clippy::too_many_arguments)]
pub fn apply_on_one_machine_with_authority(
    view: &dyn View,
    part: &GrantPart,
    by: Option<PersonId>,
    kind: &Name,
    payload: &[u8],
    receipt: Id,
    at: Moment,
    authority: Moment,
    people: &PeoplePart,
    role_table: &Value,
    parents: &ParentChain,
    vault_place: &Place,
) -> Result<(GrantPart, Batch), Refusal> {
    use fold::act_kinds as k;
    if [k::PASS_MAKE, k::PASS_BIND, k::PASS_SPEND, k::PASS_TAKE_BACK, k::PASS_END, k::PASS_MAKE_FOR_ASK].contains(kind) {
        return Err(Refusal::new(words::PASS_MOVES_BY_ROWS, "on one machine a pass is a row and moves by the pass's own row moves"));
    }
    let d = Decided { signer: by.filter(|p| people.is_in(p)), unsigned: None, seed: receipt, act_id: None, at, history: History::Linear, root_holder: None, owning: true };
    let mut next = part.clone();
    fold::apply(&mut next, kind, payload, &d, people, role_table, parents)?;
    if *kind == k::GIVE {
        let give: fold::Give = fold::decode(payload)?;
        let id = give.widens.unwrap_or_else(|| GrantId::of(&[&receipt.to_stored()]));
        record_openings(part, &mut next, id, authority, parents);
    }
    let batch = rewrite_rows(view, &next, vault_place);
    Ok((next, batch))
}

/// Only a counted give changes the times. A retained legacy key keeps its unknown time.
fn record_openings(
    before: &GrantPart,
    next: &mut GrantPart,
    id: GrantId,
    at: Moment,
    chain: &ParentChain,
) {
    let entry = next.grants.get_mut(&id).expect("a counted give has its Grant");
    entry.unsigned_since = fold::opening_names(&entry.grant)
        .filter_map(|(key, _)| {
            let kept = before.grants.get(&id).filter(|old| {
                fold::kept_opening(&old.grant, &entry.grant, &key, chain)
            });
            let since = match kept {
                Some(old) => *old.unsigned_since.get(&key)?,
                None => at,
            };
            Some((key, since))
        })
        .collect();
}
