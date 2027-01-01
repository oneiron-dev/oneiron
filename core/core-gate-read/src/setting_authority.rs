//! Live preflight and signed replay apply the same Setting Limits.
//! Risky writes and pins require vault authority, even when a narrower
//! Project or Circle Limit can block the write.

use crate::folded::Folded;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, Reach};
use core_decls::setting::{SetBy, SettingPlace};
use core_grant::{ActAt, HolderPerson};
use core_rows::scope::{Axis, Moment, Place};
use core_rows::store::View;
use core_scope::ParentChain;
use core_setting::OwnerGrant;
use core_vault::SignedAct;
use std::collections::BTreeMap;

fn vault_place() -> Place {
    core_vault::log::log_place()
}

/// Verdict of judging an ordinary `setting.set` standing Grant at a [`Reach`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetGrantVerdict {
    /// Allowed under standing authority; carries the first cited Grant id (or `None` for an Owner).
    Allowed(Option<Id>),
    /// Allowed only through a proposal Grant, which never grants standing write power.
    ProposalOnly,
    /// Refused by Grant's judge.
    Refused(Refusal),
}

/// Where a Limit can block a write. Use [`positive_write_reach_for`] to
/// determine which Grants can authorize it.
pub fn slot_suppression_reach(place: &SettingPlace, context_place: Option<Place>) -> Reach {
    match place {
        SettingPlace::Project(project) => Reach::At(Place {
            project: Axis::One(*project),
            ..vault_place()
        }),
        SettingPlace::Circle(_) => context_place.map_or(Reach::Vault, Reach::At),
        SettingPlace::Vault
        | SettingPlace::Person(_)
        | SettingPlace::Machine(_)
        | SettingPlace::Item(_)
        | SettingPlace::Row(_)
        | SettingPlace::PersonAtRow { .. } => Reach::Vault,
    }
}

/// Positive write reach for ordinary `setting.set` Grants and direct-power `checkin.once_yes`.
///
/// `SetBy::Risky` writes ALWAYS stay at `Reach::Vault`; non-risky ordinary value writes use
/// [`slot_suppression_reach`].
pub fn positive_write_reach(
    mark: Option<SetBy>,
    place: &SettingPlace,
    context_place: Option<Place>,
) -> Reach {
    positive_write_reach_for(mark, place, context_place, false)
}

/// Positive write reach for `setting.set` Grants and direct-power `checkin.once_yes`, accounting
/// for explicit [`core_decls::setting::WriteMode::Pin`] overrides.
///
/// Every Pin write/clear (both `SetBy::Normal` and `SetBy::Risky`) and every `SetBy::Risky` write
/// ALWAYS stays at `Reach::Vault`.
pub fn positive_write_reach_for(
    mark: Option<SetBy>,
    place: &SettingPlace,
    context_place: Option<Place>,
    is_pin: bool,
) -> Reach {
    if is_pin || mark == Some(SetBy::Risky) {
        return Reach::Vault;
    }
    slot_suppression_reach(place, context_place)
}

/// True when `holder` is suppressed for `act_kind` at `Reach::Vault`.
pub fn act_suppressed(
    folded: &Folded,
    holder: Holder,
    act_kind: &Name,
    now: Moment,
    at: Option<&ActAt<'_>>,
) -> bool {
    core_grant::judge::suppressed_at(
        &folded.grant,
        holder,
        act_kind,
        &Reach::Vault,
        &ParentChain::default(),
        now,
        at,
    )
}

/// True when `holder` is an unsuppressed Owner for `act_kind`.
///
/// When `at` is `Some(at)` (historical signed fold), also requires an Owner-role Grant that stood
/// for `at`.
pub fn holder_is_owner_for_act(
    folded: &Folded,
    holder: Holder,
    act_kind: &Name,
    now: Moment,
    at: Option<&ActAt<'_>>,
) -> bool {
    let Some(person) = holder.as_person() else {
        return false;
    };
    if !core_grant::is_owner(person, &folded.grant, &folded.people) {
        return false;
    }
    if let Some(at) = at
        && !folded.grant.standing_of(&holder).iter().any(|g| {
            core_grant::judge::is_owner_grant(g) && core_grant::stands_for(&folded.grant, &g.id, at)
        })
    {
        return false;
    }
    !act_suppressed(folded, holder, act_kind, now, at)
}

#[derive(Clone, Copy)]
enum AuthorityAt<'a> {
    Live(&'a core_setting::KeyTable),
    Historical(&'a ActAt<'a>),
}

#[derive(Clone, Copy)]
pub struct SettingAuthority<'a> {
    folded: &'a Folded,
    view: &'a dyn View,
    now: Moment,
    at: AuthorityAt<'a>,
}

impl<'a> SettingAuthority<'a> {
    fn act(&self) -> Option<&'a ActAt<'a>> {
        match self.at {
            AuthorityAt::Live(_) => None,
            AuthorityAt::Historical(at) => Some(at),
        }
    }

    pub fn live(
        folded: &'a Folded,
        keys: &'a core_setting::KeyTable,
        view: &'a dyn View,
        now: Moment,
    ) -> Self {
        Self {
            folded,
            view,
            now,
            at: AuthorityAt::Live(keys),
        }
    }

    pub fn for_act(
        folded: &'a Folded,
        view: &'a dyn View,
        act: &SignedAct,
        at: &'a ActAt<'a>,
    ) -> Self {
        Self {
            folded,
            view,
            now: act.body.at,
            at: AuthorityAt::Historical(at),
        }
    }

    fn judge_power(
        &self,
        holder: Holder,
        power: &Name,
        reach: &Reach,
        chain: &ParentChain,
    ) -> core_grant::Verdict {
        match self.at {
            AuthorityAt::Historical(at) => core_grant::judge_act(
                &holder,
                power,
                reach,
                &self.folded.grant,
                self.folded.role_table(),
                &self.folded.people,
                chain,
                self.now,
                at,
            ),
            AuthorityAt::Live(keys) => crate::judge::judge_with_table_max_hops_folded(
                self.folded,
                keys,
                &holder,
                power,
                reach,
                self.folded.role_table(),
                chain,
                self.now,
            ),
        }
    }

    /// True when `holder` is suppressed for `act_kind` at `Reach::Vault`.
    pub fn act_suppressed(&self, holder: Holder, act_kind: &Name) -> bool {
        act_suppressed(self.folded, holder, act_kind, self.now, self.act())
    }

    /// True when a slot write of `(key, place)` under `act_kind` is suppressed by an active Limit
    /// on `act_kind`, `setting.set`, or `setting.key.<key>` at the slot's suppression reach (and,
    /// when `check_narrower_context` is set, at a narrower `context_place`).
    #[allow(clippy::too_many_arguments)]
    pub fn slot_write_suppressed(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool {
        self.write_suppressed(
            holder,
            act_kind,
            key,
            place,
            context_place,
            check_narrower_context,
            false,
        )
    }

    /// True when a Pin write/clear of `(key, place)` under `act_kind` is suppressed by an active
    /// Limit on `act_kind`, `setting.set`, or `setting.key.<key>` at EITHER `slot_suppression_reach`
    /// (plus narrower `context_place` when requested) OR `Reach::Vault`.
    #[allow(clippy::too_many_arguments)]
    pub fn pin_write_suppressed(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool {
        self.write_suppressed(
            holder,
            act_kind,
            key,
            place,
            context_place,
            check_narrower_context,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn write_suppressed(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
        is_pin: bool,
    ) -> bool {
        let key_power = core_grant::judge::setting_key_power(key);
        let blocked = |reach: Reach| {
            let chain = crate::fold::project_chain_at(self.view, self.folded, Some(reach));
            let suppressed = |power: &Name| {
                core_grant::judge::suppressed_at(
                    &self.folded.grant,
                    holder,
                    power,
                    &reach,
                    &chain,
                    self.now,
                    self.act(),
                )
            };
            suppressed(act_kind)
                || (*act_kind != core_setting::ACT_SET && suppressed(&core_setting::ACT_SET))
                || key_power.as_ref().is_some_and(suppressed)
        };
        let slot = slot_suppression_reach(place, context_place);
        if blocked(slot) {
            return true;
        }
        if let Some(cx) = context_place.filter(|_| check_narrower_context)
            && Reach::At(cx) != slot
        {
            let narrower = match slot {
                Reach::Vault => true,
                Reach::At(at) => {
                    cx.is_inside(&at)
                        || matches!(place, SettingPlace::Project(id) if cx.project == Axis::One(*id))
                }
            };
            if narrower && blocked(Reach::At(cx)) {
                return true;
            }
        }
        is_pin && slot != Reach::Vault && blocked(Reach::Vault)
    }

    pub fn holder_is_owner_for_act(&self, holder: Holder, act_kind: &Name) -> bool {
        holder_is_owner_for_act(self.folded, holder, act_kind, self.now, self.act())
    }

    /// True when `holder` is an unsuppressed Owner for `act_kind` and is not suppressed for
    /// writing `(key, place)`.
    #[allow(clippy::too_many_arguments)]
    pub fn holder_is_owner_for_slot(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool {
        self.holder_is_owner_for_act(holder, act_kind)
            && !self.slot_write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
            )
    }

    /// Mode-aware Owner check: enforces suppression at both `slot_suppression_reach` and
    /// `Reach::Vault` when `is_pin` is true.
    #[allow(clippy::too_many_arguments)]
    pub fn holder_is_owner_for_write(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
        is_pin: bool,
    ) -> bool {
        self.holder_is_owner_for_act(holder, act_kind)
            && !self.write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
                is_pin,
            )
    }

    /// Collects Owner Grants naming unsuppressed keys across `writes` at `grant_reach`, including
    /// the legacy bare-key fallback (`TRIAL[join-setting-key-power]`).
    #[allow(clippy::too_many_arguments)]
    pub fn owner_grants_for_writes<'k, I>(
        &self,
        holder: Holder,
        act_kind: &Name,
        writes: I,
        context_place: Option<Place>,
        check_narrower_context: bool,
        grant_reach: &Reach,
    ) -> Vec<OwnerGrant>
    where
        I: IntoIterator<Item = (&'k Name, &'k SettingPlace)>,
    {
        self.owner_grants_for_writes_with_pins(
            holder,
            act_kind,
            writes.into_iter().map(|(k, p)| (k, p, false)),
            context_place,
            check_narrower_context,
            grant_reach,
        )
    }

    /// Mode-aware [`Self::owner_grants_for_writes`]: checks Pin Limit suppression at both
    /// `slot_suppression_reach` and `Reach::Vault` for any Pin write.
    #[allow(clippy::too_many_arguments)]
    pub fn owner_grants_for_writes_with_pins<'k, I>(
        &self,
        holder: Holder,
        act_kind: &Name,
        writes: I,
        context_place: Option<Place>,
        check_narrower_context: bool,
        grant_reach: &Reach,
    ) -> Vec<OwnerGrant>
    where
        I: IntoIterator<Item = (&'k Name, &'k SettingPlace, bool)>,
    {
        // A Limit on any write of a key suppresses the whole key in this batch.
        let mut keys = BTreeMap::new();
        for (key, place, is_pin) in writes {
            *keys.entry(key).or_insert(false) |= self.write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
                is_pin,
            );
        }
        keys.retain(|_, suppressed| !*suppressed);
        if keys.is_empty() {
            return Vec::new();
        }

        let chain = crate::fold::project_chain_at(self.view, self.folded, Some(*grant_reach));
        let grant_part = &self.folded.grant;
        let people = &self.folded.people;
        let mut owner_grants: Vec<OwnerGrant> = Vec::new();

        for (grant_id, named) in core_grant::judge::owner_grants_naming_keys(
            &holder,
            grant_reach,
            grant_part,
            people,
            &chain,
            self.now,
        ) {
            let named: Vec<Name> = named.into_iter().filter(|k| keys.contains_key(k)).collect();
            if !named.is_empty()
                && self
                    .act()
                    .is_none_or(|at| core_grant::stands_for(grant_part, &grant_id, at))
            {
                owner_grants.push(OwnerGrant {
                    grant: grant_id.0,
                    keys: named,
                });
            }
        }

        // TRIAL[join-setting-key-power]: a Grant whose power is the bare key is still read beside
        // `setting.key.<key>` until all callers give `setting_key_power(&key)`.
        for key in keys.into_keys() {
            let verdict = self.judge_power(holder, key, grant_reach, &chain);
            let Ok(allowed) = verdict.into_result() else {
                continue;
            };
            let named = allowed
                .under
                .iter()
                .filter_map(|u| u.basis.grant())
                .filter_map(|id| grant_part.grant(&id))
                .find(|(g, _)| {
                    !g.kind.is_proposal()
                        && g.powers.contains(key)
                        && matches!(
                            g.giver,
                            core_grant::Giver::Person(giver)
                                if core_grant::is_owner(giver, grant_part, people)
                        )
                });
            if let Some((g, _)) = named {
                owner_grants.push(OwnerGrant {
                    grant: g.id.0,
                    keys: vec![key.clone()],
                });
            }
        }

        owner_grants
    }

    /// Single-slot convenience wrapper around [`Self::owner_grants_for_writes`].
    #[allow(clippy::too_many_arguments)]
    pub fn owner_grants_for_slot(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
        grant_reach: &Reach,
    ) -> Vec<OwnerGrant> {
        self.owner_grants_for_writes(
            holder,
            act_kind,
            [(key, place)],
            context_place,
            check_narrower_context,
            grant_reach,
        )
    }

    /// Mode-aware single-slot Owner Grant lookup.
    #[allow(clippy::too_many_arguments)]
    pub fn owner_grants_for_write(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
        grant_reach: &Reach,
        is_pin: bool,
    ) -> Vec<OwnerGrant> {
        self.owner_grants_for_writes_with_pins(
            holder,
            act_kind,
            [(key, place, is_pin)],
            context_place,
            check_narrower_context,
            grant_reach,
        )
    }

    /// Judges ordinary standing `setting.set` Grant liveness at `reach`, rejecting proposal-only
    /// Grants.
    pub fn set_grant_at(&self, holder: Holder, reach: &Reach) -> SetGrantVerdict {
        let chain = crate::fold::project_chain_at(self.view, self.folded, Some(*reach));
        match self.judge_power(holder, &core_setting::ACT_SET, reach, &chain) {
            core_grant::Verdict::Yes(allowed) => {
                if crate::judge::setting_proposal::grants_cite_proposal(
                    &self.folded.grant,
                    &allowed,
                ) {
                    SetGrantVerdict::ProposalOnly
                } else {
                    SetGrantVerdict::Allowed(
                        allowed
                            .under
                            .iter()
                            .find_map(|u| u.basis.grant())
                            .map(|id| id.0),
                    )
                }
            }
            core_grant::Verdict::No(err) => SetGrantVerdict::Refused(err),
        }
    }

    /// True when `holder` has live non-proposal `setting.set` authority and no active Limit
    /// suppression for `act_kind` and all `writes`.
    #[allow(clippy::too_many_arguments)]
    pub fn writes_grant_live<'w, I>(
        &self,
        holder: Holder,
        act_kind: &Name,
        writes: I,
        mark_of: impl Fn(&Name) -> Option<SetBy>,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool
    where
        I: IntoIterator<Item = (&'w Name, &'w SettingPlace)>,
    {
        self.writes_grant_live_with_pins(
            holder,
            act_kind,
            writes.into_iter().map(|(k, p)| (k, p, false)),
            mark_of,
            context_place,
            check_narrower_context,
        )
    }

    /// Mode-aware [`Self::writes_grant_live`]: every Pin write/clear requires live non-proposal
    /// `setting.set` authority at `Reach::Vault` and zero active Limits at both
    /// `slot_suppression_reach` and `Reach::Vault`.
    #[allow(clippy::too_many_arguments)]
    pub fn writes_grant_live_with_pins<'w, I>(
        &self,
        holder: Holder,
        act_kind: &Name,
        writes: I,
        mark_of: impl Fn(&Name) -> Option<SetBy>,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool
    where
        I: IntoIterator<Item = (&'w Name, &'w SettingPlace, bool)>,
    {
        if self.act_suppressed(holder, act_kind) {
            return false;
        }
        let allowed_at = |reach: &Reach| {
            matches!(
                self.set_grant_at(holder, reach),
                SetGrantVerdict::Allowed(_)
            )
        };
        let single = *act_kind == core_setting::ACT_SET;
        if !single && *act_kind != core_setting::ACT_BATCH {
            return allowed_at(&Reach::Vault);
        }
        let mut checked_slot = false;
        for (key, place, is_pin) in writes {
            if self.write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
                is_pin,
            ) {
                return false;
            }
            if single {
                let reach = positive_write_reach_for(mark_of(key), place, context_place, is_pin);
                if !allowed_at(&reach) {
                    return false;
                }
                checked_slot = true;
            }
        }
        checked_slot || allowed_at(&Reach::Vault)
    }

    /// True when `holder` holds an unsuppressed live non-proposal `setting.set` Grant at
    /// `Reach::Vault` for a `SetBy::Normal` Pin write/clear at `(key, place)`.
    #[allow(clippy::too_many_arguments)]
    pub fn normal_pin_grant_live(
        &self,
        holder: Holder,
        act_kind: &Name,
        key: &Name,
        place: &SettingPlace,
        context_place: Option<Place>,
        check_narrower_context: bool,
    ) -> bool {
        !self.act_suppressed(holder, act_kind)
            && !self.pin_write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
            )
            && matches!(
                self.set_grant_at(holder, &Reach::Vault),
                SetGrantVerdict::Allowed(_)
            )
    }
}

#[cfg(test)]
mod tests;
