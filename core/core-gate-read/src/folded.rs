//! G4: the folded state as one value, kept in step with the log (step 2, 4.1 and 4.3).
//!
//! FIXED for the other modules: the type [`Folded`] and its public fields below. G4 adds fields
//! and methods (each part must also record the acts that started and ended a standing; see
//! vault's NOTES, TRIAL[vault-10]).
//!
//! G4's items for the builders of `open`, `call`, `tick` and `receive`:
//! - [`FoldContext`]: what every fold step is handed besides a view and an act;
//! - [`Folded::from_log`] (a rooted vault at `open`), [`Folded::from_rows`] (start C at `open`),
//!   [`Folded::at_open`] (picks one by whether the store holds a vault id);
//! - values made once per folded state, for every judgement of standing: [`Folded::rooting`],
//!   [`Folded::owners`], [`Folded::role_value`], [`Folded::role_table`], [`Folded::ancestry`],
//!   [`Folded::order`], [`Folded::standing_of`].
//!
//! `store_seq` of a value the fold step gives is the seq of the view it was folded on; the commit
//! that applies the step's batch sets it to the seq that landed.

use crate::types::{ReadState, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::setting::Value;
use core_grant::{Ends, ProvedEnd};
use core_grant::{KEY_ROLE_TABLE, RoleTable};
use core_machine::MachineId;
use core_pack::Tables;
use core_people::acts::Ended;
use core_people::{PersonId, Rooting};
use core_rows::replica::CopyState;
use core_rows::store::{ReaderRule, Row, RowKey, View};
use core_secret::PublicKey;
use core_setting::{DefaultRow, KeyTable, ReadAt, SettingPart, SettingPlace, SlotId, SlotRead};
use core_vault::part::RootedBy;
use core_vault::{ActId, Ancestry, VaultPart};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// A store that holds a vault id is folded from its log, never from its rows (VA-12).
pub const ROOTED_STORE: Name = Name::new("gate.rooted_store");

/// The vault's default place, where the house room stands (`core_vault::log::log_place`).
pub fn house_room_place() -> core_rows::scope::Place {
    core_vault::log::log_place()
}

/// True when `place` is the vault's default place and `who` is currently a live admitted agent.
pub fn is_house_room_agent(
    place: &core_rows::scope::Place,
    who: Id,
    people: &core_people::PeoplePart,
) -> bool {
    let p = PersonId(who);
    *place == house_room_place()
        && people.is_in(&p)
        && people.kind(&p) == Some(core_people::PersonKind::Agent)
}

/// All currently-admitted agents of `people` when `place` is the vault's default place; empty for
/// every other place.
pub fn house_room_agents(
    place: &core_rows::scope::Place,
    people: &core_people::PeoplePart,
) -> Vec<Id> {
    if *place != house_room_place() {
        return Vec::new();
    }
    people
        .everyone_in()
        .into_iter()
        .filter(|p| people.kind(p) == Some(core_people::PersonKind::Agent))
        .map(|p| p.0)
        .collect()
}

/// A part of the folded state, shared by the copies of it: every act reads the state it was judged on and most acts
/// change none of it, so a copy is a pointer; the one that changes a part makes its own first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shared<T>(Arc<T>);

impl<T> From<T> for Shared<T> {
    fn from(part: T) -> Shared<T> {
        Shared(Arc::new(part))
    }
}

impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.0
    }
}

impl<T: Clone> std::ops::DerefMut for Shared<T> {
    fn deref_mut(&mut self) -> &mut T {
        Arc::make_mut(&mut self.0)
    }
}

/// The folded state: each notion's own part. With a root it is made from the authority log
/// through the fold step; with no root (start C) from the rows of this one machine. Each notion
/// is handed the same value either way.
#[derive(Clone, Debug)]
pub struct Folded {
    pub vault: Shared<core_vault::VaultPart>,
    pub people: Shared<core_people::PeoplePart>,
    pub grant: Shared<core_grant::GrantPart>,
    pub machine: Shared<core_machine::MachinePart>,
    pub setting: Shared<core_setting::SettingPart>,
    pub secret: Shared<core_secret::acts::SecretPart>,
    /// True when the vault has an authority root (starts A and B); false in start C.
    pub rooted: bool,
    /// The store commit this value belongs to.
    pub store_seq: u64,
    /// Replica's part: the copies that joined on the owner's word (Replica keeps the rule of
    /// `replica.no_other_machine_left`; the fixed fields have no place for it).
    pub copies: Shared<core_replica::copies::CopiesPart>,
    /// Scope's part: every room and every private thread, each folded from its signed lines.
    pub scope: Shared<core_scope::acts::Rosters>,
    /// Check-in's signed once-yes approvals: each single-use approval bound to one held act.
    pub once_yes: Shared<core_checkin::OnceYesPart>,
    /// Pack's part (PK-7, F17): for each pack, the content hashes of the declarations the install acts named
    /// (`core_pack::ACT_INSTALL`, signed by the installer). A catalogue row that arrives is proved by them.
    pub pins: Shared<BTreeMap<Name, std::collections::BTreeSet<[u8; 32]>>>,
    /// The values judgements keep asking for, made once per folded state.
    pub(crate) values: Shared<Values>,
}

/// The act that started a key's standing in the fold, and the act that ended it. A key stands
/// for an act when `since` is among the act's ancestors and no end is held (VA-11). Read from the
/// notion that keeps the key: the root Vault's, a person's key People's, a machine's Machine's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyStanding {
    pub since: ActId,
    pub until: Option<ActId>,
}

/// Card T2: what one proved end of standing took, as the notion of its kind says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Took {
    /// People's `PeoplePart::ended_since` on the end's own branch: keys, persons, our host's word for owning.
    People(Vec<Ended>),
    /// Machine's `ends`: the machine a removal or the end of a temporary machine's job names.
    Machine(MachineId),
    /// Grant's `ends_of`: a Grant, some of its powers, a pass, a guest Grant or a pact.
    Grant(Ends),
}

/// Card T2: the ends of standing this state holds, each proved on its own branch (its signature and
/// its signer's standing in the fold of the end's own ancestors alone). A proved end reaches every
/// act it had not seen, whichever of the two the fold meets first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ProvedEnds {
    pub(crate) people: BTreeMap<ActId, Vec<Ended>>,
    pub(crate) machine: BTreeMap<ActId, MachineId>,
    /// In the form Grant's `judge_act` takes them (`ActAt::ends`).
    pub(crate) grant: Vec<ProvedEnd>,
}

impl ProvedEnds {
    pub(crate) fn hold(&mut self, end: ActId, took: Took) {
        match took {
            Took::People(t) => {
                self.people.insert(end, t);
            }
            Took::Machine(m) => {
                self.machine.insert(end, m);
            }
            Took::Grant(ends) => {
                if !self.grant.iter().any(|e| e.act == end) {
                    self.grant.push(ProvedEnd { act: end, ends });
                }
            }
        }
    }

    /// The proved ends of People's held here that took the standing of `key`: the key itself, or the
    /// person the roster keeps it for.
    pub(crate) fn of_key<'a>(
        &'a self,
        people: &core_people::PeoplePart,
        key: &'a PublicKey,
    ) -> impl Iterator<Item = ActId> + 'a {
        let person = people.key_record(key).map(|r| r.person);
        self.people
            .iter()
            .filter(move |(_, took)| {
                took.iter().any(|t| {
                    matches!(t, Ended::Key(k) if k == key)
                        || matches!(t, Ended::Person(p) if Some(*p) == person)
                })
            })
            .map(|(end, _)| *end)
    }

    /// The proved ends of our host's word for owning (card T23: the first owner key's own binding).
    pub(crate) fn of_host_word(&self) -> impl Iterator<Item = ActId> + '_ {
        self.people
            .iter()
            .filter(|(_, took)| took.contains(&Ended::HostWordForOwning))
            .map(|(end, _)| *end)
    }
}

/// What the Gate makes once per folded state and hands to every rule and judgement.
#[derive(Clone, Debug)]
pub(crate) struct Values {
    /// Card T2: every proved end of standing held (the fold's first pass).
    pub(crate) ends: ProvedEnds,
    /// The ancestry of every act of the log this state was folded from (Vault's `Ancestry`).
    pub(crate) ancestry: Ancestry,
    /// The acts of the log in the order they were folded (Vault's `fold_order`).
    pub(crate) order: Vec<ActId>,
    /// The value of `grant.role_scope` in force at the vault, and the table read from it once
    /// (Grant's notes: reading the value on every act cost about 15 times the judgement).
    pub(crate) role_value: Value,
    pub(crate) roles: Result<RoleTable, Refusal>,
    /// Grant's answer `owners`, made once per state WHEN IT IS ASKED FOR: the fold empties the cell
    /// after an act counted and scans no Grant for an act that asks for no Owner.
    pub(crate) owners: OnceLock<Vec<PersonId>>,
    /// The last key that was the root, kept when a fork leaves no root key (VA-6), so that
    /// People still knows how the vault is rooted.
    pub(crate) last_root: Option<PublicKey>,
    /// True once `active_pins` and `active_descriptors` were loaded from the store catalogue / log.
    pub(crate) catalogue_loaded: bool,
    /// In-force pinned declarations (`core` plus active installed packs with verified pins).
    pub(crate) active_pins: Arc<BTreeMap<Name, core_pack_api::Pin>>,
    /// Cached active registered act-power descriptors derived from `(tables, active_pins)`.
    pub(crate) active_descriptors: Arc<Vec<core_grant::ActPowerDescriptor>>,
    /// Verb-name index into `active_descriptors` for O(log N) lookup on every Gate call.
    pub(crate) active_descriptors_by_verb: Arc<BTreeMap<Name, usize>>,
    /// Originating signer `(Giver, Option<OwnerGrantId>)` recorded when folding Setting acts,
    /// used so derived legacy opening Grant sources keep their actual originating signer.
    pub(crate) setting_act_signers:
        Arc<BTreeMap<Id, (core_grant::Giver, Option<core_grant::GrantId>)>>,
    /// Per-pack consumption ledger for `pack.accept_non_widening_upgrades` once-yes approvals:
    /// maps `once_yes_act_id -> (pack_name -> consuming_install_act_id)` so each named pin in an
    /// approved batch authorizes at most one `ACT_INSTALL`.
    pub(crate) batch_pack_once_spent: Arc<BTreeMap<Id, BTreeMap<Name, Id>>>,
    /// Ordinary role presets carried by the latest admitted `core_pack::ACT_INSTALL` per pack,
    /// folded in Vault's own order (never read from local catalogues or declaration bytes).
    pub(crate) install_presets: Arc<BTreeMap<Name, BTreeMap<Name, BTreeSet<Name>>>>,
    /// Cached ordinary-answer `RoleTable`: `roles` joined with `install_presets`, built lazily
    /// once per folded state when `install_presets` is non-empty.
    pub(crate) answer_roles: OnceLock<Arc<RoleTable>>,
    /// True once `max_hops_rows` has been captured from the un-narrowed store snapshot via
    /// [`Folded::refresh_role_table`].
    pub(crate) max_hops_rows_loaded: bool,
    /// Un-narrowed Setting rows (default, value, and pin rows) for `grant.delegation.max_hops`,
    /// captured by [`Folded::refresh_role_table`] so [`Folded::max_hops_in_force`] delegates to
    /// `core_setting::value_in_force` without reading a `NarrowedView`.
    pub(crate) max_hops_rows: Arc<BTreeMap<RowKey, Row>>,
}

impl Values {
    fn empty() -> Values {
        let role_value = Value::Map(BTreeMap::new());
        Values {
            ends: ProvedEnds::default(),
            ancestry: Ancestry::new(),
            order: Vec::new(),
            roles: RoleTable::read(&role_value),
            role_value,
            owners: OnceLock::new(),
            last_root: None,
            catalogue_loaded: false,
            active_pins: Arc::new(BTreeMap::new()),
            active_descriptors: Arc::new(Vec::new()),
            active_descriptors_by_verb: Arc::new(BTreeMap::new()),
            setting_act_signers: Arc::new(BTreeMap::new()),
            batch_pack_once_spent: Arc::new(BTreeMap::new()),
            install_presets: Arc::new(BTreeMap::new()),
            answer_roles: OnceLock::new(),
            max_hops_rows_loaded: false,
            max_hops_rows: Arc::new(BTreeMap::new()),
        }
    }
}

struct MaxHopsRowsView<'a>(&'a BTreeMap<RowKey, Row>);

impl View for MaxHopsRowsView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let start = RowKey::new(table.clone(), prefix.to_vec());
        self.0
            .range(start..)
            .take_while(|(k, _)| k.table == *table && k.key.starts_with(prefix))
            .map(|(k, v)| (k.key.clone(), v.clone()))
            .collect()
    }

    fn seq(&self) -> u64 {
        0
    }

    fn kind_of(&self, _kind: &Name) -> Option<ReaderRule> {
        None
    }
}

/// What every fold step is handed besides a view and an act: the tables of declarations (the
/// key table for Setting's rule), the two clocks, this machine and this copy.
#[derive(Clone, Copy)]
pub struct FoldContext<'a> {
    pub tables: &'a Tables,
    pub times: Times,
    /// This machine's id (the storage id of this copy while the vault has no root).
    pub machine: Id,
    pub copy: &'a CopyState,
}

impl<'a> FoldContext<'a> {
    pub fn of(read: &'a ReadState) -> FoldContext<'a> {
        FoldContext {
            tables: &read.tables,
            times: read.times,
            machine: read.machine,
            copy: &read.copy,
        }
    }
}

impl Folded {
    /// The folded state of a store with nothing in it.
    pub fn empty() -> Folded {
        Folded {
            vault: core_vault::VaultPart::empty().into(),
            people: Default::default(),
            grant: Default::default(),
            machine: Default::default(),
            setting: Default::default(),
            secret: Default::default(),
            rooted: false,
            store_seq: 0,
            copies: Default::default(),
            scope: Default::default(),
            once_yes: Default::default(),
            pins: Default::default(),
            values: Values::empty().into(),
        }
    }

    /// The state the fold of a log starts from: the first commit is in (made, not rooted) and
    /// no part holds anything. The first signed act empties every part again, so a vault of
    /// start C that is rooted folds its rooting commit into empty parts (People's notes).
    pub(crate) fn base(view: &dyn View, keys: &KeyTable) -> Folded {
        let mut f = Folded::empty();
        f.vault = VaultPart::made().into();
        f.store_seq = view.seq();
        f.refresh_role_table(view, keys);
        f
    }

    /// The whole log, folded in Vault's order, each act through the same step as `call` and
    /// `receive` use (step 2, 4.4 `open`). Nothing is written: the verdicts on disk are the ones
    /// the commits of these acts wrote.
    // TRIAL[gate-g4-2]: the brief's `from_log(view)` cannot fold: Setting's rule needs the key table and People's the clock, so the context is handed in. No checkpoint: the trial folds from the first act (a real open starts at the last checkpoint, which holds every part).
    pub fn from_log(view: &dyn View, cx: &FoldContext<'_>) -> Result<Folded, Refusal> {
        Ok(crate::fold::fold_log(view, cx)?.0)
    }

    /// Start C, no root: each notion's part made from the rows of this one machine (step 2, 4.5;
    /// VA-12). People and Grant make theirs with `part_from_rows`, Setting with `from_rows`.
    /// Machine's part is `MachinePart::one_machine(storage id)`: "This copy is the one machine: it
    /// has no profile, and its storage id names it" (step 2, 4.5): it is in and is the home, with
    /// no record (Machine's second pass; line-8 closed for this machine).
    pub fn from_rows(view: &dyn View, cx: &FoldContext<'_>) -> Result<Folded, Refusal> {
        if core_vault::log::identity(view).is_some() {
            return Err(Refusal::new(
                ROOTED_STORE,
                "this store holds a vault id: its folded state is made from its log",
            ));
        }
        let mut f = Folded::empty();
        f.vault = VaultPart::made().into();
        f.people = core_people::person::part_from_rows(view).into();
        // Rows of Grant that do not read give nothing (GR-1); Grant names them, the fold drops them.
        f.grant = (core_grant::rows::part_from_rows(view).0).into();
        f.setting = SettingPart::from_rows(view).into();
        // Scope's rooms and private threads, each row read strictly under its own id.
        f.scope = core_scope::acts::Rosters::from_rows(view)?.into();
        // TRIAL[join-t26-one-name]: this form names the one machine by the copy's storage id, as the trial did; it stays only until `open` and `bring_in` call `at_open_of_key` with the signing key the keystore holds.
        f.machine = core_machine::MachinePart::one_machine(cx.copy.storage).into();
        f.store_seq = view.seq();
        f.refresh_role_table(view, &cx.tables.keys);
        crate::fold::old_powers::sync_folded_grant_translations(&mut f, view, cx.tables, true);
        f.refresh_owners();
        f.sync_house_room_grants();
        Ok(f)
    }

    /// Recomputes derived standing role-free Talk Grants at the vault's default place for every
    /// live admitted agent currently on the house room's roster.
    pub fn sync_house_room_grants(&mut self) {
        let place = house_room_place();
        let Some(room) = self.scope.rooms.values().find(|r| *r.place() == place) else {
            self.grant.sync_house_room_grants(None, &[]);
            return;
        };
        let members: Vec<PersonId> = self
            .people
            .everyone_in()
            .into_iter()
            .filter(|p| {
                self.people.kind(p) == Some(core_people::PersonKind::Agent)
                    && room.state_of_with_implicit(&p.0, true) == core_scope::room::RoomState::In
            })
            .collect();
        self.grant
            .sync_house_room_grants(Some((room.room(), place)), &members);
    }

    /// Card T26 (MA-6): start C with the one machine named by its signing key (the public half of the
    /// key the keystore holds before the first commit), the name its profile carries after the rooting.
    pub fn from_rows_of_key(
        view: &dyn View,
        cx: &FoldContext<'_>,
        machine_key: &PublicKey,
    ) -> Result<Folded, Refusal> {
        let mut f = Folded::from_rows(view, cx)?;
        f.machine = core_machine::MachinePart::one_machine_of_key(machine_key).into();
        Ok(f)
    }

    /// [`Folded::at_open`] with the machine's signing key: the call for `open` (card T26).
    pub fn at_open_of_key(
        view: &dyn View,
        cx: &FoldContext<'_>,
        machine_key: &PublicKey,
    ) -> Result<Folded, Refusal> {
        match core_vault::log::identity(view) {
            Some(_) => Folded::from_log(view, cx),
            None => Folded::from_rows_of_key(view, cx, machine_key),
        }
    }

    /// At `open`: from the log when the store holds a vault id (a rooted vault, or a machine that
    /// was paired), else from the rows (start C).
    pub fn at_open(view: &dyn View, cx: &FoldContext<'_>) -> Result<Folded, Refusal> {
        match core_vault::log::identity(view) {
            Some(_) => Folded::from_log(view, cx),
            None => Folded::from_rows(view, cx),
        }
    }

    /// How the vault is rooted, in People's form of it (Vault's part, handed down).
    pub fn rooting(&self) -> Rooting {
        let key = self.vault.root().map(|r| r.key).or(self.values.last_root);
        match (self.vault.rooted_by(), key) {
            (Some(RootedBy::OwnerKey), Some(root)) => Rooting::SelfHosted { root },
            (Some(RootedBy::OurHost), Some(host)) => Rooting::Hosted { host },
            _ => Rooting::None,
        }
    }

    pub fn effective_grants(
        &self,
        subject: core_grant::Holder,
        circle: core_grant::CircleRef,
        now: core_rows::scope::Moment,
    ) -> core_grant::circles::Effective<'_> {
        self.grant.effective(subject, circle, now)
    }

    pub(crate) fn grant_policy(
        &self,
        view: &dyn View,
        keys: &KeyTable,
        ancestors: Option<&BTreeSet<Id>>,
    ) -> core_grant::access::Policy {
        use core_decls::grant::keys::CIRCLE_VISIBILITY;
        use core_grant::access::{Policy, Visibility};
        let read = |key: Name, place| {
            let Some(decl) = keys.get(&key) else {
                return Value::Absent;
            };
            let empty = view
                .get(&core_setting::default_row_key(&key))
                .and_then(|r| r.read::<DefaultRow>())
                .filter(|r| r.key == key && core_setting::value_fits(decl, &r.value))
                .map_or(SlotRead::Unreadable, |r| SlotRead::Value(r.value));
            let slot = SlotId { key, place };
            let result = match ancestors {
                Some(ids) => self
                    .setting
                    .read_among(&slot, keys, &empty, ids)
                    .map(|r| r.0),
                None => self.setting.read(&slot, keys, &empty).map(|r| r.0),
            };
            match result {
                Some(SlotRead::Value(value)) => value,
                _ => decl.strictest.clone(),
            }
        };
        let mut policy = Policy::resolved(|key| read(key, SettingPlace::Vault));
        for slot in self.setting.slots().filter(|s| s.key == CIRCLE_VISIBILITY) {
            if let Some(id) = core_grant::CircleRef::from_place(slot.place) {
                let value = read(CIRCLE_VISIBILITY, slot.place);
                policy.visibility.insert(id, Visibility::read(&value));
            }
        }
        policy
    }

    /// The Owners who are in (Grant's answer), in id order.
    pub fn owners(&self) -> &[PersonId] {
        self.values
            .owners
            .get_or_init(|| core_grant::owners(&self.grant, &self.people))
    }

    /// The value of the role table in force at the vault: the strictest (no role) when the key is
    /// not declared or its value cannot be read ("Bottom: the mint is refused").
    pub fn role_value(&self) -> &Value {
        &self.values.role_value
    }

    /// The role table read once from [`Folded::role_value`], for `core_grant::judge_with`.
    pub fn role_table(&self) -> Result<&RoleTable, &Refusal> {
        self.values.roles.as_ref()
    }

    /// Ordinary role presets carried by the latest admitted `ACT_INSTALL` of `pack` in this fold.
    pub fn install_presets_of(&self, pack: &Name) -> Option<&BTreeMap<Name, BTreeSet<Name>>> {
        self.values.install_presets.get(pack)
    }

    /// All ordinary role presets folded from admitted `ACT_INSTALL` acts, keyed by pack name.
    pub fn install_presets(&self) -> &BTreeMap<Name, BTreeMap<Name, BTreeSet<Name>>> {
        &self.values.install_presets
    }

    /// Replaces the folded ordinary role presets for `pack` (empty clears `pack`) and invalidates
    /// the cached ordinary-answer role table.
    pub(crate) fn set_install_presets(
        &mut self,
        pack: Name,
        presets: BTreeMap<Name, BTreeSet<Name>>,
    ) {
        let changed = if presets.is_empty() {
            Arc::make_mut(&mut self.values.install_presets)
                .remove(&pack)
                .is_some()
        } else {
            let map = Arc::make_mut(&mut self.values.install_presets);
            if map.get(&pack) == Some(&presets) {
                false
            } else {
                map.insert(pack, presets);
                true
            }
        };
        if changed {
            self.values.answer_roles = OnceLock::new();
        }
    }

    /// Clears all folded install role presets and invalidates the cached answer role table.
    pub(crate) fn clear_install_presets(&mut self) {
        if !self.values.install_presets.is_empty() {
            Arc::make_mut(&mut self.values.install_presets).clear();
            self.values.answer_roles = OnceLock::new();
        }
    }

    /// The role table for ordinary Check-in answers and `checkin.once_yes` (`ordinary_answer_power`):
    /// `grant.role_scope` Setting from the log joined with the ordinary role presets carried by
    /// admitted `ACT_INSTALL` acts folded so far. Leaves [`Folded::role_table`] untouched for
    /// Grant folding and Setting reads, and never reads local catalogues or declaration bytes.
    pub fn answer_role_table(&self) -> Result<&RoleTable, &Refusal> {
        if self.values.install_presets.is_empty() {
            return self.values.roles.as_ref();
        }
        let roles = self.values.roles.as_ref()?;
        let combined = self.values.answer_roles.get_or_init(|| {
            let mut table = roles.clone();
            for pack_presets in self.values.install_presets.values() {
                table = table.with_presets(pack_presets);
            }
            Arc::new(table)
        });
        Ok(combined.as_ref())
    }

    /// Unified Grant judgement for a registered act power (`x.power.y`), returning concrete
    /// authorizing Grant sources (structural Owner, role + membership Grant, explicit Grant
    /// including translated live `setting.key.<K>`, or revocable translated `LegacyVaultOpening`)
    /// or `Missing`.
    ///
    /// Live evaluation reads only Grant and People (never the legacy Setting slot directly);
    /// historical evaluation privately decodes legacy slots at the act's own parents.
    pub fn act_power_at(
        &self,
        query: &core_grant::ActPowerQuery<'_>,
    ) -> core_grant::ActPowerJudgement {
        let historical_legacy = match &query.context {
            core_grant::ActPowerContext::Live { .. } => None,
            core_grant::ActPowerContext::Historical { act, .. } => {
                crate::fold::old_powers::historical_legacy_opening_at(self, query.descriptor, act)
            }
        };
        core_grant::judge_act_power(
            &self.grant,
            &self.people,
            self.role_table(),
            query,
            true,
            historical_legacy.as_ref(),
        )
    }

    /// Iterator over active registered [`core_grant::ActPowerDescriptor`]s from in-force pinned
    /// declarations (only active installed packs and `core` participate).
    pub fn active_act_power_descriptors<'a>(
        &'a self,
        tables: &'a Tables,
    ) -> std::vec::IntoIter<core_grant::ActPowerDescriptor> {
        crate::fold::old_powers::active_descriptors_for(self, tables).into_iter()
    }

    /// Looks up the active registered [`core_grant::ActPowerDescriptor`] for `verb`, if in force.
    /// `pack.accept_non_widening_upgrades` shares `pack.accept_upgrade`'s exact act power so
    /// authorization is identical without introducing a separate power.
    pub fn act_power_descriptor(
        &self,
        tables: &Tables,
        verb: &Name,
    ) -> Option<core_grant::ActPowerDescriptor> {
        let lookup = if *verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES {
            &core_pack::verbs::ACCEPT_UPGRADE
        } else {
            verb
        };
        if self.values.catalogue_loaded {
            return self
                .values
                .active_descriptors_by_verb
                .get(lookup)
                .map(|&idx| self.values.active_descriptors[idx].clone());
        }
        let has_core_act_power = tables
            .act_powers
            .iter()
            .any(|d| d.owner == core_pack::CORE && d.what.verb == *lookup);
        if !has_core_act_power
            && core_decls::grant::owner_open_key(lookup.as_str())
                .is_none_or(|k| tables.keys.get(&k).is_none())
        {
            return None;
        }
        self.active_act_power_descriptors(tables)
            .find(|d| d.verb() == lookup)
    }

    /// True when at least one pin of a batch `pack.accept_non_widening_upgrades` once-yes has
    /// already been consumed in the fold.
    pub fn has_batch_pack_once_spent(&self, once_act: &Id) -> bool {
        self.values
            .batch_pack_once_spent
            .get(once_act)
            .is_some_and(|spent| !spent.is_empty())
    }

    /// In-force pinned declarations currently folded on this state.
    pub fn active_in_force_pins(&self) -> &BTreeMap<Name, core_pack_api::Pin> {
        &self.values.active_pins
    }

    /// Refreshes the in-force catalogue pins and synchronizes Grant's deterministic legacy
    /// translations when the catalogue changes (e.g. pack install, switch off, removal).
    pub fn refresh_active_catalogue(&mut self, view: &dyn View, tables: &Tables) {
        crate::fold::old_powers::sync_folded_grant_translations(self, view, tables, true);
    }

    /// Verifies an authenticated [`core_grant::ActPowerBinding`] on a new power-backed signed
    /// effect: checks exact power, active declaration pin, reconstructed Project ancestry at the
    /// act's parents, issuer basis, and exact role-power cell revision at the act's parents.
    pub fn verify_act_power_binding(
        &self,
        view: &dyn View,
        tables: &Tables,
        act: &core_vault::SignedAct,
        descriptor: &core_grant::ActPowerDescriptor,
        binding: &core_grant::ActPowerBinding,
    ) -> Result<core_grant::ActPowerAllowed, Refusal> {
        if binding.power != *descriptor.branch_power() {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                format!(
                    "bound power {} does not match registered act power {}",
                    binding.power,
                    descriptor.branch_power()
                ),
            ));
        }
        let active_pin = self
            .active_act_power_descriptors(tables)
            .find(|d| {
                d.verb() == descriptor.verb() && d.branch_power() == descriptor.branch_power()
            })
            .and_then(|d| d.pin_hash());
        if active_pin != Some(binding.declaration_pin) {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "bound declaration pin does not match the active in-force declaration",
            ));
        }
        let signer_excluded =
            act.body.actor.is_some() || crate::fold::signer_machine(self, act).is_some();
        let proves = crate::fold::signer_proves(self, act).ok_or_else(|| {
            Refusal::new(
                core_grant::words::SIGNER_UNKNOWN,
                "the act's signer proves nobody in the vault",
            )
        })?;
        let chain = crate::fold::project_chain_at(view, self, Some(binding.reach));
        let mut ancestry = self.values.ancestry.clone();
        ancestry.add(act);
        let at = core_grant::ActAt {
            act: act.id(),
            parents: &act.body.parents,
            ancestry: &ancestry,
            ends: &self.values.ends.grant,
        };
        let query = core_grant::ActPowerQuery {
            descriptor,
            holder: core_decls::grant::Holder::person(proves.person),
            reach: &binding.reach,
            chain: &chain,
            route: core_grant::ActPowerRoute::Historical {
                direct_owner_eligible: proves.owner_grade(),
                signer_excluded,
            },
            context: core_grant::ActPowerContext::Historical {
                act_moment: act.body.at,
                act: &at,
            },
            role_presets: None,
        };
        let allowed = self.act_power_at(&query).into_result()?;
        if allowed.proposal_only {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "a proposal-only Grant does not authorize full signed execution",
            ));
        }
        let basis_matches = match &binding.basis {
            core_grant::ActPowerBasis::Owner { grant } => {
                binding.role_revision.is_empty()
                    && allowed
                        .sources
                        .iter()
                        .any(|s| matches!(s, core_grant::ActPowerSource::Owner { grant: g } if g == grant))
            }
            core_grant::ActPowerBasis::Role {
                role,
                membership_grant,
                role_reach,
            } => {
                let cell = core_grant::RolePowerCell::new(
                    role.clone(),
                    binding.power.clone(),
                    *role_reach,
                )?;
                let expected_rev = self.grant.role_power_heads(&cell, Some(&at));
                let mut bound_rev = binding.role_revision.clone();
                bound_rev.sort();
                bound_rev.dedup();
                bound_rev == expected_rev
                    && allowed.sources.iter().any(|s| {
                        matches!(
                            s,
                            core_grant::ActPowerSource::Role {
                                role: r,
                                membership_grant: mg,
                                role_reach: rr,
                                ..
                            } if r == role && mg == membership_grant && rr == role_reach
                        )
                    })
            }
            core_grant::ActPowerBasis::Explicit { grant } => {
                binding.role_revision.is_empty()
                    && allowed
                        .sources
                        .iter()
                        .any(|s| matches!(s, core_grant::ActPowerSource::Explicit { grant: g, .. } if g == grant))
            }
            core_grant::ActPowerBasis::LegacyOpening { grant } => {
                binding.role_revision.is_empty()
                    && allowed
                        .sources
                        .iter()
                        .any(|s| matches!(s, core_grant::ActPowerSource::LegacyVaultOpening { grant: g, .. } if g == grant))
            }
        };
        if !basis_matches {
            return Err(Refusal::new(
                core_grant::words::MISSING_POWER,
                "bound issuer basis or role revision does not match authority at the act's parents",
            ));
        }
        Ok(allowed)
    }

    /// The ancestry of the whole log this state was folded from.
    pub fn ancestry(&self) -> &Ancestry {
        &self.values.ancestry
    }

    /// The acts of the log, in the order they were folded.
    pub fn order(&self) -> &[ActId] {
        &self.values.order
    }

    /// When a key's standing started and ended in the fold, if it ever stood: the root's by
    /// Vault's part, a person's key by People's `key_standing_acts`, a machine's by Machine's
    /// `standing_acts` (gate-g4-1: the Gate keeps no record of its own).
    pub fn standing_of(&self, key: &PublicKey) -> Option<KeyStanding> {
        if let Some(r) = self.vault.root().filter(|r| r.key == *key) {
            return Some(KeyStanding {
                since: r.since,
                until: None,
            });
        }
        if let (Some(since), _) = self.people.key_standing_acts(key) {
            // The end that holds now (a lifted end does not); card T2: a proved end holds even where People's part
            // does not show it yet.
            let until = self.people.key_standing_end(key).or_else(|| {
                self.values
                    .ends
                    .of_key(&self.people, key)
                    .find(|end| !self.people.end_lifted_now(key, end))
            });
            return Some(KeyStanding { since, until });
        }
        let m = self.machine.machine_of_key(key)?;
        match self.machine.standing_acts(&m) {
            (Some(since), until) => Some(KeyStanding { since, until }),
            _ => None,
        }
    }

    /// Card T2: holds an end proved on its own branch. Machine keeps its own (`MachinePart::hold_end`);
    /// People's and Grant's are handed to each judgement from here.
    pub(crate) fn hold_end(&mut self, end: ActId, took: Took) {
        if let Took::Machine(m) = &took {
            self.machine.hold_end(*m, end);
        }
        self.values.ends.hold(end, took);
    }

    /// After a fold of Machine's, the ends of machines held here follow Machine's word on every one of them
    /// (`MachinePart::end_counts_for_nothing_because`), not on the arriving end alone: an end that now loses its
    /// moment is held no longer (it reaches no act and ends no Grant in this fold), and an end of `lost_before`
    /// (Machine's losers before that fold, each with its machine) that Machine took again is held again. Machine's
    /// part moved its own list in the same fold, so the two lists hold the same ends.
    pub(crate) fn follow_machine_ends(&mut self, lost_before: BTreeMap<ActId, MachineId>) {
        let machine = &self.machine;
        let lost = |end: &ActId| machine.end_counts_for_nothing_because(end).is_some();
        self.values.ends.machine.retain(|end, _| !lost(end));
        self.values
            .ends
            .machine
            .extend(lost_before.into_iter().filter(|(end, _)| !lost(end)));
    }

    /// Machine's part made new (the first act empties every part) holds the proved ends again.
    pub(crate) fn hold_machine_ends_again(&mut self) {
        for (end, m) in &self.values.ends.machine {
            self.machine.hold_end(*m, *end);
        }
    }

    /// Grant's or People's part moved: the Owners are read again the next time they are asked for.
    pub(crate) fn refresh_owners(&mut self) {
        self.values.owners = OnceLock::new();
    }

    /// Effective `grant.delegation.max_hops` along `chain`, evaluated from the un-narrowed
    /// Setting rows captured by [`Folded::refresh_role_table`] via
    /// `core_setting::value_in_force` (preserving Pin, rank, meet, and SG-2 fail-closed-to-0
    /// semantics without querying a `NarrowedView`).
    ///
    /// Falls back to `self.grant.policy().max_hops` when `MAX_HOPS` is absent from `keys` or
    /// before [`Folded::refresh_role_table`] has populated rows on a synthetic `Folded::empty()`.
    pub fn max_hops_in_force(&self, keys: &KeyTable, chain: &core_scope::ParentChain) -> usize {
        let key = core_decls::grant::keys::MAX_HOPS;
        if keys.get(&key).is_none() || !self.values.max_hops_rows_loaded {
            return self.grant.policy().max_hops;
        }
        let at = ReadAt {
            chain: chain.clone(),
            person: None,
            machine: None,
            item: None,
            row: None,
        };
        core_setting::value_in_force(
            &MaxHopsRowsView(&self.values.max_hops_rows),
            keys,
            &key,
            &at,
        )
        .map(|f| f.value.as_int().unwrap_or(0).max(0) as usize)
        .unwrap_or(0)
    }

    /// The role table in force: Setting's part at the vault's slot, over the accepted default
    /// the first commit wrote; a lost default reads as the strictest (SG-2), and so does a stored
    /// default that does not fit the key (Setting's `value_fits`: a role's power named twice).
    // TRIAL[join-setting-default]: Setting's own reader of a fitted default (`row::read_default`) is not public; the same condition is asked here through `value_fits`.
    pub fn refresh_role_table(&mut self, view: &dyn View, keys: &KeyTable) {
        let max_hops_key = core_decls::grant::keys::MAX_HOPS;
        if let Some(decl) = keys.get(&max_hops_key) {
            let policy = self.grant_policy(view, keys, None);
            self.grant.resolve_policy(policy);
            let mut rows = BTreeMap::new();
            let default_key = core_setting::default_row_key(&max_hops_key);
            if let Some(row) = view.get(&default_key) {
                rows.insert(default_key, row);
            }
            let table = if decl.retired {
                core_setting::TABLE_SHAPE
            } else {
                core_setting::TABLE_VALUE
            };
            let val_prefix = [max_hops_key.as_str().as_bytes(), &[0]].concat();
            for (raw_key, row) in view.scan(&table, &val_prefix) {
                rows.insert(RowKey::new(table.clone(), raw_key), row);
            }
            let pin_prefix = [
                b"\0pin\0".as_slice(),
                max_hops_key.as_str().as_bytes(),
                &[0],
            ]
            .concat();
            for (raw_key, row) in view.scan(&table, &pin_prefix) {
                rows.insert(RowKey::new(table.clone(), raw_key), row);
            }
            if *self.values.max_hops_rows != rows {
                self.values.max_hops_rows = Arc::new(rows);
            }
            if !self.values.max_hops_rows_loaded {
                self.values.max_hops_rows_loaded = true;
            }
        } else {
            if !self.values.max_hops_rows.is_empty() {
                self.values.max_hops_rows = Arc::new(BTreeMap::new());
            }
            if self.values.max_hops_rows_loaded {
                self.values.max_hops_rows_loaded = false;
            }
        }
        let value = match keys.get(&KEY_ROLE_TABLE) {
            None => Value::Map(BTreeMap::new()),
            Some(decl) => {
                let empty = match view
                    .get(&core_setting::default_row_key(&KEY_ROLE_TABLE))
                    .and_then(|r| r.read::<DefaultRow>())
                {
                    Some(d)
                        if d.key == KEY_ROLE_TABLE && core_setting::value_fits(decl, &d.value) =>
                    {
                        SlotRead::Value(d.value)
                    }
                    _ => SlotRead::Unreadable,
                };
                let slot = SlotId {
                    key: KEY_ROLE_TABLE,
                    place: SettingPlace::Vault,
                };
                match self.setting.read(&slot, keys, &empty) {
                    Some((SlotRead::Value(v), _)) => v,
                    _ => decl.strictest.clone(),
                }
            }
        };
        if value != self.values.role_value {
            self.values.roles = RoleTable::read(&value);
            self.values.role_value = value;
            self.values.answer_roles = OnceLock::new();
        }
        if keys.get(&KEY_ROLE_TABLE).is_some() {
            self.grant.import_role_table(&self.values.role_value);
        } else {
            self.grant.clear_imported_role_table();
        }
    }
}
