macro_rules! slot_expect_grants {
    () => {
        fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            let checked = super::ExactGrants::at_entry(expected, &self.header.act.under);
            if let Err(refusal) = &checked {
                // Stop the act even if the pack ignores the error or tries again.
                self.stopped.replace(Some(refusal.clone()));
            }
            let result = checked.as_ref().map(|_| ()).map_err(Clone::clone);
            self.exact_grants.set(Some(checked));
            result
        }
    };
}
pub(super) use slot_expect_grants;

macro_rules! slot_owners {
    () => {
        // The packs' needs CRIT-OWNER and HEALTH-OWNER-ID: Grant's own answer on the state this act was judged on.
        fn owners(&self) -> Result<Vec<core_base::fingerprint::Id>, Refusal> {
            Ok((self.header.owners)())
        }
    };
}
pub(super) use slot_owners;

macro_rules! slot_person_has_own_power {
    () => {
        fn person_has_own_power(&self, person: core_base::fingerprint::Id, power: &Name) -> bool {
            self.check_person_own_power(person, power).unwrap_or(false)
        }
    };
}
pub(super) use slot_person_has_own_power;

macro_rules! slot_grant_basis {
    () => {
        fn grant_basis(&self) -> core_decls::grant::GrantBasis {
            if self.stopped.borrow().is_some() {
                return core_decls::grant::GrantBasis::None;
            }
            self.grant_basis.clone()
        }
    };
}
pub(super) use slot_grant_basis;

macro_rules! slot_settled_by {
    () => {
        fn settled_by(&self) -> Vec<core_base::fingerprint::Id> {
            if self.stopped.borrow().is_some() {
                return Vec::new();
            }
            self.settled_by.clone()
        }
    };
}
pub(super) use slot_settled_by;

macro_rules! slot_version_made_by_owner_access {
    () => {
        fn version_made_by_owner_access(
            &self,
            _view: &dyn View,
            row: &RowKey,
            version: core_base::fingerprint::Id,
        ) -> bool {
            if self.stopped.borrow().is_some() {
                return false;
            }
            let Some(shown) = self
                .header
                .memory
                .act_view()
                .get(row)
                .filter(|shown| shown.version() == version)
            else {
                return false;
            };
            let Ok(gate) = self.gate.try_borrow() else {
                return false;
            };
            let snap = gate.store.snapshot();
            let Some(receipt) = snap
                .get(&crate::commit::receipt_key(&crate::types::ReceiptId(
                    shown.stamp.basis,
                )))
                .and_then(|head| head.read_in_form::<crate::types::Receipt>().ok())
            else {
                return false;
            };
            super::owner_access::receipt_head_made_by_owner_access(
                &snap,
                &gate.tables,
                &gate.folded,
                &receipt,
            )
        }
    };
}
pub(super) use slot_version_made_by_owner_access;

macro_rules! slot_person_is_in {
    () => {
        fn person_is_in(&self, person: core_base::fingerprint::Id) -> bool {
            if self.stopped.borrow().is_some() || !(self.header.pack_holds_people_read)() {
                return false;
            }
            let Ok(gate) = self.gate.try_borrow() else {
                return false;
            };
            gate.folded.people.is_in(&core_people::PersonId(person))
        }
    };
}
pub(super) use slot_person_is_in;

macro_rules! slot_companion_of {
    () => {
        fn companion_of(
            &self,
            agent: core_base::fingerprint::Id,
        ) -> Option<core_base::fingerprint::Id> {
            if self.stopped.borrow().is_some() || !(self.header.pack_holds_people_read)() {
                return None;
            }
            let gate = self.gate.try_borrow().ok()?;
            gate.folded
                .people
                .companion_of(&core_people::PersonId(agent))
                .map(|p| p.0)
        }
    };
}
pub(super) use slot_companion_of;

macro_rules! slot_is_companion_of_for_whom {
    () => {
        fn is_companion_of_for_whom(&self, agent: core_base::fingerprint::Id) -> bool {
            self.header
                .act
                .for_whom
                .person_id()
                .is_some_and(|whom| self.companion_of(agent) == Some(whom))
        }
    };
}
pub(super) use slot_is_companion_of_for_whom;

macro_rules! slot_expect_picture_file {
    () => {
        fn expect_picture_file(
            &self,
            file: Id,
            version: u64,
            missing: Refusal,
        ) -> Result<(), Refusal> {
            if let Some(refusal) = self.stopped.borrow().clone() {
                return Err(refusal);
            }
            if let Err((_, _, missing)) = self.picture.set((file, version, missing)) {
                self.stopped.replace(Some(missing.clone()));
                return Err(missing);
            }
            Ok(())
        }
    };
}
pub(super) use slot_expect_picture_file;

macro_rules! slot_artifact_file_place {
    () => {
        fn artifact_file_place(
            &self,
            file: core_base::fingerprint::Id,
            version: u64,
        ) -> Option<core_rows::scope::Place> {
            if self.stopped.borrow().is_some() {
                return None;
            }
            (self.header.artifact_file_place)(file, version)
        }
    };
}
pub(super) use slot_artifact_file_place;
