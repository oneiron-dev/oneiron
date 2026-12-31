use super::{Holder, Id, Name, Place, Refusal, RowKey, bound_place, run_cut};
use crate::view::NarrowedView;

/// Settings reads over one act's snapshot. Neither caller lends the writer to these reads.
pub(in crate::call) struct Settings<'a> {
    pub view: &'a NarrowedView,
    pub machine: Id,
    pub pack: &'a Name,
    pub place: Place,
    pub actor: Option<Holder>,
    pub for_whom: Option<Holder>,
}

impl Settings<'_> {
    pub(super) fn read_at(&self, place: &Place) -> core_setting::ReadAt {
        let view = self.view;
        let chain = match place.project {
            core_rows::scope::Axis::One(project) => {
                core_project::parent_chain(&view.whole(), core_project::ProjectId(project))
                    .unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(*place),
        };
        let person = self.for_whom.or(self.actor).and_then(|h| h.person_id());
        core_setting::ReadAt {
            chain,
            person,
            machine: Some(self.machine),
            item: None,
            row: None,
        }
    }

    pub fn at_row(
        &self,
        key: &Name,
        kind: &Name,
        row: &RowKey,
        person: Option<core_base::fingerprint::Id>,
    ) -> Result<core_decls::setting::Value, Refusal> {
        let machine = self.machine;
        // A person's own value at a row is read by that person or for them: the fit of the core's own verb, asked
        // with the act's first caller and the one the act is for.
        let fits = |row: &core_setting::RowPlace, slot: &core_setting::SettingPlace| {
            let actor = self.actor.map(|h| h.id);
            let act = actor.map(|actor| core_setting::ActAt {
                place: &self.place,
                actor,
                for_whom: self.for_whom.map_or(actor, |h| h.id),
                machine,
                row: Some(row),
            });
            match act.is_some_and(|act| core_setting::slot_fits(&act, slot)) {
                true => Ok(()),
                false => Err(Refusal::new(
                    crate::core_body::part_a::words::OUTSIDE_THE_PLACE,
                    "a person's own value at a row is read by that person, or by an act made for them, at the row's own place",
                )),
            }
        };
        crate::judge::setting_at_row(self.view, machine, self.pack, key, kind, row, person, &fits)
    }

    pub fn at(&self, key: &Name, place: &Place) -> Result<core_decls::setting::Value, Refusal> {
        let view = self.view;
        if !view.run_sight_admits_place(place) {
            return Err(run_cut::run_narrowed());
        }
        let at = self.read_at(place);
        Ok(core_setting::value_at_place(
            &view.whole(),
            &view.tables().keys,
            self.pack,
            key,
            &self.place,
            place,
            &at,
        )?
        .value)
    }

    pub fn of_person(
        &self,
        key: &Name,
        person: Id,
        called_by_body: bool,
    ) -> Result<core_decls::setting::Value, Refusal> {
        let view = self.view;
        if !view.run_sight_admits_place(&self.place) {
            return Err(run_cut::run_narrowed());
        }
        let at = self.read_at(&self.place);
        let reader = match self.actor {
            Some(first)
                if first == core_decls::grant::pack_holder(self.pack) && !called_by_body =>
            {
                core_setting::PersonReader::PacksOwnAct
            }
            Some(first) => core_setting::PersonReader::ByHand {
                actor: first.id,
                for_whom: self.for_whom.map_or(first.id, |h| h.id),
            },
            None => {
                return Err(Refusal::new(
                    core_setting::words::ANOTHER_PERSONS_VALUE,
                    "an act with no proved caller reads no person's value",
                ));
            }
        };
        Ok(core_setting::value_of_person(
            &view.whole(),
            &view.tables().keys,
            self.pack,
            key,
            person,
            reader,
            &at,
        )?
        .value)
    }

    pub fn origin(
        &self,
        folded: &crate::folded::Folded,
        key: &Name,
        machine: Option<Id>,
    ) -> Result<core_pack_api::SettingOrigin, Refusal> {
        let view = self.view;
        let mut at = self.read_at(&self.place);
        if let Some(m) = machine {
            if view.tables().keys.owner_of(key) != Some(self.pack) {
                return Err(Refusal::new(
                    core_setting::words::UNKNOWN_KEY,
                    format!("the pack {} declares no setting key {key}", self.pack),
                ));
            }
            let decl = view.tables().keys.require(key)?;
            if !decl.admits(core_decls::setting::PlaceKind::Machine) {
                return Err(Refusal::new(
                    core_setting::words::PLACE_NOT_ADMITTED,
                    format!("the setting key {key} keeps no value at a machine's place"),
                ));
            }
            at.machine = Some(m);
        }
        let origin = core_setting::value_with_origin(
            &view.whole(),
            &folded.setting,
            &view.tables().keys,
            self.pack,
            key,
            &at,
            folded.rooted,
        )?;
        let named =
            |act: &core_base::fingerprint::Id| bound_place::signing_act(&view.whole(), folded, act);
        Ok(core_pack_api::SettingOrigin {
            value: origin.in_force.value,
            mark: origin.mark,
            acts: origin.acts.iter().filter_map(named).collect(),
        })
    }
}

macro_rules! slot_setting_at_row {
    () => {
        // Need G80: the calling pack's own key at a row of its own kind, read through the act's own view and snapshot.
        fn setting_at_row(
            &self,
            key: &Name,
            kind: &Name,
            row: &RowKey,
            person: Option<core_base::fingerprint::Id>,
        ) -> Result<core_decls::setting::Value, Refusal> {
            self.settings()?.at_row(key, kind, row, person)
        }
    };
}
pub(super) use slot_setting_at_row;

macro_rules! slot_setting_at {
    () => {
        // Need TAG-N4 of the fan-out: the calling pack's own key at a place inside the place this act was judged at.
        fn setting_at(
            &self,
            key: &Name,
            place: &Place,
        ) -> Result<core_decls::setting::Value, Refusal> {
            if !self.header.memory.act_view().run_sight_admits_place(place) {
                return Err(super::run_cut::run_narrowed());
            }
            self.settings()?.at(key, place)
        }
    };
}
pub(super) use slot_setting_at;

macro_rules! slot_setting_of_person {
    () => {
        // Need SHARE-PERSON-KEY of the fan-out: one person's value of the calling pack's own key. The pack's own act is
        // the one whose first caller is the pack itself and that no body called: a body of another pack that calls back
        // into this pack's verb inside the pack's own job reads as an act by hand of that job's first caller.
        fn setting_of_person(
            &self,
            key: &Name,
            person: core_base::fingerprint::Id,
        ) -> Result<core_decls::setting::Value, Refusal> {
            if !self
                .header
                .memory
                .act_view()
                .run_sight_admits_place(&self.place)
            {
                return Err(super::run_cut::run_narrowed());
            }
            self.settings()?
                .of_person(key, person, self.called_by_a_body())
        }
    };
}
pub(super) use slot_setting_of_person;

macro_rules! slot_setting_origin {
    () => {
        // Needs AV-3, C-4 and OPS-MARK-READ of the fan-out: the value with the signed acts that set it, each named from
        // the vault's log of acts (its moment, and the person its frame names, else the person its key speaks for, or
        // the machine its key stood for), and the key's mark. An act whose signer the vault cannot name is left out.
        fn setting_origin(&self, key: &Name) -> Result<core_pack_api::SettingOrigin, Refusal> {
            self.setting_origin_read(key, None)
        }

        fn setting_origin_for_machine(
            &self,
            key: &Name,
            machine: core_base::fingerprint::Id,
        ) -> Result<core_pack_api::SettingOrigin, Refusal> {
            self.setting_origin_read(key, Some(machine))
        }
    };
}
pub(super) use slot_setting_origin;

macro_rules! slot_setting_decided {
    () => {
        // The value with every place that decided it and the signed acts at each ([`bound_place`]).
        fn setting_decided(&self, key: &Name) -> Result<core_pack_api::SettingDecided, Refusal> {
            let (view, at) = self.setting_reader(&self.place)?;
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            let (whole, keys) = (view.whole(), &view.tables().keys);
            bound_place::decided(&whole, &gate.folded, keys, &self.pack, key, &at)
        }
    };
}
pub(super) use slot_setting_decided;

macro_rules! gate_open_point_setting_helpers {
    () => {
        /// Reads area-filtered effective Settings (`scope.wake_stranger_mode`,
        /// `scope.disclosure_profile`, `scope.contributor_basis`) for an open point at `area`,
        /// respecting run-sight bounds and without consulting any role switch.
        pub(crate) fn area_settings_for_open_point(
            &self,
            area: &Place,
        ) -> Result<std::collections::BTreeMap<Name, String>, Refusal> {
            if !self.header.memory.act_view().run_sight_admits_place(area) {
                return Err(super::run_cut::run_narrowed());
            }
            let (view, at) = self.setting_reader(area)?;
            let whole = view.whole();
            let keys = &view.tables().keys;
            let mut out = std::collections::BTreeMap::new();
            let stranger = crate::tables::wake_stranger_mode_in_force(&whole, keys, &at);
            out.insert(
                crate::tables::keys::WAKE_STRANGER_MODE,
                stranger.as_str().to_string(),
            );
            let profile = crate::tables::disclosure_profile_in_force(&whole, keys);
            out.insert(
                crate::tables::keys::DISCLOSURE_PROFILE,
                profile.as_str().to_string(),
            );
            let basis = crate::tables::contributor_basis_in_force(&whole, keys);
            out.insert(
                crate::tables::keys::CONTRIBUTOR_BASIS,
                basis.as_str().to_string(),
            );
            Ok(out)
        }
    };
}
pub(super) use gate_open_point_setting_helpers;
