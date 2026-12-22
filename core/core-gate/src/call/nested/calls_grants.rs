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

macro_rules! slot_owner_access {
    () => {
        fn owner_access(&self) -> core_decls::grant::OwnerAccess {
            if self.stopped.borrow().is_some() {
                return core_decls::grant::OwnerAccess::Closed;
            }
            self.owner_access.check()
        }
    };
}
pub(super) use slot_owner_access;

macro_rules! slot_deny_opening {
    () => {
        fn deny_opening(&self, family: Refusal) -> Refusal {
            if self.stopped.borrow().is_some() {
                return family;
            }
            super::deny_opening(family)
        }
    };
}
pub(super) use slot_deny_opening;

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
            let Some(receipt) = gate
                .store
                .snapshot()
                .get(&crate::commit::receipt_key(&crate::types::ReceiptId(
                    shown.stamp.basis,
                )))
                .and_then(|head| head.read_in_form::<crate::types::Receipt>().ok())
            else {
                return false;
            };
            super::owner_access::receipt_head_made_by_owner_access(
                &gate.tables.keys,
                &gate.folded.grant,
                &receipt,
            )
        }
    };
}
pub(super) use slot_version_made_by_owner_access;
