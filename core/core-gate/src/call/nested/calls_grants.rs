macro_rules! overrides {
    () => {
        fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
            self.ensure_running()?;
            let checked = crate::call::ExactGrants::at_entry(expected, &self.header.act.under);
            if let Err(refusal) = &checked {
                // Stop the act even if the pack ignores the error or tries again.
                self.stopped.replace(Some(refusal.clone()));
            }
            let result = checked.as_ref().map(|_| ()).map_err(Clone::clone);
            self.exact_grants.set(Some(checked));
            result
        }

        fn owners(&self) -> Result<Vec<Id>, Refusal> {
            Ok((self.header.owners)())
        }

        fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
            self.check_person_own_power(person, power).unwrap_or(false)
        }

        fn grant_basis(&self) -> core_decls::grant::GrantBasis {
            if self.stopped.borrow().is_some() {
                return core_decls::grant::GrantBasis::None;
            }
            self.grant_basis.clone()
        }

        fn settled_by(&self) -> Vec<Id> {
            if self.stopped.borrow().is_some() {
                return Vec::new();
            }
            self.settled_by.clone()
        }

        fn version_made_by_owner_access(
            &self,
            _view: &dyn View,
            row: &RowKey,
            version: Id,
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
            let snap = gate.snapshot();
            let Some(receipt) = snap
                .get(&crate::commit::receipt_key(&crate::types::ReceiptId(
                    shown.stamp.basis,
                )))
                .and_then(|head| head.read_in_form::<crate::types::Receipt>().ok())
            else {
                return false;
            };
            crate::call::required_power::receipt_head_made_by_act_power_parts(
                &snap,
                &gate.tables,
                &gate.folded,
                &receipt,
            )
        }

        fn person_is_in(&self, person: Id) -> bool {
            if self.stopped.borrow().is_some() || !(self.header.pack_holds_people_read)() {
                return false;
            }
            let Ok(gate) = self.gate.try_borrow() else {
                return false;
            };
            gate.folded.people.is_in(&core_people::PersonId(person))
        }

        fn companion_of(&self, agent: Id) -> Option<Id> {
            if self.stopped.borrow().is_some() || !(self.header.pack_holds_people_read)() {
                return None;
            }
            let gate = self.gate.try_borrow().ok()?;
            gate.folded
                .people
                .companion_of(&core_people::PersonId(agent))
                .map(|p| p.0)
        }

        fn is_companion_of_for_whom(&self, agent: Id) -> bool {
            self.header
                .act
                .for_whom
                .person_id()
                .is_some_and(|whom| self.companion_of(agent) == Some(whom))
        }

        fn artifact_file_place(&self, file: Id, version: u64) -> Option<Place> {
            if self.stopped.borrow().is_some() {
                return None;
            }
            (self.header.artifact_file_place)(file, version)
        }

        fn readers_cover_place(&self, place: &Place) -> bool {
            if self.stopped.borrow().is_some() {
                return false;
            }
            (self.header.readers_cover_place)(place)
        }
    };
}
pub(super) use overrides;
