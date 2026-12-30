//! Single authoritative read-only evaluator for Setting authority and Limit suppression.
//!
//! Consumed directly by:
//! - historical signed fold (`core_gate_read::fold`), via [`SettingAuthority::for_act`],
//! - live Setting preflight (`core_gate_bodies::core_body::setting`), via [`SettingAuthority::live`],
//! - signed seat-slot hand (`core_gate::call::hands::seat`), via [`SettingAuthority::live`].
//!
//! Negative-suppression reach ([`slot_suppression_reach`]) and positive-grant reach
//! ([`positive_write_reach`]) are kept explicitly separate so `SetBy::Risky` writes never
//! downgrade positive Grant or once-yes reach to a Project or Circle while still honoring
//! Project- and Circle-scoped Limits.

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
use std::collections::BTreeSet;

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

/// Negative-suppression reach for a Setting slot write.
///
/// - `Project(p)` narrows to that project's place.
/// - `Circle(_)` narrows to `context_place` when supplied (else `Reach::Vault`).
/// - Every other place stays at `Reach::Vault`.
///
/// Never conflate this with positive Grant reach for `SetBy::Risky` keys; use
/// [`positive_write_reach`] for positive Grants and direct-power `checkin.once_yes`.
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

/// Read-only Setting-authority and Limit-suppression evaluator shared by signed fold and live
/// preflight.
#[derive(Clone, Copy)]
pub struct SettingAuthority<'a> {
    folded: &'a Folded,
    keys: Option<&'a core_setting::KeyTable>,
    view: &'a dyn View,
    now: Moment,
    at: Option<&'a ActAt<'a>>,
}

impl<'a> SettingAuthority<'a> {
    /// Live preflight evaluator (`at: None`), for core verb bodies and signing hands.
    pub fn live(
        folded: &'a Folded,
        keys: &'a core_setting::KeyTable,
        view: &'a dyn View,
        now: Moment,
    ) -> Self {
        Self {
            folded,
            keys: Some(keys),
            view,
            now,
            at: None,
        }
    }

    /// Historical signed-act evaluator (`now: act.body.at`, `at: Some(at)`), for `fold_setting`.
    pub fn for_act(
        folded: &'a Folded,
        view: &'a dyn View,
        act: &SignedAct,
        at: &'a ActAt<'a>,
    ) -> Self {
        Self {
            folded,
            keys: None,
            view,
            now: act.body.at,
            at: Some(at),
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
            Some(at) => core_grant::judge_act(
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
            None => crate::judge::judge_with_table_max_hops_folded(
                self.folded,
                self.keys.expect("live SettingAuthority carries KeyTable"),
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
        act_suppressed(self.folded, holder, act_kind, self.now, self.at)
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
        let key_power = core_grant::judge::setting_key_power(key);
        let check_at = |reach: &Reach, chain: &ParentChain| {
            core_grant::judge::suppressed_at(
                &self.folded.grant,
                holder,
                act_kind,
                reach,
                chain,
                self.now,
                self.at,
            ) || (*act_kind != core_setting::ACT_SET
                && core_grant::judge::suppressed_at(
                    &self.folded.grant,
                    holder,
                    &core_setting::ACT_SET,
                    reach,
                    chain,
                    self.now,
                    self.at,
                ))
                || key_power.as_ref().is_some_and(|power| {
                    core_grant::judge::suppressed_at(
                        &self.folded.grant,
                        holder,
                        power,
                        reach,
                        chain,
                        self.now,
                        self.at,
                    )
                })
        };

        let slot_reach = slot_suppression_reach(place, context_place);
        let slot_chain = crate::fold::project_chain_at(self.view, self.folded, Some(slot_reach));
        if check_at(&slot_reach, &slot_chain) {
            return true;
        }

        if check_narrower_context && let Some(cx_place) = context_place {
            let cx_reach = Reach::At(cx_place);
            if cx_reach != slot_reach {
                let check_cx = match slot_reach {
                    Reach::Vault => true,
                    Reach::At(slot_place) => {
                        cx_place.is_inside(&slot_place)
                            || matches!(
                                place,
                                SettingPlace::Project(project)
                                    if cx_place.project == Axis::One(*project)
                            )
                    }
                };
                if check_cx {
                    let cx_chain =
                        crate::fold::project_chain_at(self.view, self.folded, Some(cx_reach));
                    if check_at(&cx_reach, &cx_chain) {
                        return true;
                    }
                }
            }
        }
        false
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
        if self.slot_write_suppressed(
            holder,
            act_kind,
            key,
            place,
            context_place,
            check_narrower_context,
        ) {
            return true;
        }
        let vault_chain = ParentChain::default();
        let key_power = core_grant::judge::setting_key_power(key);
        core_grant::judge::suppressed_at(
            &self.folded.grant,
            holder,
            act_kind,
            &Reach::Vault,
            &vault_chain,
            self.now,
            self.at,
        ) || (*act_kind != core_setting::ACT_SET
            && core_grant::judge::suppressed_at(
                &self.folded.grant,
                holder,
                &core_setting::ACT_SET,
                &Reach::Vault,
                &vault_chain,
                self.now,
                self.at,
            ))
            || key_power.as_ref().is_some_and(|power| {
                core_grant::judge::suppressed_at(
                    &self.folded.grant,
                    holder,
                    power,
                    &Reach::Vault,
                    &vault_chain,
                    self.now,
                    self.at,
                )
            })
    }

    /// Mode-aware suppression check: checks `pin_write_suppressed` when `is_pin`, else
    /// `slot_write_suppressed`.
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
        if is_pin {
            self.pin_write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
            )
        } else {
            self.slot_write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
            )
        }
    }

    /// True when `holder` is an unsuppressed Owner for `act_kind`.
    pub fn holder_is_owner_for_act(&self, holder: Holder, act_kind: &Name) -> bool {
        holder_is_owner_for_act(self.folded, holder, act_kind, self.now, self.at)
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
        let mut all_keys = BTreeSet::new();
        let mut suppressed_keys = BTreeSet::new();
        for (key, place, is_pin) in writes {
            all_keys.insert(key);
            if self.write_suppressed(
                holder,
                act_kind,
                key,
                place,
                context_place,
                check_narrower_context,
                is_pin,
            ) {
                suppressed_keys.insert(key);
            }
        }
        let keys: BTreeSet<&Name> = all_keys
            .into_iter()
            .filter(|k| !suppressed_keys.contains(*k))
            .collect();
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
            let named: Vec<Name> = named.into_iter().filter(|k| keys.contains(k)).collect();
            if !named.is_empty()
                && self
                    .at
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
        for key in keys {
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
        if *act_kind == core_setting::ACT_SET {
            let mut saw_any = false;
            for (key, place, is_pin) in writes {
                saw_any = true;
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
                let reach = positive_write_reach_for(mark_of(key), place, context_place, is_pin);
                if !allowed_at(&reach) {
                    return false;
                }
            }
            if saw_any {
                return true;
            }
            return allowed_at(&Reach::Vault);
        }
        if *act_kind == core_setting::ACT_BATCH {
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
            }
            return allowed_at(&Reach::Vault);
        }
        allowed_at(&Reach::Vault)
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
mod tests {
    use super::*;
    use crate::fold::tests::{
        StartA, TestMachine, bytes, enrolment, first_person, id, made_an_owner_with_an_owner_key,
        start_a,
    };
    use crate::fold::{FoldOutcome, act_at};
    use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
    use core_grant::fold::{Give, act_kinds as grant_kinds, payload as grant_payload};
    use core_grant::{Change as Edit, ChangeSet, GrantId, GrantKind, Limit, LimitKind};
    use core_pack::put_together;
    use core_pack_api::{Declaration, Version};
    use core_people::acts::{Admitted, KIND_KEY_ENROLLED, KIND_PERSON_ADMITTED};
    use core_people::{PersonId, PersonKind};
    use core_secret::KeyHandle;
    use core_setting::{ACT_BATCH, ACT_MOVE_MARK, ACT_SET, CircleRecord};
    use std::collections::BTreeMap;
    use std::sync::Arc;

    #[test]
    fn slot_suppression_reach_and_positive_write_reach_separate_risky_and_normal() {
        let proj = id("sa-proj");
        let proj_place = Place {
            project: Axis::One(proj),
            ..vault_place()
        };
        let circle = id("sa-circle");
        let circle_place = Place {
            facet: Axis::One(id("sa-circle-facet")),
            project: Axis::One(id("sa-circle-proj")),
            ..vault_place()
        };

        // Project: negative suppression narrows to Project; Risky positive reach stays Vault.
        let p_slot = SettingPlace::Project(proj);
        assert_eq!(slot_suppression_reach(&p_slot, None), Reach::At(proj_place));
        assert_eq!(
            slot_suppression_reach(&p_slot, Some(circle_place)),
            Reach::At(proj_place)
        );
        assert_eq!(
            positive_write_reach(Some(SetBy::Risky), &p_slot, None),
            Reach::Vault
        );
        assert_eq!(
            positive_write_reach(Some(SetBy::Risky), &p_slot, Some(proj_place)),
            Reach::Vault
        );
        assert_eq!(
            positive_write_reach(Some(SetBy::Normal), &p_slot, None),
            Reach::At(proj_place)
        );
        assert_eq!(
            positive_write_reach(None, &p_slot, Some(circle_place)),
            Reach::At(proj_place)
        );

        // Circle: negative suppression narrows to context_place when present; Risky positive stays Vault.
        let c_slot = SettingPlace::Circle(circle);
        assert_eq!(
            slot_suppression_reach(&c_slot, Some(circle_place)),
            Reach::At(circle_place)
        );
        assert_eq!(slot_suppression_reach(&c_slot, None), Reach::Vault);
        assert_eq!(
            positive_write_reach(Some(SetBy::Risky), &c_slot, Some(circle_place)),
            Reach::Vault
        );
        assert_eq!(
            positive_write_reach(Some(SetBy::Normal), &c_slot, Some(circle_place)),
            Reach::At(circle_place)
        );
        assert_eq!(
            positive_write_reach(None, &c_slot, Some(circle_place)),
            Reach::At(circle_place)
        );
        assert_eq!(
            positive_write_reach(Some(SetBy::Normal), &c_slot, None),
            Reach::Vault
        );

        // All other places stay at Reach::Vault for both suppression and positive reach.
        for place in [
            SettingPlace::Vault,
            SettingPlace::Person(id("sa-person")),
            SettingPlace::Machine(id("sa-machine")),
            SettingPlace::Item(id("sa-item")),
            SettingPlace::Row(id("sa-row")),
            SettingPlace::PersonAtRow {
                row: id("sa-row2"),
                person: id("sa-person2"),
            },
        ] {
            assert_eq!(
                slot_suppression_reach(&place, Some(circle_place)),
                Reach::Vault
            );
            assert_eq!(
                positive_write_reach(Some(SetBy::Risky), &place, Some(circle_place)),
                Reach::Vault
            );
            assert_eq!(
                positive_write_reach(Some(SetBy::Normal), &place, Some(circle_place)),
                Reach::Vault
            );
        }
    }

    #[derive(Debug, PartialEq, Eq)]
    struct EvalSnapshot {
        act_suppressed: bool,
        slot_suppressed: bool,
        owner_for_act: bool,
        owner_for_slot: bool,
        owner_grants: Vec<OwnerGrant>,
        set_grant: SetGrantVerdict,
        writes_live: bool,
    }

    #[test]
    fn shared_evaluator_live_and_for_act_agree_under_vault_project_circle_and_key_limits() {
        let key_normal = Name::new("probe.sa_normal");
        let key_risky = Name::new("probe.sa_risky");
        let key_other = Name::new("probe.sa_other");
        let key_normal_power = core_grant::judge::setting_key_power(&key_normal).expect("power");
        let key_risky_power = core_grant::judge::setting_key_power(&key_risky).expect("power");

        let core_decl = Declaration::new(Name::new("core"), Version::new(1, 0, 0));
        let mut probe_decl = Declaration::new(Name::new("probe"), Version::new(1, 0, 0));
        probe_decl.keys.push(
            KeyDecl::new(
                key_normal.clone(),
                Value::Text("d".into()),
                Value::Text("d".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle]),
        );
        probe_decl.keys.push(
            KeyDecl::new(
                key_risky.clone(),
                Value::Text("d".into()),
                Value::Text("d".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle])
            .risky(),
        );
        probe_decl.keys.push(
            KeyDecl::new(
                key_other.clone(),
                Value::Text("d".into()),
                Value::Text("d".into()),
                CompareRule::NotComparable,
            )
            .at(&[PlaceKind::Vault, PlaceKind::Project, PlaceKind::Circle]),
        );
        let tables = Arc::new(put_together(&core_decl, &[probe_decl]).expect("tables"));
        let mut m = TestMachine::new(&tables, false);
        let mut a = start_a(&m);
        assert!(
            m.take_all(&a.acts)
                .iter()
                .all(|o| *o == FoldOutcome::Counted)
        );
        let root_grant = GrantId::of(&[&a.acts[2].id().0.to_stored(), b"owner"]);

        let admit_and_enrol = |m: &mut TestMachine, a: &mut StartA, tag: &[u8]| {
            let person = PersonId::of(&[tag]);
            let admit = a.s.next(
                m,
                &a.owner,
                a.vault,
                KIND_PERSON_ADMITTED,
                bytes(&Admitted {
                    person,
                    kind: PersonKind::Human,
                    invitation: None,
                    rooting: false,
                    first: false,
                }),
            );
            assert_eq!(m.take(&admit), FoldOutcome::Counted);
            let (key, _, body) = enrolment(a, person);
            let enrol = a.s.next(m, &a.owner, a.vault, KIND_KEY_ENROLLED, body);
            assert_eq!(m.take(&enrol), FoldOutcome::Counted);
            (person, key)
        };

        // 1. Second Owner (with owner-grade key), so Limits on owner2 never hit last-owner lockout.
        let owner2 = PersonId::of(&[b"sa-owner2"]);
        let admit_o2 = a.s.next(
            &m,
            &a.owner,
            a.vault,
            KIND_PERSON_ADMITTED,
            bytes(&Admitted {
                person: owner2,
                kind: PersonKind::Human,
                invitation: None,
                rooting: false,
                first: false,
            }),
        );
        assert_eq!(m.take(&admit_o2), FoldOutcome::Counted);
        let (owner2_key, _, _) = made_an_owner_with_an_owner_key(&mut a, &mut m, owner2);

        // 2. Non-Owner with ordinary vault `setting.set` Grant.
        let (bob, bob_key) = admit_and_enrol(&mut m, &mut a, b"sa-bob");
        // 3. Non-Owner with vault Owner-Grant naming `setting.key.<key_risky>` (+ `setting.set`).
        let (carol, carol_key) = admit_and_enrol(&mut m, &mut a, b"sa-carol");

        for give in [
            Give {
                holder: Holder::person(bob),
                role: None,
                powers: [ACT_SET].into(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            },
            Give {
                holder: Holder::person(carol),
                role: None,
                powers: [ACT_SET, key_risky_power.clone()].into(),
                reach: Reach::Vault,
                kind: GrantKind::Ordinary,
                line_maxima: BTreeMap::new(),
                widens: None,
            },
        ] {
            let act = a.s.next(
                &m,
                &a.owner,
                a.vault,
                grant_kinds::GIVE,
                grant_payload(&give),
            );
            assert_eq!(m.take(&act), FoldOutcome::Counted);
        }

        let proj_a = id("sa-proj-a");
        let proj_b = id("sa-proj-b");
        let proj_c = id("sa-proj-c");
        let place_a = Place {
            project: Axis::One(proj_a),
            ..vault_place()
        };
        let place_b = Place {
            project: Axis::One(proj_b),
            ..vault_place()
        };
        let place_c = Place {
            facet: Axis::One(id("sa-circle-facet")),
            project: Axis::One(proj_c),
            ..vault_place()
        };
        let maker = core_scope::Actor {
            who: first_person().0,
            kind: core_scope::ActorKind::Human,
        };
        let made = core_scope::room::RoomRoster::make_at(
            place_c,
            core_scope::roles::RoomRoles::shipped(),
            &maker,
            Moment(50),
        )
        .expect("room made");
        let (room_kind, room_payload) = made.as_act();
        let room_act = a.s.next(&m, &a.owner, a.vault, room_kind, room_payload);
        assert_eq!(m.take(&room_act), FoldOutcome::Counted);
        let circle_slot = CircleRecord::of(a.vault.0, &made.roster, None).place();

        let mut issue_seq = 0u64;
        let mut release_seq = 0u64;
        let mut issue_limit = |m: &mut TestMachine,
                               a: &mut StartA,
                               subject: Holder,
                               reach: Reach,
                               kind: LimitKind|
         -> Id {
            issue_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("sa-limit-{issue_seq}")),
                authored_under: Some(root_grant),
                change: Edit::Block(Limit {
                    subject,
                    reach,
                    kind,
                    expires: None,
                }),
            };
            let act = a.s.next(m, &a.owner, a.vault, edit.kind(), bytes(&edit));
            assert_eq!(m.take(&act), FoldOutcome::Counted);
            act.id().0
        };
        let mut release_limit = |m: &mut TestMachine, a: &mut StartA, limit: Id| {
            release_seq += 1;
            let edit = ChangeSet {
                change_set_id: id(&format!("sa-release-{release_seq}")),
                authored_under: Some(root_grant),
                change: Edit::ReleaseLimit(limit),
            };
            let act = a.s.next(m, &a.owner, a.vault, edit.kind(), bytes(&edit));
            assert_eq!(m.take(&act), FoldOutcome::Counted);
        };

        let eval_agree = |m: &TestMachine,
                          a: &mut StartA,
                          holder: Holder,
                          signer: &KeyHandle,
                          act_kind: &Name,
                          key: &Name,
                          mark: SetBy,
                          place: &SettingPlace,
                          context_place: Option<Place>,
                          check_narrower_context: bool|
         -> EvalSnapshot {
            let probe = a.s.next(m, signer, a.vault, act_kind.clone(), Vec::new());
            let snap = m.view();
            let at = act_at(&m.folded, probe.id(), &probe);
            let live = SettingAuthority::live(&m.folded, &tables.keys, &snap, probe.body.at);
            let for_act = SettingAuthority::for_act(&m.folded, &snap, &probe, &at);
            let pos_reach = positive_write_reach(Some(mark), place, context_place);
            let run = |auth: SettingAuthority<'_>| EvalSnapshot {
                act_suppressed: auth.act_suppressed(holder, act_kind),
                slot_suppressed: auth.slot_write_suppressed(
                    holder,
                    act_kind,
                    key,
                    place,
                    context_place,
                    check_narrower_context,
                ),
                owner_for_act: auth.holder_is_owner_for_act(holder, act_kind),
                owner_for_slot: auth.holder_is_owner_for_slot(
                    holder,
                    act_kind,
                    key,
                    place,
                    context_place,
                    check_narrower_context,
                ),
                owner_grants: auth.owner_grants_for_slot(
                    holder,
                    act_kind,
                    key,
                    place,
                    context_place,
                    check_narrower_context,
                    &Reach::Vault,
                ),
                set_grant: auth.set_grant_at(holder, &pos_reach),
                writes_live: auth.writes_grant_live(
                    holder,
                    act_kind,
                    [(key, place)],
                    |_| Some(mark),
                    context_place,
                    check_narrower_context,
                ),
            };
            let live_snap = run(live);
            let act_snap = run(for_act);
            assert_eq!(
                live_snap, act_snap,
                "live vs for_act drift for holder={holder:?} act={act_kind} key={key} place={place:?} cx={context_place:?} narrow={check_narrower_context}"
            );
            live_snap
        };

        let subjects = [
            ("owner2", Holder::person(owner2), owner2_key, true, false),
            ("bob", Holder::person(bob), bob_key, false, false),
            ("carol", Holder::person(carol), carol_key, false, true),
        ];

        let reach_cases = [
            ("vault", Reach::Vault, SettingPlace::Vault, None, None),
            (
                "project",
                Reach::At(place_a),
                SettingPlace::Project(proj_a),
                Some(place_a),
                Some((SettingPlace::Project(proj_b), Some(place_b))),
            ),
            (
                "circle",
                Reach::At(place_c),
                circle_slot,
                Some(place_c),
                Some((SettingPlace::Project(proj_b), Some(place_b))),
            ),
        ];

        let limit_cases: [(&str, LimitKind); 4] = [
            ("deny", LimitKind::Deny),
            (
                "restrict_set",
                LimitKind::Restrict {
                    removes: [ACT_SET].into(),
                },
            ),
            (
                "restrict_batch",
                LimitKind::Restrict {
                    removes: [ACT_BATCH].into(),
                },
            ),
            (
                "restrict_risky_key",
                LimitKind::Restrict {
                    removes: [key_risky_power.clone()].into(),
                },
            ),
        ];

        // Baseline checks across all subjects, act kinds, and reaches before any Limit.
        for (who_name, holder, key_handle, is_owner, has_risky_grant) in &subjects {
            for (_, _, slot, cx_place, _) in &reach_cases {
                for act_kind in [&ACT_SET, &ACT_BATCH, &ACT_MOVE_MARK] {
                    let s_risky = eval_agree(
                        &m,
                        &mut a,
                        *holder,
                        key_handle,
                        act_kind,
                        &key_risky,
                        SetBy::Risky,
                        slot,
                        *cx_place,
                        false,
                    );
                    assert!(!s_risky.act_suppressed, "{who_name} baseline {act_kind}");
                    assert!(!s_risky.slot_suppressed, "{who_name} baseline {act_kind}");
                    assert_eq!(s_risky.owner_for_act, *is_owner);
                    assert_eq!(s_risky.owner_for_slot, *is_owner);
                    assert_eq!(!s_risky.owner_grants.is_empty(), *has_risky_grant);
                    assert!(s_risky.writes_live);
                }
            }
        }

        // Full matrix: Subject × Reach (Vault / Project / Circle) × LimitKind × ActKind + release.
        for (who_name, holder, key_handle, is_owner, has_risky_grant) in &subjects {
            for (reach_name, limit_reach, slot, cx_place, control) in &reach_cases {
                let is_vault = *limit_reach == Reach::Vault;
                for (lim_name, lim_kind) in &limit_cases {
                    let lim_id =
                        issue_limit(&mut m, &mut a, *holder, *limit_reach, lim_kind.clone());

                    for act_kind in [&ACT_SET, &ACT_BATCH, &ACT_MOVE_MARK] {
                        let expect_act_suppressed = is_vault
                            && match lim_kind {
                                LimitKind::Deny => true,
                                LimitKind::Restrict { removes } => removes.contains(act_kind),
                            };
                        let expect_risky_slot_suppressed = match lim_kind {
                            LimitKind::Deny => true,
                            LimitKind::Restrict { removes } => {
                                removes.contains(act_kind)
                                    || removes.contains(&ACT_SET)
                                    || removes.contains(&key_risky_power)
                            }
                        };
                        let expect_normal_slot_suppressed = match lim_kind {
                            LimitKind::Deny => true,
                            LimitKind::Restrict { removes } => {
                                removes.contains(act_kind) || removes.contains(&ACT_SET)
                            }
                        };

                        let s_risky = eval_agree(
                            &m,
                            &mut a,
                            *holder,
                            key_handle,
                            act_kind,
                            &key_risky,
                            SetBy::Risky,
                            slot,
                            *cx_place,
                            false,
                        );
                        assert_eq!(
                            s_risky.act_suppressed, expect_act_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} act_suppressed"
                        );
                        assert_eq!(
                            s_risky.slot_suppressed, expect_risky_slot_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} risky slot_suppressed"
                        );
                        assert_eq!(
                            s_risky.owner_for_act,
                            *is_owner && !expect_act_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} owner_for_act"
                        );
                        assert_eq!(
                            s_risky.owner_for_slot,
                            *is_owner && !expect_act_suppressed && !expect_risky_slot_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} owner_for_slot"
                        );
                        assert_eq!(
                            !s_risky.owner_grants.is_empty(),
                            *has_risky_grant && !expect_risky_slot_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} owner_grants"
                        );
                        if *act_kind == ACT_SET || *act_kind == ACT_BATCH {
                            assert_eq!(
                                s_risky.writes_live,
                                !expect_act_suppressed && !expect_risky_slot_suppressed,
                                "{who_name}/{reach_name}/{lim_name}/{act_kind} risky writes_live"
                            );
                        }

                        // Other (normal) key is unaffected by a per-key Limit on key_risky.
                        let s_normal = eval_agree(
                            &m,
                            &mut a,
                            *holder,
                            key_handle,
                            act_kind,
                            &key_normal,
                            SetBy::Normal,
                            slot,
                            *cx_place,
                            false,
                        );
                        assert_eq!(
                            s_normal.slot_suppressed, expect_normal_slot_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} normal slot_suppressed"
                        );
                        if *act_kind == ACT_SET || *act_kind == ACT_BATCH {
                            assert_eq!(
                                s_normal.writes_live,
                                !expect_act_suppressed && !expect_normal_slot_suppressed,
                                "{who_name}/{reach_name}/{lim_name}/{act_kind} normal writes_live"
                            );
                        }

                        // Unaffected project stays unsuppressed under Project/Circle-scoped Limits.
                        if let Some((ctrl_slot, ctrl_cx)) = control {
                            let s_ctrl = eval_agree(
                                &m,
                                &mut a,
                                *holder,
                                key_handle,
                                act_kind,
                                &key_risky,
                                SetBy::Risky,
                                ctrl_slot,
                                *ctrl_cx,
                                true,
                            );
                            assert!(
                                !s_ctrl.slot_suppressed,
                                "{who_name}/{reach_name}/{lim_name}/{act_kind} control slot must stay unsuppressed"
                            );
                            assert_eq!(s_ctrl.owner_for_slot, *is_owner);
                            assert_eq!(!s_ctrl.owner_grants.is_empty(), *has_risky_grant);
                            assert!(s_ctrl.writes_live);
                        }
                    }

                    // Release restores authority cleanly in both `live` and `for_act`.
                    release_limit(&mut m, &mut a, lim_id);
                    for act_kind in [&ACT_SET, &ACT_BATCH, &ACT_MOVE_MARK] {
                        let restored = eval_agree(
                            &m,
                            &mut a,
                            *holder,
                            key_handle,
                            act_kind,
                            &key_risky,
                            SetBy::Risky,
                            slot,
                            *cx_place,
                            true,
                        );
                        assert!(
                            !restored.act_suppressed && !restored.slot_suppressed,
                            "{who_name}/{reach_name}/{lim_name}/{act_kind} must restore after release"
                        );
                        assert_eq!(restored.owner_for_act, *is_owner);
                        assert_eq!(restored.owner_for_slot, *is_owner);
                        assert_eq!(!restored.owner_grants.is_empty(), *has_risky_grant);
                        assert!(restored.writes_live);
                    }
                }
            }
        }

        // Verify per-key Limit on `key_normal` suppresses `key_normal` without affecting `key_other`,
        // and verify `check_narrower_context` agrees between `live` and `for_act`.
        let lim_normal_key = issue_limit(
            &mut m,
            &mut a,
            Holder::person(bob),
            Reach::At(place_a),
            LimitKind::Restrict {
                removes: [key_normal_power].into(),
            },
        );
        let vault_with_narrow_false = eval_agree(
            &m,
            &mut a,
            Holder::person(bob),
            &bob_key,
            &ACT_SET,
            &key_normal,
            SetBy::Normal,
            &SettingPlace::Vault,
            Some(place_a),
            false,
        );
        assert!(!vault_with_narrow_false.slot_suppressed);
        assert!(vault_with_narrow_false.writes_live);

        let vault_with_narrow_true = eval_agree(
            &m,
            &mut a,
            Holder::person(bob),
            &bob_key,
            &ACT_SET,
            &key_normal,
            SetBy::Normal,
            &SettingPlace::Vault,
            Some(place_a),
            true,
        );
        assert!(vault_with_narrow_true.slot_suppressed);
        assert!(!vault_with_narrow_true.writes_live);

        let other_at_proj_a = eval_agree(
            &m,
            &mut a,
            Holder::person(bob),
            &bob_key,
            &ACT_SET,
            &key_other,
            SetBy::Normal,
            &SettingPlace::Project(proj_a),
            Some(place_a),
            true,
        );
        assert!(!other_at_proj_a.slot_suppressed);
        assert!(other_at_proj_a.writes_live);
        release_limit(&mut m, &mut a, lim_normal_key);

        // Verify `ACT_MOVE_MARK`-specific Limit suppresses `ACT_MOVE_MARK` for Owner without
        // suppressing `ACT_SET`, and restores cleanly on release.
        let lim_move = issue_limit(
            &mut m,
            &mut a,
            Holder::person(owner2),
            Reach::Vault,
            LimitKind::Restrict {
                removes: [ACT_MOVE_MARK].into(),
            },
        );
        let move_suppressed = eval_agree(
            &m,
            &mut a,
            Holder::person(owner2),
            &owner2_key,
            &ACT_MOVE_MARK,
            &key_risky,
            SetBy::Risky,
            &SettingPlace::Vault,
            None,
            false,
        );
        assert!(move_suppressed.act_suppressed);
        assert!(!move_suppressed.owner_for_act);
        let set_still_ok = eval_agree(
            &m,
            &mut a,
            Holder::person(owner2),
            &owner2_key,
            &ACT_SET,
            &key_risky,
            SetBy::Risky,
            &SettingPlace::Vault,
            None,
            false,
        );
        assert!(!set_still_ok.act_suppressed);
        assert!(set_still_ok.owner_for_act);
        assert!(set_still_ok.owner_for_slot);
        release_limit(&mut m, &mut a, lim_move);
        let move_restored = eval_agree(
            &m,
            &mut a,
            Holder::person(owner2),
            &owner2_key,
            &ACT_MOVE_MARK,
            &key_risky,
            SetBy::Risky,
            &SettingPlace::Vault,
            None,
            false,
        );
        assert!(!move_restored.act_suppressed);
        assert!(move_restored.owner_for_act);
    }
}
